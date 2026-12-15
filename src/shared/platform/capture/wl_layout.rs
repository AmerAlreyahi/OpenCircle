//! The scale of a Wayland screenshot. The screenshot portal returns the whole desktop in
//! physical px and tells no scale; the compositor's logical layout (`xdg-output`) does, so
//! the frozen frame, the selection and the toolbar line up at any display scaling (#169).
//! The portal's PNG is one image: with several monitors it is the one scale of them all
//! (mixed scales are not told apart: ponytail, crop per output when a desktop needs it).

/// A rectangle of the logical desktop: x, y, width, height.
pub type Logical = (i32, i32, i32, i32);

/// One output as the compositor tells it: its `xdg-output` rectangle, its current
/// `wl_output` mode (physical px) and its integer `wl_output.scale`.
#[derive(Clone, Copy, Default)]
pub struct Output {
    pub logical: Logical,
    pub mode: (i32, i32),
    pub scale: i32,
}

/// The outputs' logical rectangles with GNOME's integer-scale quirk undone: mutter without
/// fractional scaling reports `xdg-output` in physical px (logical size == mode, whatever the
/// scale), while `wl_output.scale` is 2. That rectangle is divided by the output scale. KDE,
/// wlroots and GNOME fractional report real logical px (size != mode): untouched. At scale 1,
/// or with no mode known, nothing changes (#169).
pub fn effective(outputs: &[Output]) -> Vec<Logical> {
    outputs
        .iter()
        .map(|o| {
            let (x, y, w, h) = o.logical;
            let physical = (w, h) == o.mode || (h, w) == o.mode;
            if o.scale > 1 && physical && w > 0 && h > 0 {
                (x / o.scale, y / o.scale, w / o.scale, h / o.scale)
            } else {
                o.logical
            }
        })
        .collect()
}

/// Physical px per logical px of a PNG of `png` px over the logical `outputs`; 1.0 (as
/// before) when nothing is known or the sizes do not agree. Snapped to Wayland's 1/120 steps.
pub fn scale_of(png: (u32, u32), outputs: &[Logical]) -> f32 {
    // i64: a compositor's rectangle near the i32 edges must not overflow the extent
    let right = |o: &Logical| i64::from(o.0) + i64::from(o.2);
    let bottom = |o: &Logical| i64::from(o.1) + i64::from(o.3);
    let (Some(x0), Some(y0)) = (
        outputs.iter().map(|o| i64::from(o.0)).min(),
        outputs.iter().map(|o| i64::from(o.1)).min(),
    ) else {
        return 1.0;
    };
    let w = outputs.iter().map(right).max().unwrap_or(0) - x0;
    let h = outputs.iter().map(bottom).max().unwrap_or(0) - y0;
    if w <= 0 || h <= 0 {
        return 1.0;
    }
    let (sx, sy) = (png.0 as f32 / w as f32, png.1 as f32 / h as f32);
    // both axes tell the same scale (a rounded logical size is off by under 1 px of ~2000)
    if !(1.0..=8.0).contains(&sx) || (sx - sy).abs() > 0.02 * sx {
        return 1.0;
    }
    let snapped = (sx * 120.0).round() / 120.0;
    if (snapped - 1.0).abs() < 0.005 {
        1.0
    } else {
        snapped
    }
}

/// The compositor's outputs (`None`: no Wayland, or no `xdg-output`).
#[cfg(target_os = "linux")]
pub fn logical_outputs() -> Option<Vec<Output>> {
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_output, wl_output::WlOutput, wl_registry::WlRegistry};
    use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
    use wayland_protocols::xdg::xdg_output::zv1::client::{
        zxdg_output_manager_v1::ZxdgOutputManagerV1,
        zxdg_output_v1::{Event, ZxdgOutputV1},
    };

    #[derive(Default)]
    struct State(Vec<Output>);
    impl Dispatch<ZxdgOutputV1, usize> for State {
        fn event(
            state: &mut Self,
            _: &ZxdgOutputV1,
            event: Event,
            i: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                Event::LogicalPosition { x, y } => {
                    (state.0[*i].logical.0, state.0[*i].logical.1) = (x, y)
                }
                Event::LogicalSize { width, height } => {
                    (state.0[*i].logical.2, state.0[*i].logical.3) = (width, height)
                }
                _ => {}
            }
        }
    }
    impl Dispatch<WlOutput, usize> for State {
        fn event(
            state: &mut Self,
            _: &WlOutput,
            event: wl_output::Event,
            i: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                wl_output::Event::Mode {
                    flags,
                    width,
                    height,
                    ..
                } => {
                    let current = flags
                        .into_result()
                        .is_ok_and(|f| f.contains(wl_output::Mode::Current));
                    if current {
                        state.0[*i].mode = (width, height);
                    }
                }
                wl_output::Event::Scale { factor } => state.0[*i].scale = factor,
                _ => {}
            }
        }
    }
    impl Dispatch<WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as wayland_client::Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    delegate_noop!(State: ignore ZxdgOutputManagerV1);

    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let manager: ZxdgOutputManagerV1 = globals.bind(&qh, 1..=3, ()).ok()?;
    let mut state = State::default();
    let named: Vec<(u32, u32)> = globals.contents().with_list(|list| {
        (list.iter())
            .filter(|g| g.interface == "wl_output")
            .map(|g| (g.name, g.version.min(4)))
            .collect()
    });
    for (i, (name, version)) in named.into_iter().enumerate() {
        let output: WlOutput = globals.registry().bind(name, version, &qh, i);
        state.0.push(Output {
            scale: 1,
            ..Default::default()
        });
        manager.get_xdg_output(&output, &qh, i);
    }
    for _ in 0..2 {
        queue.roundtrip(&mut state).ok()?;
    }
    Some(state.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #169: a 1920x1080 desktop at 100 / 125 / 150 / 200 % (the logical size the
    /// compositor reports, rounded) maps to its scale; 100 % stays exactly 1.0.
    #[test]
    fn the_portal_pictures_scale_is_its_size_over_the_logical_desktop() {
        let at = |png: (u32, u32), logical: Logical| scale_of(png, &[logical]);
        assert_eq!(at((1920, 1080), (0, 0, 1920, 1080)), 1.0);
        assert_eq!(at((1920, 1080), (0, 0, 1536, 864)), 1.25);
        assert_eq!(at((2560, 1440), (0, 0, 1707, 960)), 1.5); // rounded logical size
        assert_eq!(at((3840, 2160), (0, 0, 1920, 1080)), 2.0);
        // what the overlay then is: the logical desktop, the picture drawn 1:1 onto it
        let size = |scale| {
            crate::shared::platform::monitor::Place {
                px: (1920, 1080),
                scale,
                ..Default::default()
            }
            .size()
        };
        assert_eq!(size(1.0), iced::Size::new(1920.0, 1080.0));
        assert_eq!(size(1.25), iced::Size::new(1536.0, 864.0));
        assert_eq!(size(2.0), iced::Size::new(960.0, 540.0));
    }

    #[test]
    fn several_outputs_are_one_box_and_nonsense_is_one() {
        // two 1536x864 outputs side by side at 125 %
        let two = [(0, 0, 1536, 864), (1536, 0, 1536, 864)];
        assert_eq!(scale_of((3840, 1080), &two), 1.25);
        // nothing known, or a picture that does not fit the layout: as before
        assert_eq!(scale_of((1920, 1080), &[]), 1.0);
        assert_eq!(scale_of((1920, 1080), &[(0, 0, 0, 0)]), 1.0);
        assert_eq!(scale_of((1920, 1080), &[(0, 0, 3000, 600)]), 1.0);
        assert_eq!(scale_of((1000, 1000), &[(0, 0, 1920, 1080)]), 1.0);
    }

    fn out(logical: Logical, mode: (i32, i32), scale: i32) -> Output {
        Output {
            logical,
            mode,
            scale,
        }
    }
    /// The scale of a PNG over what the compositor reports (the whole of #169's rule).
    fn scale(png: (u32, u32), outputs: &[Output]) -> f32 {
        scale_of(png, &effective(outputs))
    }

    /// #169 round 2, GNOME 46 at 200 % without fractional scaling (the VM's real numbers):
    /// xdg-output says 1922x848 == the mode, wl_output.scale is 2: the scale is 2.
    #[test]
    fn gnome_integer_scale_reports_physical_px_and_the_output_scale_decides() {
        let gnome = [out((0, 0, 1922, 848), (1922, 848), 2)];
        assert_eq!(effective(&gnome), vec![(0, 0, 961, 424)]);
        assert_eq!(scale((1922, 848), &gnome), 2.0);
        // a rotated output: the logical size is the mode's, turned
        let tall = [out((0, 0, 848, 1922), (1922, 848), 2)];
        assert_eq!(scale((848, 1922), &tall), 2.0);
        // two such outputs side by side (positions are physical too)
        let two = [
            out((0, 0, 1920, 1080), (1920, 1080), 2),
            out((1920, 0, 1920, 1080), (1920, 1080), 2),
        ];
        assert_eq!(scale((3840, 1080), &two), 2.0);
    }

    /// KDE 125 % (real logical px, wl_output.scale rounded up to 2), GNOME fractional
    /// (logical layout), wlroots 200 %: the logical size differs from the mode and rules.
    #[test]
    fn real_logical_layouts_are_untouched() {
        let kde = [out((0, 0, 1024, 576), (1280, 720), 2)];
        assert_eq!(effective(&kde), vec![(0, 0, 1024, 576)]);
        assert_eq!(scale((1280, 720), &kde), 1.25);
        let gnome_fractional = [out((0, 0, 1538, 678), (1922, 848), 2)];
        assert_eq!(scale((1922, 848), &gnome_fractional), 1.25);
        let wlroots = [out((0, 0, 960, 540), (1920, 1080), 2)];
        assert_eq!(scale((1920, 1080), &wlroots), 2.0);
    }

    /// 100 % stays exactly 1.0, with or without a known mode; nonsense stays 1.0.
    #[test]
    fn scale_one_and_unknown_stay_one() {
        assert_eq!(
            scale((1920, 1080), &[out((0, 0, 1920, 1080), (1920, 1080), 1)]),
            1.0
        );
        assert_eq!(
            scale((1920, 1080), &[out((0, 0, 1920, 1080), (0, 0), 1)]),
            1.0
        );
        // scale > 1 but no mode told: the layout is taken as it is
        assert_eq!(
            scale((1920, 1080), &[out((0, 0, 1920, 1080), (0, 0), 2)]),
            1.0
        );
        assert_eq!(scale((1920, 1080), &[]), 1.0);
        assert_eq!(scale((1920, 1080), &[out((0, 0, 0, 0), (0, 0), 0)]), 1.0);
        assert_eq!(
            scale((1920, 1080), &[out((0, 0, -5, 10), (-5, 10), 2)]),
            1.0
        );
        assert_eq!(
            scale((1000, 1000), &[out((0, 0, 1922, 848), (1922, 848), 2)]),
            1.0
        );
    }
}

/// fuzz064: whatever the compositor reports, the scale is a sane number and nothing panics.
#[cfg(test)]
mod fuzz064 {
    use super::*;
    use crate::shared::fuzz_kit::prop;

    #[test]
    fn prop_wayland_scale_is_sane_for_any_outputs() {
        prop("wl scale", 20_000, |r| {
            let n = r.below(4);
            let outs: Vec<Output> = (0..n)
                .map(|_| Output {
                    logical: (r.wild_i32(), r.wild_i32(), r.wild_i32(), r.wild_i32()),
                    mode: (r.wild_i32(), r.wild_i32()),
                    scale: r.wild_i32(),
                })
                .collect();
            let eff = effective(&outs);
            let s = scale_of((r.wild_u32(), r.wild_u32()), &eff);
            assert!(s.is_finite() && (1.0..=8.0).contains(&s), "scale {s}");
        });
    }

    /// fuzz064 F4: an output at the far right of i32 (a compositor's bogus `xdg-output`)
    /// overflows `x + width` and panics the capture in debug builds. Fails today.
    #[test]
    fn fuzz064_scale_of_does_not_overflow_on_far_outputs() {
        let outs = [(i32::MAX - 10, 0, 1920, 1080)];
        let s = std::panic::catch_unwind(|| scale_of((1920, 1080), &outs));
        assert_eq!(s.ok(), Some(1.0));
        let wide = [(i32::MIN, 0, 10, 10), (i32::MAX - 20, 0, 10, 10)];
        let s = std::panic::catch_unwind(|| scale_of((1920, 1080), &wide));
        assert_eq!(s.ok(), Some(1.0));
    }
}
