//! The mouse pointer drawn into captured frames: snips ("Capture cursor",
//! `snip.cursor`) and recordings ("Show cursor"). Windows: `GetCursorInfo` +
//! `DrawIconEx` over the frame's pixels (monochrome cursors too; an animated one
//! shows its first frame). X11: the XFixes cursor image. Native Wayland: not
//! drawn here; a recording's screen cast embeds it where the portal can
//! (`screencast::Cast::start`), snips are left to the portal.
use super::Frame;

/// Draws the pointer into `frame` if it is on it; a failure only logs.
pub fn draw(frame: &mut Frame) {
    if let Some(mut p) = painter((frame.x, frame.y), (frame.width, frame.height))
        && p.moved()
    {
        p.paint(&mut frame.rgba, false);
    }
}

/// The system's pointer for frames of `size` px whose top-left is `origin` on the desktop; none
/// where it can't be read (native Wayland).
pub fn painter(origin: (i32, i32), size: (u32, u32)) -> Option<Painter> {
    match system() {
        Ok(pointer) => pointer.map(|p| Painter::new(p, origin, size)),
        Err(e) => {
            crate::log!("[opencircle] cursor not captured: {e}");
            None
        }
    }
}

/// The pointer at one moment: its image's top-left on the desktop, its size and which image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub at: (i32, i32),
    pub size: (u32, u32),
    pub image: u64,
}

pub trait Pointer: Send {
    /// The pointer now; none while it is hidden.
    fn look(&mut self) -> Result<Option<Look>, String>;
    /// Draws the image of the last `look` over `patch`, the B, G, R, A pixels under its part
    /// `clip` (`[x0, y0, x1, y1]` in image px).
    fn draw(&mut self, patch: &mut [u8], clip: [u32; 4]) -> Result<(), String>;
}

/// The pointer painted into one frame buffer after another. It keeps the pixels it covered, so
/// a frame that is used again is given back clean without a second copy of it.
pub struct Painter {
    pointer: Box<dyn Pointer>,
    origin: (i32, i32),
    size: (u32, u32),
    /// What `moved` saw, and what is painted on the buffer now.
    seen: Option<Look>,
    shown: Option<Look>,
    /// The frame px painted over (`[x0, y0, x1, y1]`) and what they were.
    covered: Option<[usize; 4]>,
    under: Vec<u8>,
    patch: Vec<u8>,
    failed: bool,
}

impl Painter {
    pub fn new(pointer: Box<dyn Pointer>, origin: (i32, i32), size: (u32, u32)) -> Painter {
        Painter {
            pointer,
            origin,
            size,
            seen: None,
            shown: None,
            covered: None,
            under: Vec::new(),
            patch: Vec::new(),
            failed: false,
        }
    }

    /// Looks at the pointer; true when the buffer no longer shows it as it is.
    pub fn moved(&mut self) -> bool {
        let look = self.pointer.look().unwrap_or_else(|e| {
            self.report(&e);
            None
        });
        self.seen = look.filter(|l| self.on_frame(*l).is_some());
        self.seen != self.shown
    }

    /// The buffer holds a new frame: nothing of ours is in it.
    pub fn reset(&mut self) {
        (self.shown, self.covered) = (None, None);
    }

    /// Gives `frame` back the pixels under the painted pointer.
    pub fn lift(&mut self, frame: &mut [u8]) {
        if let Some([x0, y0, x1, y1]) = self.covered.take() {
            let row = (x1 - x0) * 4;
            for (y, from) in (y0..y1).zip(self.under.chunks_exact(row)) {
                let at = (y * self.size.0 as usize + x0) * 4;
                frame[at..at + row].copy_from_slice(from);
            }
        }
        self.shown = None;
    }

    /// Paints the pointer `moved` saw into `frame` (B, G, R, A when `bgra`, else R, G, B, A).
    pub fn paint(&mut self, frame: &mut [u8], bgra: bool) {
        let Some(look) = self.seen else { return };
        if frame.len() != self.size.0 as usize * self.size.1 as usize * 4 {
            return;
        }
        let Some(clip) = self.on_frame(look) else {
            return;
        };
        let at = (look.at.0 - self.origin.0, look.at.1 - self.origin.1);
        let [x0, y0, x1, y1] = [
            (at.0 + clip[0] as i32) as usize,
            (at.1 + clip[1] as i32) as usize,
            (at.0 + clip[2] as i32) as usize,
            (at.1 + clip[3] as i32) as usize,
        ];
        let (fw, row) = (self.size.0 as usize, (x1 - x0) * 4);
        self.under.clear();
        for y in y0..y1 {
            let from = (y * fw + x0) * 4;
            self.under.extend_from_slice(&frame[from..from + row]);
        }
        self.patch.clear();
        self.patch.extend_from_slice(&self.under);
        if !bgra {
            swap_red_blue(&mut self.patch);
        }
        if let Err(e) = self.pointer.draw(&mut self.patch, clip) {
            self.report(&e);
            return;
        }
        if !bgra {
            swap_red_blue(&mut self.patch);
        }
        for (y, from) in (y0..y1).zip(self.patch.chunks_exact(row)) {
            let to = (y * fw + x0) * 4;
            frame[to..to + row].copy_from_slice(from);
        }
        (self.covered, self.shown) = (Some([x0, y0, x1, y1]), Some(look));
    }

    fn on_frame(&self, l: Look) -> Option<[u32; 4]> {
        let at = (l.at.0 - self.origin.0, l.at.1 - self.origin.1);
        overlap(self.size.0, self.size.1, at, l.size.0, l.size.1)
    }

    /// Once per recording: a pointer that can't be read would fill the log.
    fn report(&mut self, e: &str) {
        if !std::mem::replace(&mut self.failed, true) {
            crate::log!("[opencircle] cursor not captured: {e}");
        }
    }
}

fn swap_red_blue(px: &mut [u8]) {
    px.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p.swap(0, 2));
}

/// The part of a `w` x `h` image placed at `at` (frame px) that lies on a
/// `fw` x `fh` frame: image px `[x0, y0, x1, y1]`, ends exclusive.
fn overlap(fw: u32, fh: u32, at: (i32, i32), w: u32, h: u32) -> Option<[u32; 4]> {
    let clip = |a: i32, len: u32, max: u32| {
        let start = (-a).clamp(0, len as i32) as u32;
        let end = (i64::from(max) - i64::from(a)).clamp(0, i64::from(len)) as u32;
        (start, end)
    };
    let (x0, x1) = clip(at.0, w, fw);
    let (y0, y1) = clip(at.1, h, fh);
    (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
}

/// Blends the part `clip` of a premultiplied ARGB image `w` px wide (XFixes' format) onto
/// `patch`, the B, G, R, A pixels under that part.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn blend(patch: &mut [u8], argb: &[u32], w: u32, [x0, y0, x1, y1]: [u32; 4]) {
    let image = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y * w + x) as usize));
    for (dst, i) in patch.as_chunks_mut::<4>().0.iter_mut().zip(image) {
        let Some(&p) = argb.get(i) else { return };
        let [a, r, g, b] = p.to_be_bytes().map(u32::from);
        for (d, s) in dst.iter_mut().zip([b, g, r]) {
            *d = (s + u32::from(*d) * (255 - a) / 255).min(255) as u8;
        }
    }
}

#[cfg(target_os = "linux")]
struct Xfixes {
    conn: xcb::Connection,
    image: Vec<u32>,
    width: u32,
    serial: Option<u32>,
}

#[cfg(target_os = "linux")]
fn system() -> Result<Option<Box<dyn Pointer>>, String> {
    use xcb::xfixes;
    if super::wayland_session() || std::env::var_os("DISPLAY").is_none() {
        return Ok(None);
    }
    let (conn, _) = xcb::Connection::connect_with_extensions(None, &[xcb::Extension::XFixes], &[])
        .map_err(|e| e.to_string())?;
    // XFixes answers nothing before its version is asked.
    conn.wait_for_reply(conn.send_request(&xfixes::QueryVersion {
        client_major_version: 4,
        client_minor_version: 0,
    }))
    .map_err(|e| format!("{e:?}"))?;
    Ok(Some(Box::new(Xfixes {
        conn,
        image: Vec::new(),
        width: 0,
        serial: None,
    })))
}

#[cfg(target_os = "linux")]
impl Pointer for Xfixes {
    fn look(&mut self) -> Result<Option<Look>, String> {
        let image = self
            .conn
            .wait_for_reply(self.conn.send_request(&xcb::xfixes::GetCursorImage {}))
            .map_err(|e| format!("{e:?}"))?;
        if self.serial != Some(image.cursor_serial()) {
            self.serial = Some(image.cursor_serial());
            self.width = u32::from(image.width());
            self.image = image.cursor_image().to_vec();
        }
        Ok(Some(Look {
            at: (
                i32::from(image.x()) - i32::from(image.xhot()),
                i32::from(image.y()) - i32::from(image.yhot()),
            ),
            size: (u32::from(image.width()), u32::from(image.height())),
            image: u64::from(image.cursor_serial()),
        }))
    }

    fn draw(&mut self, patch: &mut [u8], clip: [u32; 4]) -> Result<(), String> {
        blend(patch, &self.image, self.width, clip);
        Ok(())
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Win {
    /// The cursor of the last look (an `HCURSOR`, the system's) and its image's size.
    icon: isize,
    size: (u32, u32),
}

#[cfg(windows)]
fn system() -> Result<Option<Box<dyn Pointer>>, String> {
    Ok(Some(Box::new(Win::default())))
}

#[cfg(windows)]
impl Pointer for Win {
    fn look(&mut self) -> Result<Option<Look>, String> {
        use std::ffi::c_void;
        use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW, HGDIOBJ};
        use windows::Win32::UI::WindowsAndMessaging::{
            CURSOR_SHOWING, CURSORINFO, GetCursorInfo, GetIconInfo, HICON, ICONINFO,
        };
        let os = |e: windows::core::Error| e.to_string();
        // SAFETY: plain Win32 queries; the two bitmaps GetIconInfo makes are freed here.
        unsafe {
            let mut info = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..CURSORINFO::default()
            };
            GetCursorInfo(&mut info).map_err(os)?;
            if info.flags.0 & CURSOR_SHOWING.0 == 0 || info.hCursor.is_invalid() {
                return Ok(None); // hidden (a game, typing)
            }
            let mut icon_info = ICONINFO::default();
            GetIconInfo(HICON(info.hCursor.0), &mut icon_info).map_err(os)?;
            let mut mask = BITMAP::default();
            GetObjectW(
                HGDIOBJ(icon_info.hbmMask.0),
                size_of::<BITMAP>() as i32,
                Some((&raw mut mask).cast::<c_void>()),
            );
            // A monochrome cursor's mask holds the AND and the XOR halves.
            let colour = !icon_info.hbmColor.is_invalid();
            let (w, h) = (
                mask.bmWidth.max(0) as u32,
                (if colour {
                    mask.bmHeight
                } else {
                    mask.bmHeight / 2
                })
                .max(0) as u32,
            );
            let _ = DeleteObject(HGDIOBJ(icon_info.hbmMask.0));
            if colour {
                let _ = DeleteObject(HGDIOBJ(icon_info.hbmColor.0));
            }
            (self.icon, self.size) = (info.hCursor.0 as isize, (w, h));
            Ok(Some(Look {
                at: (
                    info.ptScreenPos.x - icon_info.xHotspot as i32,
                    info.ptScreenPos.y - icon_info.yHotspot as i32,
                ),
                size: (w, h),
                image: info.hCursor.0 as u64,
            }))
        }
    }

    fn draw(&mut self, patch: &mut [u8], [x0, y0, x1, y1]: [u32; 4]) -> Result<(), String> {
        use std::ffi::c_void;
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, HGDIOBJ, SelectObject,
        };
        use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON};
        let (w, h) = self.size;
        let icon = HICON(self.icon as *mut c_void);
        // SAFETY: GDI drawing on objects created and freed here; `bits` is the DIB section's
        // own w*h*4 buffer while `dib` lives.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..BITMAPINFOHEADER::default()
            };
            let bitmap = BITMAPINFO {
                bmiHeader: header,
                ..BITMAPINFO::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(dc), &bitmap, DIB_RGB_COLORS, &mut bits, None, 0);
            let dib = match dib {
                Ok(dib) if !bits.is_null() => dib,
                Ok(_) | Err(_) => {
                    let _ = DeleteDC(dc);
                    return Err("no DIB for the cursor".into());
                }
            };
            let old = SelectObject(dc, HGDIOBJ(dib.0));
            let px = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
            // The pixels under the cursor in; the cursor drawn on them; back out.
            let row = (x1 - x0) as usize * 4;
            let start = |y: u32| ((y * w + x0) * 4) as usize;
            for (y, from) in (y0..y1).zip(patch.chunks_exact(row)) {
                px[start(y)..start(y) + row].copy_from_slice(from);
            }
            let drawn = DrawIconEx(dc, 0, 0, icon, w as i32, h as i32, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            if drawn.is_ok() {
                for (y, to) in (y0..y1).zip(patch.chunks_exact_mut(row)) {
                    to.copy_from_slice(&px[start(y)..start(y) + row]);
                    to.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| p[3] = 255);
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(dc);
            drawn.map_err(|e| e.to_string())
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system() -> Result<Option<Box<dyn Pointer>>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `env -u WAYLAND_DISPLAY xvfb-run -a cargo test x11_pointer -- --ignored`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs an X display (xvfb-run)"]
    fn x11_pointer_is_drawn_into_a_real_capture() {
        let mut f = crate::shared::platform::capture::monitor_under_cursor().unwrap();
        let before = f.rgba.clone();
        draw(&mut f);
        let changed = (f.rgba.chunks(4).zip(before.chunks(4))).filter(|(a, b)| a != b);
        assert!(changed.count() > 20, "no pointer drawn");
    }

    #[test]
    fn the_cursor_is_clipped_to_the_frame() {
        assert_eq!(overlap(10, 10, (2, 3), 4, 4), Some([0, 0, 4, 4]));
        assert_eq!(
            overlap(10, 10, (-2, 8), 4, 4),
            Some([2, 0, 4, 2]),
            "top-left off"
        );
        assert_eq!(overlap(10, 10, (9, 9), 4, 4), Some([0, 0, 1, 1]));
        assert_eq!(overlap(10, 10, (10, 0), 4, 4), None, "beside the frame");
        assert_eq!(overlap(10, 10, (-4, 0), 4, 4), None);
    }

    /// A 3 x 1 pointer: opaque red, half-transparent premultiplied white, fully transparent.
    struct Fake(Vec<(i32, i32)>);
    impl Pointer for Fake {
        fn look(&mut self) -> Result<Option<Look>, String> {
            Ok((!self.0.is_empty()).then(|| Look {
                at: self.0.remove(0),
                size: (3, 1),
                image: 1,
            }))
        }
        fn draw(&mut self, patch: &mut [u8], clip: [u32; 4]) -> Result<(), String> {
            blend(patch, &[0xffff_0000, 0x8080_8080, 0], 3, clip);
            Ok(())
        }
    }

    #[test]
    fn b09_the_pointer_blends_in_either_channel_order_and_lifts_off() {
        for (bgra, red) in [(true, [0, 0, 255, 100]), (false, [255, 0, 0, 100])] {
            let mut f = vec![100u8; 12];
            let mut p = Painter::new(Box::new(Fake(vec![(0, 0)])), (0, 0), (3, 1));
            assert!(p.moved());
            p.paint(&mut f, bgra);
            assert_eq!(f[..4], red, "bgra {bgra}");
            // 128 + 100 * 127 / 255 = 177
            assert_eq!(f[4..8], [177, 177, 177, 100]);
            assert_eq!(f[8..], [100; 4], "transparent: unchanged");
            p.lift(&mut f);
            assert_eq!(f, [100; 12]);
        }
    }

    /// The desktop position is taken off the area's origin (a second monitor, one left of the
    /// first) and clipped; off the frame it paints nothing and nothing is redrawn.
    #[test]
    fn b09_the_pointer_is_placed_by_the_areas_origin_and_clipped() {
        let looks = vec![(-1923, 50), (-1920, 50), (500, 50), (600, 50)];
        let mut p = Painter::new(Box::new(Fake(looks)), (-1920, 50), (2, 2));
        let mut f = vec![100u8; 16];
        assert!(!p.moved(), "wholly left of the area");
        assert!(p.moved());
        p.paint(&mut f, true);
        assert_eq!(f[..4], [0, 0, 255, 100]);
        assert_eq!(f[8..], [100; 8], "the second row is not touched");
        assert!(p.moved(), "it left: the frame has to be cleaned");
        p.lift(&mut f);
        p.paint(&mut f, true);
        assert_eq!(f, [100; 16]);
        assert!(!p.moved(), "still away: nothing to redraw");
    }
}
