//! The Windows side of HDR capture (`hdr.rs`): which screens are in HDR and their SDR white
//! level (followed while the app runs), and the GPU conversion of FP16 frames (`hdr.hlsl`).
//! The screen list kept until DXGI says it changed, and the white level query, are adapted
//! from Piik's `capture/sdr.rs` (MIT, Copyright (c) 2026 TNTcraft and Piik contributors;
//! docs/NOTICE.md). The conversion is OpenCircle's own.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_UNORDERED_ACCESS, D3D11_BOX,
    D3D11_BUFFER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    ID3D11Buffer, ID3D11ComputeShader, ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::core::{Interface, s};

use super::hdr::{self, Display, Screen};

/// The screens as DXGI had them when `factory` was made; it stops being current when a
/// display is added, removed or changes its mode (HDR on or off too).
struct Screens {
    factory: IDXGIFactory1,
    displays: Vec<Display>,
    /// Each one's GDI device name (the white level is asked by it).
    names: Vec<[u16; 32]>,
}

// SAFETY: a DXGI factory is free-threaded; it is only used under the mutex.
unsafe impl Send for Screens {}

fn screens() -> windows::core::Result<Screens> {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    // (DXGI gives the screens' places in the asking thread's px. Asked before the app was DPI
    // aware, a 200 % HDR laptop panel was listed at half its size: the middle of a recording
    // was not on it, and its linear frames were taken as an SDR screen's.)
    // SAFETY: sets this thread's DPI awareness for the listing and puts it back.
    unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let listed = list_screens();
        SetThreadDpiAwarenessContext(before);
        listed
    }
}

fn list_screens() -> windows::core::Result<Screens> {
    // SAFETY: COM enumeration on interfaces made here; `GetDesc1` returns by value.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let (mut displays, mut names) = (Vec::new(), Vec::new());
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else {
                break;
            };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else {
                    break;
                };
                let Ok(desc) = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1()) else {
                    continue;
                };
                let r = desc.DesktopCoordinates;
                displays.push(Display {
                    rect: (
                        r.left,
                        r.top,
                        (r.right - r.left).max(0) as u32,
                        (r.bottom - r.top).max(0) as u32,
                    ),
                    color_space: desc.ColorSpace.0,
                });
                names.push(desc.DeviceName);
            }
        }
        Ok(Screens {
            factory,
            displays,
            names,
        })
    }
}

static SCREENS: Mutex<Option<Screens>> = Mutex::new(None);
static LISTS: AtomicU64 = AtomicU64::new(0);

/// Which screen list is current: it changes when the screens do (see `screen`).
pub fn list() -> u64 {
    LISTS.load(Ordering::Relaxed)
}

/// The screen list, made again only when DXGI says it is no longer current.
fn current() -> std::sync::MutexGuard<'static, Option<Screens>> {
    let mut kept = SCREENS.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: a plain query on our factory.
    if !(kept.as_ref()).is_some_and(|s| unsafe { s.factory.IsCurrent().as_bool() }) {
        LISTS.fetch_add(1, Ordering::Relaxed);
        *kept = screens()
            .map_err(|e| hdr::failed("screen list", &e.message()))
            .ok();
        for d in kept.iter().flat_map(|s| &s.displays) {
            let ((x, y, w, h), space) = (d.rect, d.color_space);
            crate::log!("[opencircle] screen {w}x{h} at ({x}, {y}): colour space {space}");
        }
    }
    kept
}

/// Lists the screens before anything is captured, and again soon after a display change, so
/// no capture waits for it.
// ponytail: a look every 3 s (`IsCurrent` is a flag read); a WM_DISPLAYCHANGE window if it
// ever shows up in a profile.
pub fn warm() {
    std::thread::spawn(|| {
        loop {
            drop(current());
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    });
}

/// What the screen holding most of the middle of `area` (physical desktop px) is. Cheap on
/// an SDR screen; on an HDR one the white level is asked each time (the user's slider changes
/// it without any other sign).
pub fn screen((x, y, w, h): (i32, i32, u32, u32)) -> Screen {
    let kept = current();
    let Some(s) = kept.as_ref() else {
        return Screen::Sdr;
    };
    match hdr::hdr_at(&s.displays, x + (w / 2) as i32, y + (h / 2) as i32) {
        None => Screen::Sdr,
        Some(at) => white_level(&s.names[at]).map_or(Screen::Unknown, Screen::Hdr),
    }
}

/// The user's "SDR content brightness" on the screen named `device`, in nits.
fn white_level(device: &[u16; 32]) -> Option<f32> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
        QueryDisplayConfig,
    };
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    let level = || -> Option<u32> {
        // SAFETY: each call gets buffers of the sizes asked just before, and request
        // structures whose header says their own type and size.
        unsafe {
            // (the display list can change between the two calls: asked again)
            let mut path = Vec::new();
            for _ in 0..5 {
                let (mut paths, mut modes) = (0, 0);
                if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes)
                    != ERROR_SUCCESS
                {
                    return None;
                }
                path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
                let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
                let status = QueryDisplayConfig(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut paths,
                    path.as_mut_ptr(),
                    &mut modes,
                    mode.as_mut_ptr(),
                    None,
                );
                path.truncate(paths as usize);
                match status {
                    ERROR_SUCCESS => break,
                    ERROR_INSUFFICIENT_BUFFER => path.clear(),
                    _ => return None,
                }
            }
            for path in &path {
                let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of_val(&name) as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                };
                let up_to_nul = |s: &[u16; 32]| s.split(|&c| c == 0).next().map(<[u16]>::to_vec);
                if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                    || up_to_nul(&name.viewGdiDeviceName) != up_to_nul(device)
                {
                    continue;
                }
                let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
                white.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of_val(&white) as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                };
                return (DisplayConfigGetDeviceInfo(&mut white.header) == 0)
                    .then_some(white.SDRWhiteLevel);
            }
            None
        }
    };
    hdr::white_nits(level().unwrap_or(0))
}

/// The shader, compiled once per run (Windows' own d3dcompiler_47.dll).
fn bytecode() -> Result<&'static [u8], String> {
    static CODE: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    let compile = || {
        let source = include_str!("hdr.hlsl");
        let (mut code, mut errors) = (None, None);
        // SAFETY: the source pointer and length are one string's; the blobs are read
        // while they live, within their own sizes.
        unsafe {
            let done = D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                None,
                None,
                None,
                s!("main"),
                s!("cs_5_0"),
                0,
                0,
                &mut code,
                Some(&mut errors),
            );
            let bytes = |b: &windows::Win32::Graphics::Direct3D::ID3DBlob| {
                std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                    .to_vec()
            };
            if let Err(e) = done {
                let why = errors.map(|b| String::from_utf8_lossy(&bytes(&b)).into_owned());
                return Err(why.unwrap_or_else(|| e.message()));
            }
            code.map(|b| bytes(&b)).ok_or_else(|| "no shader".into())
        }
    };
    CODE.get_or_init(compile).as_deref().map_err(Clone::clone)
}

/// FP16 frames of one size to 8-bit on the GPU (bytes B, G, R, A in an RGBA8 texture).
pub struct Converter {
    shader: ID3D11ComputeShader,
    white: ID3D11Buffer,
    input: ID3D11Texture2D,
    input_view: ID3D11ShaderResourceView,
    pub output: ID3D11Texture2D,
    output_view: ID3D11UnorderedAccessView,
    size: (u32, u32),
}

impl Converter {
    /// The format `output` (and a staging texture that reads it) has.
    pub const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

    pub fn new(device: &ID3D11Device, (w, h): (u32, u32), white: f32) -> Result<Self, String> {
        let err = |e: windows::core::Error| e.message();
        let texture = |format, bind: u32| -> Result<ID3D11Texture2D, String> {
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
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: bind,
                ..Default::default()
            };
            let mut t = None;
            // SAFETY: a valid description; out pointer to a local.
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut t)) }.map_err(err)?;
            t.ok_or_else(|| "no texture".into())
        };
        let input = texture(
            DXGI_FORMAT_R16G16B16A16_FLOAT,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
        )?;
        let output = texture(Self::FORMAT, D3D11_BIND_UNORDERED_ACCESS.0 as u32)?;
        let constants = [80.0 / white.max(80.0), 0.0, 0.0, 0.0];
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of_val(&constants) as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: constants.as_ptr().cast(),
            ..Default::default()
        };
        let (mut white, mut shader, mut input_view, mut output_view) = (None, None, None, None);
        let code = bytecode()?;
        // SAFETY: descriptions and data of the sizes they say, out pointers to locals.
        unsafe {
            device
                .CreateBuffer(&desc, Some(&data), Some(&mut white))
                .map_err(err)?;
            device
                .CreateComputeShader(code, None, Some(&mut shader))
                .map_err(err)?;
            device
                .CreateShaderResourceView(&input, None, Some(&mut input_view))
                .map_err(err)?;
            device
                .CreateUnorderedAccessView(&output, None, Some(&mut output_view))
                .map_err(err)?;
        }
        Ok(Converter {
            shader: shader.ok_or("no shader")?,
            white: white.ok_or("no buffer")?,
            input,
            input_view: input_view.ok_or("no view")?,
            output,
            output_view: output_view.ok_or("no view")?,
            size: (w, h),
        })
    }

    /// `area` (of the converter's size) of the FP16 `frame`, converted into `output`.
    pub fn run(&self, context: &ID3D11DeviceContext, frame: &ID3D11Texture2D, area: &D3D11_BOX) {
        let groups = (self.size.0.div_ceil(8), self.size.1.div_ceil(8));
        // SAFETY: resources of the context's device; the views are unbound after.
        unsafe {
            context.CopySubresourceRegion(&self.input, 0, 0, 0, 0, frame, 0, Some(area));
            context.CSSetShader(&self.shader, None);
            context.CSSetConstantBuffers(0, Some(&[Some(self.white.clone())]));
            context.CSSetShaderResources(0, Some(&[Some(self.input_view.clone())]));
            let out = Some(self.output_view.clone());
            context.CSSetUnorderedAccessViews(0, 1, Some(&raw const out), None);
            context.Dispatch(groups.0, groups.1, 1);
            let none: Option<ID3D11UnorderedAccessView> = None;
            context.CSSetUnorderedAccessViews(0, 1, Some(&raw const none), None);
            context.CSSetShaderResources(0, Some(&[None]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_USAGE_STAGING, D3D11CreateDevice,
    };

    /// H-01-AC6 (Windows, runs on WARP, no screen needed): the shader gives the same bytes as
    /// `hdr::pixel` (within a rounding step), in B, G, R, A order, at 80, 200 and 480 nits.
    #[test]
    fn h_01_ac6_the_shader_is_the_same_conversion() {
        // half floats and their values: 0, 0.0625, 0.25, 1, 2.5, 6, 12.5, -0.5
        const S: [(u16, f32); 8] = [
            (0x0000, 0.0),
            (0x2c00, 0.0625),
            (0x3400, 0.25),
            (0x3c00, 1.0),
            (0x4100, 2.5),
            (0x4600, 6.0),
            (0x4a40, 12.5),
            (0xb800, -0.5),
        ];
        let (w, h) = (64u32, 9u32); // (9: a partial thread group)
        let pick = |i: u32| [i % 8, i / 8 % 8, i / 64 % 8].map(|k| S[k as usize]);
        let data: Vec<u16> = (0..w * h)
            .flat_map(|i| {
                let p = pick(i);
                [p[0].0, p[1].0, p[2].0, 0x3c00]
            })
            .collect();
        let (mut device, mut context) = (None, None);
        // SAFETY: out pointers to locals.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .unwrap();
        }
        let (device, context) = (device.unwrap(), context.unwrap());
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: data.as_ptr().cast(),
            SysMemPitch: w * 8,
            SysMemSlicePitch: 0,
        };
        let mut source = None;
        // SAFETY: `init` points at `h` rows of `w` FP16 pixels.
        unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut source)) }.unwrap();
        let source = source.unwrap();
        desc.Format = Converter::FORMAT;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        // SAFETY: a valid description; out pointer to a local.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging)) }.unwrap();
        let staging = staging.unwrap();
        let area = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: w,
            bottom: h,
            back: 1,
        };
        for white in [80.0, 200.0, 480.0] {
            let converter = Converter::new(&device, (w, h), white).unwrap();
            converter.run(&context, &source, &area);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: the staging copy is read within its mapped rows, then unmapped.
            unsafe {
                context.CopyResource(&staging, &converter.output);
                context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .unwrap();
                for i in 0..w * h {
                    let at = (i / w) as usize * mapped.RowPitch as usize + (i % w) as usize * 4;
                    let got = std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(at), 4);
                    let [r, g, b] = hdr::pixel(pick(i).map(|s| s.1), 80.0 / white);
                    for (got, want) in got.iter().zip([b, g, r, 255]) {
                        assert!(
                            got.abs_diff(want) <= 1,
                            "pixel {i} at {white}: {got} {want}"
                        );
                    }
                }
                context.Unmap(&staging, 0);
            }
        }
    }
}
