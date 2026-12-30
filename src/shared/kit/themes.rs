//! The app themes as data, ten dark and five light: the design's 12 (`newdesing/styles/tokens.css`, solid
//! values; names from `core/theme-context.js`), and the theme in use.
//! Glass values and shadows are not ported: the CPU renderer draws neither
//! (glass returns with the GPU renderer). Field names follow the design's
//! variables (`--app-bg-solid` = `bg`, `--ui-elevated-bg` = `elevated`, …).

use std::cell::Cell;

use iced::Color;

use super::colour::mix;
use super::glass::{Pieces, least, over};

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub light: bool,
    /// The theme card's three dots: background, elevated, accent.
    pub swatch: [Color; 3],
    pub c: Colours,
}

#[derive(Debug, PartialEq)]
pub struct Colours {
    /// `--app-*-solid`: the opaque surfaces (`Material`).
    pub bg: Color,
    pub sidebar: Color,
    pub widget: Color,
    pub dropdown: Color,
    pub track: Color,
    /// `--app-track-glass`: a recessed panel laid over a window (the setup's progress).
    pub track_glass: Color,
    /// The Studio's dark stage (Settings > Studio > Background > Dark): the same in every theme.
    pub canvas_dark: Color,
    /// `--ui-elevated-*`: buttons, the chosen segment; `elevated_hi` is the 1 px top line.
    pub elevated: Color,
    pub elevated_hover: Color,
    pub elevated_hi: Color,
    pub elevated_border: Color,
    /// `--ui-card-*`; light themes ring a selected card in `card_ring`.
    pub card_idle: Color,
    pub card_selected: Color,
    pub card_ring: Option<Color>,
    /// `--app-rim-border`, `--app-divider`, `--app-hover-bg`, `--app-keycap-*`.
    pub rim: Color,
    pub divider: Color,
    pub hover: Color,
    pub keycap: Color,
    pub keycap_border: Color,
    pub text: Color,
    pub text_sub: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
}

/// The OS mode setting: Light / Dark / System.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    System,
    Light,
    Dark,
}

thread_local! {
    /// The UI thread's theme (tests render several side by side, one per thread).
    static CURRENT: Cell<&'static Theme> = const { Cell::new(&SAPPHIRE) };
}

/// The theme in use.
pub fn current() -> &'static Theme {
    CURRENT.get()
}

pub fn set(theme: &'static Theme) {
    CURRENT.set(theme);
}

/// `f` with `theme` in use, then the one before (also after a panic).
pub fn scoped<T>(theme: &'static Theme, f: impl FnOnce() -> T) -> T {
    struct Back(&'static Theme);
    impl Drop for Back {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _back = Back(CURRENT.replace(theme));
    f()
}

/// The colours of the theme in use (what the components draw with).
pub fn c() -> &'static Colours {
    &current().c
}

/// A page's section box (owner, 2026-12-28: no outline, no lines): a little apart from the
/// content card it lies on, lighter in a dark theme, darker in a light one.
pub fn soft() -> Color {
    let t = current();
    match t.light {
        true => mix(t.c.widget, t.c.sidebar, 0.55),
        false => mix(t.c.widget, t.c.elevated, 0.55),
    }
}

/// The Studio's canvas behind the picture: the design's `--cvbg` where it has one (Daylight #eceff5,
/// Sapphire #08101f), else the theme's `track`.
pub fn canvas() -> Color {
    let t = current();
    match t.id {
        "daylight" => Color::from_rgb8(0xec, 0xef, 0xf5),
        "sapphire" => Color::from_rgb8(0x08, 0x10, 0x1f),
        _ => t.c.track,
    }
}

/// The text on a `fill` (an Accent button's): the kit's dark `ON_ACCENT`, or
/// white where that reads under 4.5:1 (Daylight's blue: 3.9:1 dark, 5.2:1
/// white).
pub fn on(fill: Color) -> Color {
    let dark = super::tokens::fixed::ON_ACCENT;
    match contrast(dark, fill) >= 4.5 {
        true => dark,
        false => Color::WHITE,
    }
}

/// WCAG contrast of two opaque colours.
pub fn contrast(a: Color, b: Color) -> f32 {
    let lum = |c: Color| {
        let f = |v: f32| match v <= 0.04045 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    };
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The theme to show: the dark pick or the light pick (theme ids) by `mode`,
/// `System` following the OS. An unknown id, or one of the other mode, falls
/// back to Sapphire / Daylight.
pub fn resolve(mode: Mode, dark: &str, light: &str, os_dark: bool) -> &'static Theme {
    let light_mode = match mode {
        Mode::Light => true,
        Mode::Dark => false,
        Mode::System => !os_dark,
    };
    let (id, fallback) = match light_mode {
        true => (light, &DAYLIGHT),
        false => (dark, &SAPPHIRE),
    };
    THEMES
        .into_iter()
        .find(|t| t.id == id && t.light == light_mode)
        .unwrap_or(fallback)
}

// ---- a theme's glass colours (`kit::glass`) ----

/// The contrast of the text on a glass theme's chosen fill: deep enough to stand out from the brightest glass, too.
const CHOSEN_READS: f32 = 5.6;
/// The brightest a group on dark glass gets.
pub(super) const BRIGHTEST: Color = Color::from_rgb(0.47, 0.47, 0.47);

/// The tint of `theme`'s glass: its own surface tone turned up until it shows (a dark theme's
/// widget colour brighter, a light one's stronger), with a breath of its accent. Every theme's is
/// told from every other's, also over black and white (a test).
pub(super) fn tint_of(theme: &Theme) -> Color {
    let c = &theme.c;
    let to = |f: &dyn Fn(f32) -> f32, c: Color| {
        let f = |v: f32| f(v).clamp(0.0, 1.0);
        Color::from_rgb(f(c.r), f(c.g), f(c.b))
    };
    match theme.light {
        true => {
            let base = mix(c.track, c.widget, 0.5);
            let grey = grey_of(base);
            mix(to(&|v| grey + (v - grey) * 3.0, base), c.accent, 0.024)
        }
        false => {
            let spread = |c: Color| c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
            let tone = to(&|v| v * 2.8, c.widget);
            // (the greyer the surface, the more of the accent: Titanium's gold, Graphite's slate)
            let grey = (1.0 - spread(tone) / 0.3).max(0.0);
            let tone = mix(tone, c.accent, 0.05 + 0.12 * grey);
            // how colourful it is, evened: a loud tone (Sapphire's) calmer, so charcoal, slate
            // and blue stay three things
            let own = spread(tone).max(0.001);
            let even = (0.39 * (1.0 - (-(own / 0.30).powi(2)).exp())).max(own * 0.75);
            let even = even.min(0.36);
            let grey = grey_of(tone);
            to(&|v| grey + (v - grey) * even / own, tone)
        }
    }
}

pub(super) fn grey_of(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// The tone that makes text read on `theme`'s glass: a dark theme's deepest, a light one's lightest.
pub(super) fn deep(theme: &Theme) -> Color {
    let own = THEMES.into_iter().find(|t| t.id == theme.id);
    own.map_or(
        theme.c.track,
        |t| if t.light { t.c.widget } else { t.c.track },
    )
}

pub(super) fn glass_of(theme: &Theme, pieces: Pieces) -> Theme {
    let c = &theme.c;
    let light = theme.light;
    let well = match light {
        true => Color {
            a: 0.42,
            ..c.widget
        },
        false => Color {
            a: 0.085,
            ..mix(tint_of(theme), Color::WHITE, 0.7)
        },
    };
    let veil = match pieces {
        Pieces::Groups => well,
        Pieces::One => Color::TRANSPARENT,
    };
    let text = match light {
        true => c.text,
        false => mix(c.text, Color::WHITE, 0.6),
    };
    let quiet = match light {
        true => mix(c.text, c.widget, 0.10),
        false => mix(c.text, Color::WHITE, 0.4),
    };
    // the chosen fill: the theme's raised tone turned up, with some of its accent; as deep as the
    // text on it needs
    let chosen = match light {
        true => mix(c.widget, c.accent, 0.27),
        false => {
            let top = c.elevated.r.max(c.elevated.g).max(c.elevated.b);
            let k = (190.0 / 255.0) / top.max(0.01);
            let up = |v: f32| (v * k).min(1.0);
            let raised = Color::from_rgb(up(c.elevated.r), up(c.elevated.g), up(c.elevated.b));
            // (a grey theme's raised tone says nothing: there the accent does)
            let low = raised.r.min(raised.g).min(raised.b) / (190.0 / 255.0);
            let chosen = mix(raised, mix(c.accent, c.elevated, 0.5), low);
            // (slate on slate would not say "chosen": at least this colourful)
            let top = chosen.r.max(chosen.g).max(chosen.b);
            let spread = (top - chosen.r.min(chosen.g).min(chosen.b)).max(0.001);
            let (grey, k) = (grey_of(chosen), (0.27 / spread).max(1.0));
            let vivid = |v: f32| (grey + (v - grey) * k).clamp(0.0, 1.0);
            let chosen = Color::from_rgb(vivid(chosen.r), vivid(chosen.g), vivid(chosen.b));
            // (over the brightest glass there is, a little of it showing through)
            let dark = |a: f32| Color {
                a: 0.90,
                ..mix(chosen, Color::BLACK, a)
            };
            let a = least(|a| contrast(text, over(dark(a), BRIGHTEST)) >= CHOSEN_READS);
            dark(a)
        }
    };
    let chosen = Color {
        a: if light { 0.95 } else { 0.90 },
        ..chosen
    };
    let accent = match light {
        true => mix(c.accent, c.text, 0.10),
        false => c.accent,
    };
    let ink = |a: f32| Color { a, ..text };
    Theme {
        id: theme.id,
        name: theme.name,
        desc: theme.desc,
        // (see `light_mode`)
        light: false,
        swatch: theme.swatch,
        c: Colours {
            widget: veil,
            dropdown: Color::TRANSPARENT,
            // rails and wells on glass
            track: ink(0.14),
            // (a field's well: there in one piece, too)
            track_glass: well,
            elevated: chosen,
            elevated_hover: Color { a: 1.0, ..chosen },
            elevated_hi: Color::TRANSPARENT,
            elevated_border: Color::TRANSPARENT,
            card_ring: None,
            rim: Color::TRANSPARENT,
            divider: ink(0.14),
            // (the kit doubles it under the pointer; as bright as the glass it lies on)
            hover: Color {
                a: if light { 0.30 } else { 0.22 },
                ..chosen
            },
            keycap: ink(0.12),
            keycap_border: Color::TRANSPARENT,
            text,
            text_sub: quiet,
            text_muted: quiet,
            accent,
            // "on" lies in a well, so its accent ink reads
            accent_soft: match light {
                true => Color {
                    a: 0.60,
                    ..c.widget
                },
                false => Color { a: 0.45, ..c.track },
            },
            ..*c
        },
    }
}

pub const OBSIDIAN: Theme = Theme {
    id: "obsidian",
    name: "Obsidian",
    desc: "Smoked dark charcoal",
    light: false,
    swatch: [
        Color::from_rgb8(0x0f, 0x12, 0x1a),
        Color::from_rgb8(0x23, 0x2b, 0x3e),
        Color::from_rgb8(0x38, 0xbd, 0xf8),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x10, 0x13, 0x1b),
        sidebar: Color::from_rgb8(0x0c, 0x0e, 0x15),
        widget: Color::from_rgb8(0x14, 0x17, 0x21),
        dropdown: Color::from_rgb8(0x14, 0x18, 0x24),
        track: Color::from_rgb8(0x0a, 0x0c, 0x12),
        track_glass: Color::from_rgba8(6, 8, 14, 0.44),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x23, 0x2b, 0x3e),
        elevated_hover: Color::from_rgb8(0x2a, 0x34, 0x4b),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.09),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(8, 11, 18, 0.36),
        card_selected: Color::from_rgb8(0x23, 0x2b, 0x3e),
        rim: Color::from_rgba8(255, 255, 255, 0.13),
        divider: Color::from_rgba8(255, 255, 255, 0.075),
        hover: Color::from_rgba8(255, 255, 255, 0.055),
        keycap: Color::from_rgb8(0x1c, 0x23, 0x33),
        keycap_border: Color::from_rgba8(255, 255, 255, 0.14),
        text: Color::from_rgb8(0xf4, 0xf6, 0xfb),
        text_sub: Color::from_rgba8(226, 232, 245, 0.64),
        text_muted: Color::from_rgba8(226, 232, 245, 0.42),
        accent: Color::from_rgb8(0x38, 0xbd, 0xf8),
        accent_soft: Color::from_rgba8(56, 189, 248, 0.16),
        card_ring: None,
    },
};

pub const MICA: Theme = Theme {
    id: "mica",
    name: "Mica Slate",
    desc: "Cool slate grey",
    light: false,
    swatch: [
        Color::from_rgb8(0x16, 0x1b, 0x28),
        Color::from_rgb8(0x27, 0x33, 0x4d),
        Color::from_rgb8(0x60, 0xa5, 0xfa),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x16, 0x1b, 0x28),
        sidebar: Color::from_rgb8(0x11, 0x15, 0x20),
        widget: Color::from_rgb8(0x1a, 0x20, 0x30),
        dropdown: Color::from_rgb8(0x1a, 0x21, 0x32),
        track: Color::from_rgb8(0x0e, 0x12, 0x1b),
        track_glass: Color::from_rgba8(9, 12, 20, 0.44),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x27, 0x33, 0x4d),
        elevated_hover: Color::from_rgb8(0x2f, 0x3d, 0x5c),
        elevated_hi: Color::from_rgba8(190, 220, 255, 0.11),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(10, 14, 24, 0.36),
        card_selected: Color::from_rgb8(0x27, 0x33, 0x4d),
        rim: Color::from_rgba8(190, 220, 255, 0.15),
        divider: Color::from_rgba8(190, 220, 255, 0.08),
        hover: Color::from_rgba8(190, 220, 255, 0.06),
        keycap: Color::from_rgb8(0x20, 0x2a, 0x40),
        keycap_border: Color::from_rgba8(190, 220, 255, 0.16),
        text: Color::from_rgb8(0xf3, 0xf7, 0xff),
        text_sub: Color::from_rgba8(214, 226, 248, 0.66),
        text_muted: Color::from_rgba8(214, 226, 248, 0.42),
        accent: Color::from_rgb8(0x60, 0xa5, 0xfa),
        accent_soft: Color::from_rgba8(96, 165, 250, 0.16),
        card_ring: None,
    },
};

pub const TITANIUM: Theme = Theme {
    id: "titanium",
    name: "Titanium",
    desc: "Warm brushed gunmetal",
    light: false,
    swatch: [
        Color::from_rgb8(0x18, 0x18, 0x1b),
        Color::from_rgb8(0x32, 0x31, 0x38),
        Color::from_rgb8(0xf5, 0xd0, 0x8a),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x18, 0x18, 0x1b),
        sidebar: Color::from_rgb8(0x13, 0x13, 0x16),
        widget: Color::from_rgb8(0x1d, 0x1d, 0x21),
        dropdown: Color::from_rgb8(0x22, 0x22, 0x27),
        track: Color::from_rgb8(0x10, 0x10, 0x13),
        track_glass: Color::from_rgba8(11, 11, 14, 0.45),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x32, 0x31, 0x38),
        elevated_hover: Color::from_rgb8(0x3b, 0x3a, 0x42),
        elevated_hi: Color::from_rgba8(255, 248, 235, 0.10),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(12, 12, 15, 0.36),
        card_selected: Color::from_rgb8(0x32, 0x31, 0x38),
        rim: Color::from_rgba8(255, 248, 235, 0.14),
        divider: Color::from_rgba8(255, 248, 235, 0.075),
        hover: Color::from_rgba8(255, 248, 235, 0.055),
        keycap: Color::from_rgb8(0x27, 0x27, 0x2c),
        keycap_border: Color::from_rgba8(255, 248, 235, 0.15),
        text: Color::from_rgb8(0xfa, 0xf8, 0xf5),
        text_sub: Color::from_rgba8(235, 230, 220, 0.64),
        text_muted: Color::from_rgba8(235, 230, 220, 0.42),
        accent: Color::from_rgb8(0xf5, 0xd0, 0x8a),
        accent_soft: Color::from_rgba8(245, 208, 138, 0.16),
        card_ring: None,
    },
};

pub const SAPPHIRE: Theme = Theme {
    id: "sapphire",
    name: "Sapphire",
    desc: "Deep cobalt blue",
    light: false,
    swatch: [
        Color::from_rgb8(0x0c, 0x17, 0x2e),
        Color::from_rgb8(0x1c, 0x36, 0x64),
        Color::from_rgb8(0x38, 0xbd, 0xf8),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x0c, 0x17, 0x2e),
        sidebar: Color::from_rgb8(0x09, 0x12, 0x24),
        widget: Color::from_rgb8(0x10, 0x1f, 0x3d),
        dropdown: Color::from_rgb8(0x10, 0x20, 0x40),
        track: Color::from_rgb8(0x07, 0x10, 0x21),
        track_glass: Color::from_rgba8(4, 10, 24, 0.46),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x1c, 0x36, 0x64),
        elevated_hover: Color::from_rgb8(0x23, 0x42, 0x7a),
        elevated_hi: Color::from_rgba8(155, 205, 255, 0.13),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(5, 12, 28, 0.40),
        card_selected: Color::from_rgb8(0x1c, 0x36, 0x64),
        rim: Color::from_rgba8(155, 205, 255, 0.17),
        divider: Color::from_rgba8(155, 205, 255, 0.085),
        hover: Color::from_rgba8(155, 205, 255, 0.065),
        keycap: Color::from_rgb8(0x15, 0x29, 0x4d),
        keycap_border: Color::from_rgba8(155, 205, 255, 0.18),
        text: Color::from_rgb8(0xf0, 0xf7, 0xff),
        text_sub: Color::from_rgba8(198, 222, 255, 0.66),
        text_muted: Color::from_rgba8(198, 222, 255, 0.42),
        accent: Color::from_rgb8(0x38, 0xbd, 0xf8),
        accent_soft: Color::from_rgba8(56, 189, 248, 0.18),
        card_ring: None,
    },
};

pub const AMETHYST: Theme = Theme {
    id: "amethyst",
    name: "Amethyst",
    desc: "Velvet iris & violet",
    light: false,
    swatch: [
        Color::from_rgb8(0x17, 0x10, 0x29),
        Color::from_rgb8(0x32, 0x21, 0x56),
        Color::from_rgb8(0xc0, 0x84, 0xfc),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x17, 0x10, 0x29),
        sidebar: Color::from_rgb8(0x12, 0x0c, 0x20),
        widget: Color::from_rgb8(0x1d, 0x14, 0x33),
        dropdown: Color::from_rgb8(0x22, 0x16, 0x3a),
        track: Color::from_rgb8(0x0d, 0x08, 0x18),
        track_glass: Color::from_rgba8(10, 5, 20, 0.46),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x32, 0x21, 0x56),
        elevated_hover: Color::from_rgb8(0x3d, 0x29, 0x68),
        elevated_hi: Color::from_rgba8(216, 190, 255, 0.12),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(11, 6, 22, 0.40),
        card_selected: Color::from_rgb8(0x32, 0x21, 0x56),
        rim: Color::from_rgba8(205, 175, 255, 0.16),
        divider: Color::from_rgba8(205, 175, 255, 0.085),
        hover: Color::from_rgba8(205, 175, 255, 0.065),
        keycap: Color::from_rgb8(0x26, 0x18, 0x42),
        keycap_border: Color::from_rgba8(205, 175, 255, 0.18),
        text: Color::from_rgb8(0xf7, 0xf3, 0xff),
        text_sub: Color::from_rgba8(224, 208, 255, 0.65),
        text_muted: Color::from_rgba8(224, 208, 255, 0.42),
        accent: Color::from_rgb8(0xc0, 0x84, 0xfc),
        accent_soft: Color::from_rgba8(192, 132, 252, 0.18),
        card_ring: None,
    },
};

pub const EMERALD: Theme = Theme {
    id: "emerald",
    name: "Emerald",
    desc: "Deep forest jade",
    light: false,
    swatch: [
        Color::from_rgb8(0x0b, 0x1f, 0x1c),
        Color::from_rgb8(0x17, 0x40, 0x38),
        Color::from_rgb8(0x34, 0xd3, 0x99),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x0b, 0x1f, 0x1c),
        sidebar: Color::from_rgb8(0x08, 0x17, 0x15),
        widget: Color::from_rgb8(0x0f, 0x29, 0x25),
        dropdown: Color::from_rgb8(0x10, 0x2d, 0x28),
        track: Color::from_rgb8(0x06, 0x12, 0x10),
        track_glass: Color::from_rgba8(4, 15, 13, 0.46),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x17, 0x40, 0x38),
        elevated_hover: Color::from_rgb8(0x1d, 0x4f, 0x45),
        elevated_hi: Color::from_rgba8(150, 242, 208, 0.12),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(4, 15, 13, 0.40),
        card_selected: Color::from_rgb8(0x17, 0x40, 0x38),
        rim: Color::from_rgba8(140, 235, 200, 0.16),
        divider: Color::from_rgba8(140, 235, 200, 0.08),
        hover: Color::from_rgba8(140, 235, 200, 0.06),
        keycap: Color::from_rgb8(0x12, 0x31, 0x2b),
        keycap_border: Color::from_rgba8(140, 235, 200, 0.18),
        text: Color::from_rgb8(0xef, 0xfd, 0xf9),
        text_sub: Color::from_rgba8(196, 240, 226, 0.64),
        text_muted: Color::from_rgba8(196, 240, 226, 0.42),
        accent: Color::from_rgb8(0x34, 0xd3, 0x99),
        accent_soft: Color::from_rgba8(52, 211, 153, 0.18),
        card_ring: None,
    },
};

pub const ROSE: Theme = Theme {
    id: "rose",
    name: "Rose Quartz",
    desc: "Warm dusk crimson",
    light: false,
    swatch: [
        Color::from_rgb8(0x23, 0x12, 0x1b),
        Color::from_rgb8(0x48, 0x21, 0x33),
        Color::from_rgb8(0xfb, 0x71, 0x85),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x23, 0x12, 0x1b),
        sidebar: Color::from_rgb8(0x1a, 0x0d, 0x14),
        widget: Color::from_rgb8(0x2c, 0x16, 0x22),
        dropdown: Color::from_rgb8(0x30, 0x17, 0x24),
        track: Color::from_rgb8(0x13, 0x09, 0x0e),
        track_glass: Color::from_rgba8(16, 7, 12, 0.46),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x48, 0x21, 0x33),
        elevated_hover: Color::from_rgb8(0x57, 0x28, 0x3e),
        elevated_hi: Color::from_rgba8(254, 205, 211, 0.12),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(16, 7, 12, 0.40),
        card_selected: Color::from_rgb8(0x48, 0x21, 0x33),
        rim: Color::from_rgba8(254, 205, 211, 0.16),
        divider: Color::from_rgba8(254, 205, 211, 0.08),
        hover: Color::from_rgba8(254, 205, 211, 0.06),
        keycap: Color::from_rgb8(0x36, 0x19, 0x27),
        keycap_border: Color::from_rgba8(254, 205, 211, 0.18),
        text: Color::from_rgb8(0xff, 0xf2, 0xf5),
        text_sub: Color::from_rgba8(248, 210, 220, 0.65),
        text_muted: Color::from_rgba8(248, 210, 220, 0.42),
        accent: Color::from_rgb8(0xfb, 0x71, 0x85),
        accent_soft: Color::from_rgba8(251, 113, 133, 0.18),
        card_ring: None,
    },
};

pub const GRAPHITE: Theme = Theme {
    id: "graphite",
    name: "Graphite",
    desc: "Calm neutral carbon",
    light: false,
    swatch: [
        Color::from_rgb8(0x1f, 0x22, 0x28),
        Color::from_rgb8(0x34, 0x39, 0x44),
        Color::from_rgb8(0x94, 0xa3, 0xb8),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x1f, 0x22, 0x28),
        sidebar: Color::from_rgb8(0x18, 0x1a, 0x1f),
        widget: Color::from_rgb8(0x26, 0x29, 0x30),
        dropdown: Color::from_rgb8(0x2a, 0x2e, 0x36),
        track: Color::from_rgb8(0x13, 0x15, 0x19),
        track_glass: Color::from_rgba8(14, 15, 18, 0.44),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x34, 0x39, 0x44),
        elevated_hover: Color::from_rgb8(0x3e, 0x44, 0x51),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.09),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(15, 17, 21, 0.36),
        card_selected: Color::from_rgb8(0x34, 0x39, 0x44),
        rim: Color::from_rgba8(255, 255, 255, 0.13),
        divider: Color::from_rgba8(255, 255, 255, 0.07),
        hover: Color::from_rgba8(255, 255, 255, 0.055),
        keycap: Color::from_rgb8(0x2b, 0x2f, 0x38),
        keycap_border: Color::from_rgba8(255, 255, 255, 0.15),
        text: Color::from_rgb8(0xe6, 0xe8, 0xec),
        text_sub: Color::from_rgba8(200, 205, 215, 0.64),
        text_muted: Color::from_rgba8(200, 205, 215, 0.42),
        accent: Color::from_rgb8(0x94, 0xa3, 0xb8),
        accent_soft: Color::from_rgba8(148, 163, 184, 0.18),
        card_ring: None,
    },
};

pub const MIDNIGHT: Theme = Theme {
    id: "midnight",
    name: "Midnight OLED",
    desc: "Pitch-black high contrast",
    light: false,
    swatch: [
        Color::from_rgb8(0x05, 0x06, 0x0a),
        Color::from_rgb8(0x17, 0x20, 0x33),
        Color::from_rgb8(0x38, 0xbd, 0xf8),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x05, 0x06, 0x0a),
        sidebar: Color::from_rgb8(0x03, 0x04, 0x07),
        widget: Color::from_rgb8(0x09, 0x0b, 0x12),
        dropdown: Color::from_rgb8(0x0a, 0x0d, 0x14),
        track: Color::from_rgb8(0x02, 0x03, 0x05),
        track_glass: Color::from_rgba8(0, 0, 0, 0.58),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x17, 0x20, 0x33),
        elevated_hover: Color::from_rgb8(0x1e, 0x2a, 0x42),
        elevated_hi: Color::from_rgba8(125, 211, 252, 0.12),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(2, 4, 9, 0.55),
        card_selected: Color::from_rgb8(0x17, 0x20, 0x33),
        rim: Color::from_rgba8(255, 255, 255, 0.13),
        divider: Color::from_rgba8(255, 255, 255, 0.07),
        hover: Color::from_rgba8(255, 255, 255, 0.05),
        keycap: Color::from_rgb8(0x11, 0x17, 0x26),
        keycap_border: Color::from_rgba8(255, 255, 255, 0.15),
        text: Color::from_rgb8(0xf8, 0xfa, 0xfc),
        text_sub: Color::from_rgba8(203, 213, 225, 0.64),
        text_muted: Color::from_rgba8(203, 213, 225, 0.40),
        accent: Color::from_rgb8(0x38, 0xbd, 0xf8),
        accent_soft: Color::from_rgba8(56, 189, 248, 0.18),
        card_ring: None,
    },
};

pub const FROST: Theme = Theme {
    id: "frost",
    name: "Arctic Frost",
    desc: "Pale icy blue",
    light: true,
    swatch: [
        Color::from_rgb8(0xe4, 0xea, 0xf4),
        Color::from_rgb8(0xff, 0xff, 0xff),
        Color::from_rgb8(0x25, 0x63, 0xeb),
    ],
    c: Colours {
        bg: Color::from_rgb8(0xe4, 0xea, 0xf4),
        sidebar: Color::from_rgb8(0xd9, 0xe1, 0xee),
        widget: Color::from_rgb8(0xee, 0xf3, 0xfb),
        dropdown: Color::from_rgb8(0xf2, 0xf6, 0xfc),
        track: Color::from_rgb8(0xd2, 0xdc, 0xeb),
        track_glass: Color::from_rgba8(16, 24, 48, 0.075),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0xff, 0xff, 0xff),
        elevated_hover: Color::from_rgb8(0xf8, 0xfb, 0xff),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.95),
        elevated_border: Color::from_rgba8(16, 24, 48, 0.08),
        card_idle: Color::from_rgba8(255, 255, 255, 0.42),
        card_selected: Color::from_rgb8(0xff, 0xff, 0xff),
        rim: Color::from_rgba8(16, 24, 48, 0.12),
        divider: Color::from_rgba8(16, 24, 48, 0.08),
        hover: Color::from_rgba8(16, 24, 48, 0.05),
        keycap: Color::from_rgb8(0xff, 0xff, 0xff),
        keycap_border: Color::from_rgba8(16, 24, 48, 0.14),
        text: Color::from_rgb8(0x14, 0x18, 0x26),
        text_sub: Color::from_rgba8(20, 24, 38, 0.65),
        text_muted: Color::from_rgba8(20, 24, 38, 0.44),
        accent: Color::from_rgb8(0x25, 0x63, 0xeb),
        accent_soft: Color::from_rgba8(37, 99, 235, 0.12),
        card_ring: Some(Color::from_rgba8(37, 99, 235, 0.18)),
    },
};

pub const DAYLIGHT: Theme = Theme {
    id: "daylight",
    name: "Daylight",
    desc: "Crisp alabaster light",
    light: true,
    swatch: [
        Color::from_rgb8(0xf5, 0xf7, 0xfa),
        Color::from_rgb8(0xff, 0xff, 0xff),
        Color::from_rgb8(0x25, 0x63, 0xeb),
    ],
    c: Colours {
        bg: Color::from_rgb8(0xf5, 0xf7, 0xfa),
        sidebar: Color::from_rgb8(0xea, 0xee, 0xf4),
        widget: Color::from_rgb8(0xff, 0xff, 0xff),
        dropdown: Color::from_rgb8(0xff, 0xff, 0xff),
        track: Color::from_rgb8(0xe2, 0xe7, 0xf0),
        track_glass: Color::from_rgba8(15, 23, 42, 0.07),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0xff, 0xff, 0xff),
        elevated_hover: Color::from_rgb8(0xf8, 0xfa, 0xfc),
        elevated_hi: Color::from_rgba8(255, 255, 255, 1.0),
        elevated_border: Color::from_rgba8(15, 23, 42, 0.08),
        card_idle: Color::from_rgba8(15, 23, 42, 0.035),
        card_selected: Color::from_rgb8(0xff, 0xff, 0xff),
        rim: Color::from_rgba8(15, 23, 42, 0.11),
        divider: Color::from_rgba8(15, 23, 42, 0.075),
        hover: Color::from_rgba8(15, 23, 42, 0.045),
        keycap: Color::from_rgb8(0xff, 0xff, 0xff),
        keycap_border: Color::from_rgba8(15, 23, 42, 0.14),
        text: Color::from_rgb8(0x0f, 0x14, 0x1e),
        text_sub: Color::from_rgba8(15, 20, 30, 0.62),
        text_muted: Color::from_rgba8(15, 20, 30, 0.42),
        accent: Color::from_rgb8(0x25, 0x63, 0xeb),
        accent_soft: Color::from_rgba8(37, 99, 235, 0.12),
        card_ring: Some(Color::from_rgba8(37, 99, 235, 0.18)),
    },
};

pub const SANDSTONE: Theme = Theme {
    id: "sandstone",
    name: "Sandstone",
    desc: "Warm paper & dune ivory",
    light: true,
    swatch: [
        Color::from_rgb8(0xf3, 0xed, 0xe2),
        Color::from_rgb8(0xff, 0xfd, 0xf9),
        Color::from_rgb8(0xd9, 0x77, 0x06),
    ],
    c: Colours {
        bg: Color::from_rgb8(0xf3, 0xed, 0xe2),
        sidebar: Color::from_rgb8(0xe7, 0xdf, 0xd1),
        widget: Color::from_rgb8(0xfa, 0xf6, 0xf0),
        dropdown: Color::from_rgb8(0xfa, 0xf5, 0xed),
        track: Color::from_rgb8(0xdf, 0xd6, 0xc7),
        track_glass: Color::from_rgba8(40, 30, 20, 0.075),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0xff, 0xfd, 0xf9),
        elevated_hover: Color::from_rgb8(0xfa, 0xf5, 0xec),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.95),
        elevated_border: Color::from_rgba8(40, 30, 20, 0.09),
        card_idle: Color::from_rgba8(40, 30, 20, 0.04),
        card_selected: Color::from_rgb8(0xff, 0xfd, 0xf9),
        rim: Color::from_rgba8(40, 30, 20, 0.12),
        divider: Color::from_rgba8(40, 30, 20, 0.08),
        hover: Color::from_rgba8(40, 30, 20, 0.045),
        keycap: Color::from_rgb8(0xff, 0xfd, 0xf9),
        keycap_border: Color::from_rgba8(40, 30, 20, 0.15),
        text: Color::from_rgb8(0x1c, 0x18, 0x13),
        text_sub: Color::from_rgba8(28, 24, 19, 0.64),
        text_muted: Color::from_rgba8(28, 24, 19, 0.44),
        accent: Color::from_rgb8(0xd9, 0x77, 0x06),
        accent_soft: Color::from_rgba8(217, 119, 6, 0.14),
        card_ring: Some(Color::from_rgba8(217, 119, 6, 0.22)),
    },
};

pub const LAVENDER: Theme = Theme {
    id: "lavender",
    name: "Lavender",
    desc: "Soft lilac & violet",
    light: true,
    swatch: [
        Color::from_rgb8(0xee, 0xea, 0xf8),
        Color::from_rgb8(0xff, 0xff, 0xff),
        Color::from_rgb8(0x7c, 0x3a, 0xed),
    ],
    c: Colours {
        bg: Color::from_rgb8(0xee, 0xea, 0xf8),
        sidebar: Color::from_rgb8(0xe3, 0xdd, 0xf2),
        widget: Color::from_rgb8(0xf8, 0xf6, 0xfd),
        dropdown: Color::from_rgb8(0xf7, 0xf4, 0xfd),
        track: Color::from_rgb8(0xdb, 0xd4, 0xec),
        track_glass: Color::from_rgba8(36, 24, 64, 0.075),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0xff, 0xff, 0xff),
        elevated_hover: Color::from_rgb8(0xfa, 0xf8, 0xff),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.95),
        elevated_border: Color::from_rgba8(36, 24, 64, 0.08),
        card_idle: Color::from_rgba8(36, 24, 64, 0.035),
        card_selected: Color::from_rgb8(0xff, 0xff, 0xff),
        rim: Color::from_rgba8(36, 24, 64, 0.12),
        divider: Color::from_rgba8(36, 24, 64, 0.08),
        hover: Color::from_rgba8(36, 24, 64, 0.045),
        keycap: Color::from_rgb8(0xff, 0xff, 0xff),
        keycap_border: Color::from_rgba8(36, 24, 64, 0.14),
        text: Color::from_rgb8(0x1a, 0x15, 0x28),
        text_sub: Color::from_rgba8(26, 21, 40, 0.65),
        text_muted: Color::from_rgba8(26, 21, 40, 0.44),
        accent: Color::from_rgb8(0x7c, 0x3a, 0xed),
        accent_soft: Color::from_rgba8(124, 58, 237, 0.12),
        card_ring: Some(Color::from_rgba8(124, 58, 237, 0.18)),
    },
};

pub const SAGE: Theme = Theme {
    id: "sage",
    name: "Sage",
    desc: "Quiet garden green",
    light: true,
    swatch: [
        Color::from_rgb8(0xe8, 0xef, 0xe7),
        Color::from_rgb8(0xff, 0xff, 0xff),
        Color::from_rgb8(0x04, 0x78, 0x57),
    ],
    c: Colours {
        bg: Color::from_rgb8(0xe8, 0xef, 0xe7),
        sidebar: Color::from_rgb8(0xdb, 0xe5, 0xda),
        widget: Color::from_rgb8(0xf5, 0xf9, 0xf4),
        dropdown: Color::from_rgb8(0xf3, 0xf8, 0xf2),
        track: Color::from_rgb8(0xd1, 0xdd, 0xd0),
        track_glass: Color::from_rgba8(18, 40, 26, 0.075),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0xff, 0xff, 0xff),
        elevated_hover: Color::from_rgb8(0xf8, 0xfb, 0xf7),
        elevated_hi: Color::from_rgba8(255, 255, 255, 0.95),
        elevated_border: Color::from_rgba8(18, 40, 26, 0.08),
        card_idle: Color::from_rgba8(18, 40, 26, 0.035),
        card_selected: Color::from_rgb8(0xff, 0xff, 0xff),
        rim: Color::from_rgba8(18, 40, 26, 0.12),
        divider: Color::from_rgba8(18, 40, 26, 0.08),
        hover: Color::from_rgba8(18, 40, 26, 0.045),
        keycap: Color::from_rgb8(0xff, 0xff, 0xff),
        keycap_border: Color::from_rgba8(18, 40, 26, 0.14),
        text: Color::from_rgb8(0x13, 0x1c, 0x16),
        text_sub: Color::from_rgba8(19, 28, 22, 0.65),
        text_muted: Color::from_rgba8(19, 28, 22, 0.44),
        accent: Color::from_rgb8(0x04, 0x78, 0x57),
        accent_soft: Color::from_rgba8(4, 120, 87, 0.12),
        card_ring: Some(Color::from_rgba8(4, 120, 87, 0.18)),
    },
};

pub const MOCHA: Theme = Theme {
    id: "mocha",
    name: "Mocha",
    desc: "Dark roast & apricot",
    light: false,
    swatch: [
        Color::from_rgb8(0x1f, 0x16, 0x13),
        Color::from_rgb8(0x46, 0x30, 0x2a),
        Color::from_rgb8(0xfb, 0x9a, 0x5b),
    ],
    c: Colours {
        bg: Color::from_rgb8(0x1f, 0x16, 0x13),
        sidebar: Color::from_rgb8(0x17, 0x10, 0x0e),
        widget: Color::from_rgb8(0x28, 0x1c, 0x18),
        dropdown: Color::from_rgb8(0x2b, 0x1e, 0x1a),
        track: Color::from_rgb8(0x11, 0x0b, 0x09),
        track_glass: Color::from_rgba8(14, 8, 6, 0.46),
        canvas_dark: Color::from_rgb8(22, 24, 30),
        elevated: Color::from_rgb8(0x46, 0x30, 0x2a),
        elevated_hover: Color::from_rgb8(0x54, 0x3a, 0x32),
        elevated_hi: Color::from_rgba8(255, 226, 204, 0.12),
        elevated_border: Color::TRANSPARENT,
        card_idle: Color::from_rgba8(14, 8, 6, 0.40),
        card_selected: Color::from_rgb8(0x46, 0x30, 0x2a),
        rim: Color::from_rgba8(255, 226, 204, 0.16),
        divider: Color::from_rgba8(255, 226, 204, 0.08),
        hover: Color::from_rgba8(255, 226, 204, 0.06),
        keycap: Color::from_rgb8(0x33, 0x24, 0x1f),
        keycap_border: Color::from_rgba8(255, 226, 204, 0.18),
        text: Color::from_rgb8(0xfd, 0xf5, 0xf0),
        text_sub: Color::from_rgba8(244, 222, 208, 0.65),
        text_muted: Color::from_rgba8(244, 222, 208, 0.42),
        accent: Color::from_rgb8(0xfb, 0x9a, 0x5b),
        accent_soft: Color::from_rgba8(251, 154, 91, 0.18),
        card_ring: None,
    },
};

/// Ten dark, then five light, a row of five each: the dark colours round the wheel, then the dark
/// neutrals; Sapphire, the default, leads (owner, 2026-10-28 and 2026-12-30).
pub const THEMES: [&Theme; 15] = [
    &SAPPHIRE, &AMETHYST, &ROSE, &MOCHA, &EMERALD, &MICA, &OBSIDIAN, &MIDNIGHT, &GRAPHITE,
    &TITANIUM, &DAYLIGHT, &FROST, &LAVENDER, &SAGE, &SANDSTONE,
];

#[cfg(test)]
mod tests {
    use iced::Color;

    /// F-04: every theme has a Studio canvas; Daylight and Sapphire carry the design's `--cvbg`, the
    /// rest take their own `track`.
    #[test]
    fn f04_every_theme_has_a_studio_canvas() {
        assert_eq!(super::THEMES.len(), 15);
        for t in super::THEMES {
            super::set(t);
            let want = match t.id {
                "daylight" => Color::from_rgb8(0xec, 0xef, 0xf5),
                "sapphire" => Color::from_rgb8(0x08, 0x10, 0x1f),
                _ => t.c.track,
            };
            assert_eq!(super::canvas(), want, "{}", t.id);
            assert_eq!(super::canvas().a, 1.0, "{}: opaque", t.id);
        }
        super::set(&super::SAPPHIRE);
    }

    /// A solid release (glass returns with the GPU renderer): no card
    /// promises glass.
    #[test]
    fn no_theme_promises_glass() {
        for t in super::THEMES {
            let d = t.desc.to_lowercase();
            for word in [
                "glass",
                "translucent",
                "refraction",
                "mica",
                "frost",
                "blur",
            ] {
                assert!(!d.contains(word), "{}: {}", t.name, t.desc);
            }
        }
    }
}
