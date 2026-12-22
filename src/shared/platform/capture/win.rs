//! Windows capture: the screen as shown, through GDI (windows that keep out of
//! captures, ours among them, are not in it); monitors listed by xcap. A screen
//! in HDR is read as HDR instead (`win_hdr`, H-01): GDI's 8-bit copy of it is
//! washed out.
//! Positions and sizes are physical desktop px (the process is per-monitor DPI
//! aware, winit's default).
use xcap::Monitor;

use super::Frame;

pub fn monitors() -> Result<Vec<super::Monitor>, String> {
    let err = |e: xcap::XCapError| e.to_string();
    (Monitor::all().map_err(err)?.iter())
        .map(|m| {
            Ok(super::Monitor {
                rect: (
                    m.x().map_err(err)?,
                    m.y().map_err(err)?,
                    m.width().map_err(err)?,
                    m.height().map_err(err)?,
                ),
                scale: m.scale_factor().unwrap_or(1.0),
                primary: m.is_primary().unwrap_or(false),
            })
        })
        .collect()
}

pub fn grab(m: &super::Monitor) -> Result<Frame, String> {
    let started = std::time::Instant::now();
    let (x, y, width, height) = m.rect;
    let rgba = super::hdr::still(
        super::win_hdr::screen(m.rect),
        |white| Duplication::start(m.rect, Some(white), true),
        |white| Duplication::capture(m.rect, white),
        |mut source, white| {
            let frame = source.next(FIRST_FRAME.as_millis() as u32)?;
            let rgba = frame.ok_or("no frame in time")?;
            crate::log!(
                "[opencircle] grab: HDR screen {width}x{height}, SDR white {white:.0} nits, {} ms ({})",
                started.elapsed().as_millis(),
                source.way()
            );
            Ok(rgba)
        },
        || grab_rect(m.rect),
    )?;
    Ok(Frame {
        rgba,
        width,
        height,
        x,
        y,
        scale: m.scale,
    })
}

/// The longest a capture waits for its first frame before the ordinary grab.
pub const FIRST_FRAME: std::time::Duration = std::time::Duration::from_millis(150);

/// `w` x `h` px of the desktop at (`x`, `y`), RGBA. The screen is copied
/// into a DIB section (its pixels are ours to read: no GetDIBits copy) and
/// turned into RGBA in one pass, on up to 4 cores for a screen. xcap's grab
/// (a zeroed buffer, GetDIBits into it, then a swap per pixel on one core,
/// after listing the monitors again) cost ~20 ms more at 3440x1440 on the VM.
/// The copy itself (DWM hands GDI the composed screen) is most of a freeze.
pub fn grab_rect((x, y, w, h): (i32, i32, u32, u32)) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SRCCOPY, SelectObject,
    };
    if w == 0 || h == 0 {
        return Err("nothing to grab".into());
    }
    let (wi, hi) = (w as i32, h as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wi,
            biHeight: -hi, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: plain GDI calls on handles made here and released before
    // returning; the DIB section holds exactly `h` top-down rows of `w`
    // 32-bit pixels, read only while it is alive, after GdiFlush.
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let result = match CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(dib) => {
                let old = SelectObject(mem, dib.into());
                let copied = BitBlt(mem, 0, 0, wi, hi, Some(screen), x, y, SRCCOPY);
                let _ = GdiFlush();
                let result = match copied {
                    Ok(()) if !bits.is_null() => {
                        let n = w as usize * h as usize * 4;
                        Ok(to_rgba(std::slice::from_raw_parts(bits as *const u8, n)))
                    }
                    Ok(()) => Err("no pixels for the grab".into()),
                    Err(e) => Err(e.to_string()),
                };
                SelectObject(mem, old);
                let _ = DeleteObject(dib.into());
                result
            }
            Err(e) => Err(e.to_string()),
        };
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        result
    }
}

/// GDI's BGRx (the fourth byte undefined) as opaque RGBA, split between up
/// to 4 threads from a megapixel.
fn to_rgba(bgrx: &[u8]) -> Vec<u8> {
    let mut rgba = vec![0u8; bgrx.len()];
    super::in_parts(bgrx, 4, &mut rgba, 4, |from, to| {
        for (p, q) in (from.as_chunks::<4>().0.iter()).zip(to.as_chunks_mut::<4>().0) {
            *q = [p[2], p[1], p[0], 255];
        }
    });
    rgba
}

pub fn pointer() -> Option<(i32, i32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    // SAFETY: GetCursorPos only writes into the POINT we own.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// A kept-open Desktop Duplication of the monitor holding an area (long
/// capture, owner 2026-11-03): every frame the screen shows (60-144 a second)
/// instead of ~40 GDI copies at ~25 ms; `next` waits for one, so a still
/// screen costs a wake-up per wait. Like GDI's grab it leaves out windows that
/// keep out of captures and the pointer. On an HDR screen (H-01) its FP16 frames
/// are made 8-bit on the GPU; where the duplication of such a screen is busy or
/// the screen turned, the same frames come from Windows Graphics Capture.
/// Closed when dropped.
pub struct Duplication {
    context: windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
    from: Source,
    /// 8-bit frames are copied here to be read.
    staging: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    /// An HDR screen: the converter of FP16 frames and what its output is read through.
    hdr: Option<(
        super::win_hdr::Converter,
        windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    )>,
    area: windows::Win32::Graphics::Direct3D11::D3D11_BOX,
    /// The area's size as the surface has it, and the screen's `DXGI_MODE_ROTATION`
    /// (stills only: 2 = 90, 3 = 180, 4 = 270 degrees).
    size: (u32, u32),
    turn: i32,
    /// Frames read and the time copying them took (the log line).
    pub frames: u32,
    pub copy: std::time::Duration,
    /// How long before `next` returned it the screen showed the last frame read (its present time).
    pub age: std::time::Duration,
}

enum Source {
    Dxgi(windows::Win32::Graphics::Dxgi::IDXGIOutputDuplication),
    Wgc(super::win_wgc::Wgc),
}

/// An 8-bit or converted texture of `size`, to be read by the CPU.
fn staging(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    (w, h): (u32, u32),
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D, String> {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..Default::default()
    };
    let mut texture = None;
    // SAFETY: a valid description; out pointer to a local.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }.map_err(|e| e.message())?;
    texture.ok_or_else(|| "no staging texture".into())
}

/// Time since `present` (a QueryPerformanceCounter value: a duplicated frame's present time).
fn since_present(present: i64) -> std::time::Duration {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut now, mut freq) = (0i64, 0i64);
    // SAFETY: each writes one i64 of ours.
    let ok = unsafe {
        QueryPerformanceCounter(&mut now).is_ok() && QueryPerformanceFrequency(&mut freq).is_ok()
    };
    match ok && freq > 0 && now >= present {
        true => std::time::Duration::from_secs_f64((now - present) as f64 / freq as f64),
        false => std::time::Duration::ZERO,
    }
}

impl Duplication {
    fn new(
        (device, context): (
            windows::Win32::Graphics::Direct3D11::ID3D11Device,
            windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
        ),
        from: Source,
        area: windows::Win32::Graphics::Direct3D11::D3D11_BOX,
        white: Option<f32>,
        turn: i32,
    ) -> Result<Duplication, String> {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        let size = (area.right - area.left, area.bottom - area.top);
        let hdr = match white {
            Some(white) => {
                use super::win_hdr::Converter;
                let converter = Converter::new(&device, size, white)?;
                Some((converter, staging(&device, size, Converter::FORMAT)?))
            }
            None => None,
        };
        Ok(Duplication {
            staging: staging(&device, size, DXGI_FORMAT_B8G8R8A8_UNORM)?,
            context,
            from,
            hdr,
            area,
            size,
            turn,
            frames: 0,
            copy: Default::default(),
            age: Default::default(),
        })
    }

    /// For `region` (physical desktop px), wholly on one monitor; `white`: that screen is in
    /// HDR, with this SDR white. A turned monitor is taken only for a `still` of all of it.
    pub fn start(
        (x, y, w, h): (i32, i32, u32, u32),
        white: Option<f32>,
        still: bool,
    ) -> Result<Duplication, super::hdr::Why> {
        use super::hdr::Why;
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
        };
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
        };
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, IDXGIOutput5,
        };
        use windows::core::Interface;
        let err = |e: windows::core::Error| Why::Failed(e.message());
        let refused = |e: windows::core::Error| Why::of(e.code().0, e.message());
        if w == 0 || h == 0 {
            return Err(Why::Failed("nothing to grab".into()));
        }
        let (right, bottom) = (x + w as i32, y + h as i32);
        // SAFETY: COM calls on interfaces made here; every out pointer is a
        // local of the type the call writes.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(err)?;
            for a in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(a) else {
                    break;
                };
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else {
                        break;
                    };
                    let desc = output.GetDesc().map_err(err)?;
                    let r = desc.DesktopCoordinates;
                    if x < r.left || y < r.top || right > r.right || bottom > r.bottom {
                        continue;
                    }
                    let at = |v: i32, from: i32| (v - from) as u32;
                    let turn = desc.Rotation.0.max(1);
                    let area = if turn == 1 {
                        D3D11_BOX {
                            left: at(x, r.left),
                            top: at(y, r.top),
                            front: 0,
                            right: at(right, r.left),
                            bottom: at(bottom, r.top),
                            back: 1,
                        }
                    } else if still && (x, y, right, bottom) == (r.left, r.top, r.right, r.bottom) {
                        // (the surface is the panel's own way up)
                        let (sw, sh) = if turn == 3 { (w, h) } else { (h, w) };
                        D3D11_BOX {
                            left: 0,
                            top: 0,
                            front: 0,
                            right: sw,
                            bottom: sh,
                            back: 1,
                        }
                    } else {
                        return Err(Why::Rotated);
                    };
                    let (mut device, mut context) = (None, None);
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )
                    .map_err(err)?;
                    let (Some(device), Some(context)) = (device, context) else {
                        return Err(Why::Failed("no Direct3D device".into()));
                    };
                    let dup = match white {
                        // (both: the composed HDR desktop comes as FP16, a full-screen SDR
                        // app as BGRA8; FP16 first, so nothing HDR is converted for us)
                        Some(_) => output
                            .cast::<IDXGIOutput5>()
                            .map_err(err)?
                            .DuplicateOutput1(
                                &device,
                                0,
                                &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM],
                            )
                            .map_err(refused)?,
                        None => output
                            .cast::<IDXGIOutput1>()
                            .map_err(err)?
                            .DuplicateOutput(&device)
                            .map_err(refused)?,
                    };
                    let from = Source::Dxgi(dup);
                    return Duplication::new((device, context), from, area, white, turn)
                        .map_err(Why::Failed);
                }
            }
        }
        Err(Why::Outside)
    }

    /// `start` for an HDR screen whose duplication is busy or turned: Windows Graphics
    /// Capture of the monitor, in FP16.
    pub fn capture((x, y, w, h): (i32, i32, u32, u32), white: f32) -> Result<Duplication, String> {
        use windows::Graphics::DirectX::DirectXPixelFormat;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint,
        };
        let err = |e: windows::core::Error| e.message();
        let middle = POINT {
            x: x + (w / 2) as i32,
            y: y + (h / 2) as i32,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: plain queries; `info` says its own size.
        let monitor = unsafe {
            let monitor = MonitorFromPoint(middle, MONITOR_DEFAULTTONULL);
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Err("no monitor there".into());
            }
            monitor
        };
        let r = info.rcMonitor;
        let (right, bottom) = (x + w as i32, y + h as i32);
        if x < r.left || y < r.top || right > r.right || bottom > r.bottom {
            return Err("the area is not on one monitor".into());
        }
        let area = D3D11_BOX {
            left: (x - r.left) as u32,
            top: (y - r.top) as u32,
            front: 0,
            right: (right - r.left) as u32,
            bottom: (bottom - r.top) as u32,
            back: 1,
        };
        let (device, context) = super::win_wgc::device().map_err(err)?;
        let item = super::win_wgc::monitor_item(monitor).map_err(err)?;
        let format = DirectXPixelFormat::R16G16B16A16Float;
        let wgc = super::win_wgc::Wgc::new(&device, item, format).map_err(err)?;
        wgc.start().map_err(err)?;
        Duplication::new((device, context), Source::Wgc(wgc), area, Some(white), 1)
    }

    /// The screen is in HDR and its frames are converted here (a GDI grab of it is not).
    pub fn hdr(&self) -> bool {
        self.hdr.is_some()
    }

    /// For the log line.
    pub fn way(&self) -> &'static str {
        match self.from {
            Source::Dxgi(_) => "duplication",
            Source::Wgc(_) => "screen capture",
        }
    }

    /// The area as of the next frame the screen shows (RGBA), waiting at most `wait`
    /// ms for one; none when nothing new was shown (or only the pointer moved).
    /// An error ends it (a mode change, the secure desktop): grab another way.
    pub fn next(&mut self, wait: u32) -> Result<Option<Vec<u8>>, String> {
        let mut frame = Vec::new();
        if !self.next_bgra(wait, &mut frame)? {
            return Ok(None);
        }
        bgra_to_rgba(&mut frame);
        Ok(Some(frame))
    }

    /// `next` for a recording: the frame as the screen has it (B, G, R, A: no swap, no
    /// allocation once `into` is as big as a frame). `true`: `into` holds it.
    pub fn next_bgra(&mut self, wait: u32, into: &mut Vec<u8>) -> Result<bool, String> {
        use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
        use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO};
        use windows::core::Interface;
        let err = |e: windows::core::Error| e.message();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(wait.into());
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            match &self.from {
                Source::Dxgi(dup) => {
                    let dup = dup.clone();
                    let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                    let mut resource = None;
                    // SAFETY: out pointers to locals.
                    match unsafe {
                        dup.AcquireNextFrame(left.as_millis() as u32, &mut info, &mut resource)
                    } {
                        Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                        Err(e) => return Err(err(e)),
                        Ok(()) => {}
                    }
                    // (0: only the pointer moved. An HDR duplication has no grab to start
                    // from, so its first frame is taken by any sign of a picture.)
                    let first_hdr = self.hdr.is_some() && self.frames == 0;
                    let shown = match first_hdr {
                        true => super::hdr::has_picture(
                            info.LastPresentTime,
                            info.AccumulatedFrames,
                            info.TotalMetadataBufferSize,
                        ),
                        false => info.LastPresentTime != 0,
                    };
                    let read = match resource {
                        Some(r) if shown => {
                            r.cast::<ID3D11Texture2D>().map_err(err).and_then(|t| {
                                self.read(&t, into, || {
                                    // SAFETY: the frame acquired above, released once copied.
                                    let _ = unsafe { dup.ReleaseFrame() };
                                })
                            })
                        }
                        _ => {
                            // SAFETY: the frame acquired above.
                            let _ = unsafe { dup.ReleaseFrame() };
                            if first_hdr && !left.is_zero() {
                                continue;
                            }
                            return Ok(false);
                        }
                    };
                    read?;
                    self.age = match info.LastPresentTime {
                        0 => std::time::Duration::ZERO,
                        t => since_present(t),
                    };
                    return Ok(true);
                }
                Source::Wgc(wgc) => {
                    let Some(frame) = wgc.newest() else {
                        if left.is_zero() {
                            return Ok(false);
                        }
                        std::thread::sleep(left.min(std::time::Duration::from_millis(2)));
                        continue;
                    };
                    let size = frame.ContentSize().map_err(err)?;
                    let t = super::win_wgc::texture(&frame).map_err(err);
                    let read = match size == wgc.size {
                        true => t.and_then(|t| self.read(&t, into, || {})),
                        false => Err("the screen's size changed".into()),
                    };
                    let _ = frame.Close();
                    return read.map(|()| true);
                }
            }
        }
    }

    /// The area of `frame`, whatever it is, into `into` (B, G, R, A); `copied` is called
    /// once the frame itself is no longer needed.
    fn read(
        &mut self,
        frame: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
        into: &mut Vec<u8>,
        copied: impl FnOnce(),
    ) -> Result<(), String> {
        use super::hdr::Kind;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
        };
        let started = std::time::Instant::now();
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: out pointer to a local.
        unsafe { frame.GetDesc(&mut desc) };
        if self.frames == 0 && self.hdr.is_some() {
            let (way, format) = (self.way(), desc.Format.0);
            if super::hdr::once(&format!("first frame {way} {format}")) {
                crate::log!("[opencircle] HDR {way}: first frame in DXGI format {format}");
            }
        }
        let from = match (super::hdr::frame_kind(desc.Format.0), &self.hdr) {
            // (a copy between unlike formats does nothing: each goes its own way)
            (Some(Kind::Sdr), _) => {
                let area = Some(&raw const self.area);
                // SAFETY: textures of our device, both B8G8R8A8; `area` is within the frame.
                unsafe {
                    self.context
                        .CopySubresourceRegion(&self.staging, 0, 0, 0, 0, frame, 0, area);
                }
                &self.staging
            }
            (Some(Kind::Hdr), Some((converter, converted))) => {
                converter.run(&self.context, frame, &self.area);
                // SAFETY: the converter's output and a staging texture of its format.
                unsafe { self.context.CopyResource(converted, &converter.output) };
                converted
            }
            _ => {
                copied();
                return Err(format!("a frame of format {}", desc.Format.0));
            }
        };
        copied();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let row = w * 4;
        // SAFETY: the mapped rows are read within `RowPitch` x height, then unmapped.
        unsafe {
            (self.context)
                .Map(from, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.message())?;
            let pitch = mapped.RowPitch as usize;
            into.clear();
            into.reserve(row * h);
            let px = mapped.pData as *const u8;
            match pitch == row {
                true => into.extend_from_slice(std::slice::from_raw_parts(px, row * h)),
                false => (0..h).for_each(|y| {
                    into.extend_from_slice(std::slice::from_raw_parts(px.add(y * pitch), row))
                }),
            }
            self.context.Unmap(from, 0);
        }
        if self.turn > 1 {
            *into = super::hdr::turn(into, self.size, self.turn);
        }
        self.frames += 1;
        self.copy += started.elapsed();
        Ok(())
    }
}

/// The screen's B, G, R, A as opaque R, G, B, A, in place.
fn bgra_to_rgba(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        *p = [p[2], p[1], p[0], 255];
    }
}
