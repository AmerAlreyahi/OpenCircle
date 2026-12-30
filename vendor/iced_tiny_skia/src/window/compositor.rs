use crate::core::{Color, Rectangle, Size};
use crate::graphics::compositor::{self, Information};
use crate::graphics::damage;
use crate::graphics::error::{self, Error};
use crate::graphics::{self, Shell, Viewport};
use crate::{Layer, Renderer, Settings};

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};

/// OpenCircle patch: only the redrawn rectangles go to the window on X11 too
/// while this is set: with a compositor the X server keeps every window's
/// pixels (OpenCircle sets it while its live layer runs on a composited X11).
pub static CHANGES_ONLY: AtomicBool = AtomicBool::new(false);

/// OpenCircle patch (W61): the window's client size now (physical px), where
/// the app can tell (Windows: OpenCircle sets it). A window the app resized
/// itself (`SetWindowPos`) shows the system's copy of its old picture until
/// iced draws its new size; a frame of the OLD size presented meanwhile (only
/// its changed rectangles, #23) lands at the top-left over that copy: the
/// AI chat showed twice, half see-through, through a resize drag. Such a frame
/// is not presented; the frame at the new size is drawn whole.
pub static WINDOW_SIZE: std::sync::OnceLock<
    fn(&dyn raw_window_handle::HasWindowHandle) -> Option<(u32, u32)>,
> = std::sync::OnceLock::new();

/// OpenCircle patch: a window drawn with per-pixel alpha that the system's
/// own present can't show (Windows: a floating widget through DirectComposition):
/// gets the frame instead of softbuffer. Arguments: the window's handle, the whole
/// picture (premultiplied BGRA, `width` x `height`), the redrawn rectangles
/// (`None`: all). `true`: shown, softbuffer presents nothing.
pub use softbuffer::Rect as DamageRect;
pub type AlphaPresent = fn(
    raw_window_handle::RawWindowHandle,
    &[u32],
    (u32, u32),
    Option<&[DamageRect]>,
) -> bool;
pub static ALPHA_PRESENT: std::sync::OnceLock<AlphaPresent> =
    std::sync::OnceLock::new();

pub struct Compositor {
    context: softbuffer::Context<Box<dyn compositor::Display>>,
    settings: Settings,
}

pub struct Surface {
    window: softbuffer::Surface<
        Box<dyn compositor::Display>,
        Box<dyn compositor::Window>,
    >,
    clip_mask: tiny_skia::Mask,
    layer_stack: VecDeque<Vec<Layer>>,
    /// OpenCircle patch: what each of those frames had scrolled (`crate::scroll`).
    moves: VecDeque<Option<(Rectangle, f32)>>,
    background_color: Color,
    max_age: u8,
}

impl crate::graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = Surface;

    async fn with_backend(
        settings: graphics::Settings,
        display: impl compositor::Display,
        _compatible_window: impl compositor::Window,
        _shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, Error> {
        match backend {
            None | Some("tiny-skia") | Some("tiny_skia") => {
                Ok(new(settings.into(), display))
            }
            Some(backend) => Err(Error::GraphicsAdapterNotFound {
                backend: "tiny-skia",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let window = softbuffer::Surface::new(
            &self.context,
            Box::new(window.clone()) as _,
        )
        .expect("Create softbuffer surface for window");

        let mut surface = Surface {
            window,
            clip_mask: tiny_skia::Mask::new(1, 1).expect("Create clip mask"),
            layer_stack: VecDeque::new(),
            moves: VecDeque::new(),
            background_color: Color::BLACK,
            max_age: 0,
        };

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        surface
            .window
            .resize(
                NonZeroU32::new(width).expect("Non-zero width"),
                NonZeroU32::new(height).expect("Non-zero height"),
            )
            .expect("Resize surface");

        surface.clip_mask =
            tiny_skia::Mask::new(width, height).expect("Create clip mask");
        surface.layer_stack.clear();
    }

    fn information(&self) -> Information {
        Information {
            adapter: String::from("CPU"),
            backend: String::from("tiny-skia"),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        present(
            renderer,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        screenshot(renderer, viewport, background_color)
    }
}

pub fn new(
    settings: Settings,
    display: impl compositor::Display,
) -> Compositor {
    #[allow(unsafe_code)]
    let context = softbuffer::Context::new(Box::new(display) as _)
        .expect("Create softbuffer context");

    Compositor { context, settings }
}

pub fn present(
    renderer: &mut Renderer,
    surface: &mut Surface,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    let physical_size = viewport.physical_size();

    // OpenCircle patch (W61): drawn for a size the window no longer has
    let window: &dyn raw_window_handle::HasWindowHandle =
        &**surface.window.window();
    if let Some(now) = WINDOW_SIZE.get().and_then(|size| size(window))
        && now != (physical_size.width, physical_size.height)
    {
        surface.layer_stack.clear();
        return Ok(());
    }

    // OpenCircle patch: a window with a see-through background (a floating
    // widget) gets per-pixel alpha on Wayland (softbuffer's ARGB format).
    let raw = window.window_handle().ok().map(|h| h.as_raw());
    softbuffer::set_alpha(background_color.a < 1.0);
    let mut buffer = surface
        .window
        .buffer_mut()
        .map_err(|_| compositor::SurfaceError::Lost)?;

    let last_layers = {
        let age = buffer.age();

        surface.max_age = surface.max_age.max(age);
        surface.layer_stack.truncate(surface.max_age as usize);

        if age > 0 {
            surface.layer_stack.get(age as usize - 1)
        } else {
            None
        }
    };

    // OpenCircle patch: a scrolled area's pixels are copied to their new place
    // (with two buffers in turn, as on Wayland, this one is two frames old: moved by both)
    surface.moves.push_front(crate::scroll::hint(viewport.scale_factor()));
    surface.moves.truncate(4);
    let hint = crate::scroll::since(surface.moves.iter().take(buffer.age() as usize));
    let copied = match (last_layers, hint) {
        (Some(last), Some(hint)) if surface.background_color == background_color => {
            crate::scroll::copy(
                bytemuck::cast_slice_mut(&mut buffer),
                physical_size.width as usize,
                last,
                renderer.layers(),
                viewport.scale_factor(),
                hint,
            )
        }
        _ => None,
    };
    let (copied, moved) = copied.unzip();

    let damage = copied.or_else(|| last_layers
        .and_then(|last_layers| {
            (surface.background_color == background_color).then(|| {
                Layer::frame_damage(last_layers, renderer.layers())
            })
        }))
        .unwrap_or_else(|| vec![Rectangle::with_size(viewport.logical_size())]);

    // OpenCircle patch (#23): on Windows only the redrawn rectangles go to
    // the window (upstream copied the whole buffer every frame: a full-screen
    // blit for each frame of a small animation). DWM keeps every window's
    // last picture, so the rest is still there. A frame with nothing redrawn
    // (an expose: the window shown or uncovered) still copies it all.
    // ponytail: Windows only; X11 without a compositor loses covered pixels,
    // and an expose there can come with a change in the same frame.
    let mut shown: Option<Vec<softbuffer::Rect>> = None;

    if damage.is_empty() {
        if let Some(last_layers) = last_layers {
            surface.layer_stack.push_front(last_layers.clone());
        }
    } else {
        surface.layer_stack.push_front(renderer.layers().to_vec());
        surface.background_color = background_color;

        let damage = damage::group(
            damage,
            Rectangle::with_size(viewport.logical_size()),
        );

        let mut pixels = tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut buffer),
            physical_size.width,
            physical_size.height,
        )
        .expect("Create pixel map");

        renderer.draw(
            &mut pixels,
            &mut surface.clip_mask,
            viewport,
            &damage,
            background_color,
        );

        if cfg!(windows) || CHANGES_ONLY.load(Ordering::Relaxed) {
            let mut all = damage;
            all.extend(moved);
            shown = Some(physical(&all, viewport));
        }
    }

    on_pre_present();
    if background_color.a < 1.0
        && let Some(show) = ALPHA_PRESENT.get()
        && let Some(raw) = raw
        && show(
            raw,
            &buffer,
            (physical_size.width, physical_size.height),
            shown.as_deref(),
        )
    {
        return Ok(());
    }
    match shown {
        Some(rects) => buffer.present_with_damage(&rects),
        None => buffer.present(),
    }
    .map_err(|_| compositor::SurfaceError::Lost)
}

/// OpenCircle patch (#23): `damage` (logical) as whole physical pixels,
/// every pixel `Renderer::draw` may have touched in it.
fn physical(damage: &[Rectangle], viewport: &Viewport) -> Vec<softbuffer::Rect> {
    let size = viewport.physical_size();
    let scale = viewport.scale_factor();
    damage
        .iter()
        .filter_map(|r| {
            let r = *r * scale;
            let x0 = (r.x.floor().max(0.0) as u32).min(size.width);
            let y0 = (r.y.floor().max(0.0) as u32).min(size.height);
            let x1 = ((r.x + r.width).ceil().max(0.0) as u32).min(size.width);
            let y1 = ((r.y + r.height).ceil().max(0.0) as u32).min(size.height);
            Some(softbuffer::Rect {
                x: x0,
                y: y0,
                width: NonZeroU32::new(x1.saturating_sub(x0))?,
                height: NonZeroU32::new(y1.saturating_sub(y0))?,
            })
        })
        .collect()
}

pub fn screenshot(
    renderer: &mut Renderer,
    viewport: &Viewport,
    background_color: Color,
) -> Vec<u8> {
    let size = viewport.physical_size();

    let mut offscreen_buffer: Vec<u32> =
        vec![0; size.width as usize * size.height as usize];

    let mut clip_mask = tiny_skia::Mask::new(size.width, size.height)
        .expect("Create clip mask");

    renderer.draw(
        &mut tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut offscreen_buffer),
            size.width,
            size.height,
        )
        .expect("Create offscreen pixel map"),
        &mut clip_mask,
        viewport,
        &[Rectangle::with_size(Size::new(
            size.width as f32,
            size.height as f32,
        ))],
        background_color,
    );

    offscreen_buffer.iter().fold(
        Vec::with_capacity(offscreen_buffer.len() * 4),
        |mut acc, pixel| {
            const A_MASK: u32 = 0xFF_00_00_00;
            const R_MASK: u32 = 0x00_FF_00_00;
            const G_MASK: u32 = 0x00_00_FF_00;
            const B_MASK: u32 = 0x00_00_00_FF;

            let a = ((A_MASK & pixel) >> 24) as u8;
            let r = ((R_MASK & pixel) >> 16) as u8;
            let g = ((G_MASK & pixel) >> 8) as u8;
            let b = (B_MASK & pixel) as u8;

            acc.extend([r, g, b, a]);
            acc
        },
    )
}
