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
    let (x, y, width, height) = m.rect;
    let white = super::win_hdr::sdr_white(x + (width / 2) as i32, y + (height / 2) as i32);
    Ok(Frame {
        rgba: super::hdr::picture(
            white,
            |_| super::win_hdr::grab(m.rect),
            || grab_rect(m.rect),
        )?,
        width,
        height,
        x,
        y,
        scale: m.scale,
    })
}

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
/// keep out of captures and the pointer. Closed when dropped.
pub struct Duplication {
    context: windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
    dup: windows::Win32::Graphics::Dxgi::IDXGIOutputDuplication,
    staging: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    /// An HDR screen: its FP16 frames are made 8-bit on the GPU before the staging copy.
    hdr: Option<super::win_hdr::Converter>,
    area: windows::Win32::Graphics::Direct3D11::D3D11_BOX,
    size: (u32, u32),
    /// Frames read and the time copying them took (the log line).
    pub frames: u32,
    pub copy: std::time::Duration,
    /// How long before `next` returned it the screen showed the last frame read (its present time).
    pub age: std::time::Duration,
}

/// A duplication of an HDR output in scRGB (FP16), and its conversion to 8-bit.
fn duplicate_hdr(
    output: &windows::Win32::Graphics::Dxgi::IDXGIOutput,
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    size: (u32, u32),
    white: f32,
) -> Result<
    (
        windows::Win32::Graphics::Dxgi::IDXGIOutputDuplication,
        super::win_hdr::Converter,
    ),
    String,
> {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;
    use windows::Win32::Graphics::Dxgi::IDXGIOutput5;
    use windows::core::Interface;
    let converter = super::win_hdr::Converter::new(device, size, white)?;
    let output = output.cast::<IDXGIOutput5>().map_err(|e| e.message())?;
    // SAFETY: a live output and device; the format list is read during the call only.
    let dup = unsafe { output.DuplicateOutput1(device, 0, &[DXGI_FORMAT_R16G16B16A16_FLOAT]) }
        .map_err(|e| e.message())?;
    Ok((dup, converter))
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
    /// For `region` (physical desktop px), wholly on one unrotated monitor.
    pub fn start((x, y, w, h): (i32, i32, u32, u32)) -> Result<Duplication, String> {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
            D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice,
        };
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY,
            DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
        };
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1};
        use windows::core::Interface;
        let err = |e: windows::core::Error| e.message();
        if w == 0 || h == 0 {
            return Err("nothing to grab".into());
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
                    if ![DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED]
                        .contains(&desc.Rotation)
                    {
                        return Err("a rotated monitor".into());
                    }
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
                        return Err("no Direct3D device".into());
                    };
                    let hdr = super::win_hdr::sdr_white(r.left, r.top).and_then(|white| {
                        duplicate_hdr(&output, &device, (w, h), white)
                            .map_err(|why| super::hdr::failed(&why))
                            .ok()
                            .inspect(|_| {
                                crate::log!(
                                    "[opencircle] screen frames: HDR screen, SDR white {white:.0} nits"
                                )
                            })
                    });
                    let (dup, hdr) = match hdr {
                        Some((dup, converter)) => (dup, Some(converter)),
                        None => {
                            let output = output.cast::<IDXGIOutput1>().map_err(err)?;
                            (output.DuplicateOutput(&device).map_err(err)?, None)
                        }
                    };
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: w,
                        Height: h,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: match hdr {
                            Some(_) => super::win_hdr::Converter::FORMAT,
                            None => DXGI_FORMAT_B8G8R8A8_UNORM,
                        },
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    };
                    let mut staging = None;
                    device
                        .CreateTexture2D(&desc, None, Some(&mut staging))
                        .map_err(err)?;
                    let at = |v: i32, from: i32| (v - from) as u32;
                    return Ok(Duplication {
                        context,
                        dup,
                        staging: staging.ok_or("no staging texture")?,
                        hdr,
                        area: D3D11_BOX {
                            left: at(x, r.left),
                            top: at(y, r.top),
                            front: 0,
                            right: at(right, r.left),
                            bottom: at(bottom, r.top),
                            back: 1,
                        },
                        size: (w, h),
                        frames: 0,
                        copy: Default::default(),
                        age: Default::default(),
                    });
                }
            }
        }
        Err("the area is not on one monitor".into())
    }

    /// The screen is in HDR and its frames are converted here (a GDI grab of it is not).
    pub fn hdr(&self) -> bool {
        self.hdr.is_some()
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
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, ID3D11Texture2D,
        };
        use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO};
        use windows::core::Interface;
        let err = |e: windows::core::Error| e.message();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // SAFETY: COM calls on interfaces we hold; the frame is released
        // before the staging copy is read; the mapped rows are read within
        // `RowPitch` x height, then unmapped.
        unsafe {
            match self.dup.AcquireNextFrame(wait, &mut info, &mut resource) {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(e) => return Err(err(e)),
                Ok(()) => {}
            }
            let started = std::time::Instant::now();
            // (0: only the pointer moved. An HDR duplication's first frame counts even
            // so: it holds the desktop, and there is no grab to start from.)
            let first_hdr = self.hdr.is_some() && self.frames == 0;
            let copied = match (info.LastPresentTime, resource) {
                (0, _) if !first_hdr => Ok(false),
                (_, None) => Ok(false),
                (_, Some(r)) => r.cast::<ID3D11Texture2D>().map(|t| {
                    match &self.hdr {
                        Some(converter) => {
                            converter.run(&self.context, &t, &self.area);
                            self.context.CopyResource(&self.staging, &converter.output);
                        }
                        None => {
                            let (to, area) = (&self.staging, Some(&raw const self.area));
                            self.context
                                .CopySubresourceRegion(to, 0, 0, 0, 0, &t, 0, area);
                        }
                    }
                    true
                }),
            };
            let _ = self.dup.ReleaseFrame();
            if !copied.map_err(err)? {
                return Ok(false);
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            (self.context)
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(err)?;
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let (row, pitch) = (w * 4, mapped.RowPitch as usize);
            into.clear();
            into.reserve(row * h);
            let from = mapped.pData as *const u8;
            match pitch == row {
                true => into.extend_from_slice(std::slice::from_raw_parts(from, row * h)),
                false => (0..h).for_each(|y| {
                    into.extend_from_slice(std::slice::from_raw_parts(from.add(y * pitch), row))
                }),
            }
            self.context.Unmap(&self.staging, 0);
            self.age = match info.LastPresentTime {
                0 => std::time::Duration::ZERO,
                t => since_present(t),
            };
            self.frames += 1;
            self.copy += started.elapsed();
            Ok(true)
        }
    }
}

/// The screen's B, G, R, A as opaque R, G, B, A, in place.
fn bgra_to_rgba(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        *p = [p[2], p[1], p[0], 255];
    }
}
