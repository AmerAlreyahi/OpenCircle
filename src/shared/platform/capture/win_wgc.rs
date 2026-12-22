//! Windows Graphics Capture: the frame pool and session that a live pin (one window) and,
//! where an HDR screen's duplication is busy or the screen turned, `win.rs` (one monitor)
//! read frames from. Frames are asked for (`newest`); nothing has to subscribe.
use std::ffi::c_void;

use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{IInspectable, Interface, factory};

/// Two buffers: one being read, one the next change lands in.
const BUFFERS: i32 = 2;

/// A Direct3D device of the default adapter; a GPU-less PC (the test VM) has only WARP.
pub fn device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let make = |kind: D3D_DRIVER_TYPE| {
        let (mut device, mut context) = (None, None);
        // SAFETY: out pointers to locals; no adapter (the driver type picks).
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        Ok((device.unwrap(), context.unwrap()))
    };
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP))
}

fn interop() -> windows::core::Result<IGraphicsCaptureItemInterop> {
    factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
}

pub fn window_item(window: isize) -> windows::core::Result<GraphicsCaptureItem> {
    let interop = interop()?;
    // SAFETY: a window handle; a dead one fails.
    unsafe { interop.CreateForWindow(HWND(window as *mut c_void)) }
}

pub fn monitor_item(monitor: HMONITOR) -> windows::core::Result<GraphicsCaptureItem> {
    let interop = interop()?;
    // SAFETY: a monitor handle; a gone one fails.
    unsafe { interop.CreateForMonitor(monitor) }
}

/// One item's capture. Closed when dropped.
pub struct Wgc {
    d3d: IDirect3DDevice,
    pub pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// The pool's frame size.
    pub size: SizeInt32,
    pub item: GraphicsCaptureItem,
}

impl Wgc {
    /// Ready to `start`: no pointer in the frames, and no yellow border where Windows lets
    /// it be turned off (Windows 10 before 2004 / 2104 keeps them).
    pub fn new(
        device: &ID3D11Device,
        item: GraphicsCaptureItem,
        format: DirectXPixelFormat,
    ) -> windows::core::Result<Wgc> {
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: a live DXGI device of ours.
        let inspectable: IInspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?;
        let d3d: IDirect3DDevice = inspectable.cast()?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, format, BUFFERS, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        Ok(Wgc {
            d3d,
            pool,
            session,
            size,
            item,
        })
    }

    pub fn start(&self) -> windows::core::Result<()> {
        self.session.StartCapture()
    }

    /// Frames of another format or size from now.
    pub fn recreate(
        &mut self,
        format: DirectXPixelFormat,
        size: SizeInt32,
    ) -> windows::core::Result<()> {
        self.pool.Recreate(&self.d3d, format, BUFFERS, size)?;
        self.size = size;
        Ok(())
    }

    /// The newest frame waiting, the older ones dropped. The caller closes it.
    pub fn newest(&self) -> Option<Direct3D11CaptureFrame> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        newest
    }
}

/// The D3D11 texture behind a frame.
pub fn texture(frame: &Direct3D11CaptureFrame) -> windows::core::Result<ID3D11Texture2D> {
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    // SAFETY: the frame's surface is a D3D11 texture of our device.
    unsafe { access.GetInterface() }
}

impl Drop for Wgc {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
