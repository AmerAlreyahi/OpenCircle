//! A feature's preview at the top of its Settings page (Settings round 2 `.r2 .sec.exp`,
//! `r2.py` `drawer` / `sticky`) and its Variant A maximised panel (`design-v060-preview-max`).
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use iced::advanced::image::{FilterMethod, Image, Renderer as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::canvas::{self, Frame, Geometry, Path};
use iced::widget::image::Handle;
use iced::widget::tooltip::Position;
use iced::widget::{Id, Space, column, container, mouse_area, row, stack};
use iced::{Border, Center, Color, Element, Event, Fill, Length, Point, Rectangle, Size, Vector};

use super::button::{Kind, button, label};
use super::icon::{Icon, glyph};
use super::icon_button::{self, icon_button};
use super::keycap::keycap;
use super::progress;
use super::text::{accent, muted, paragraph, sub, text};
use super::themes::{c, current};
use super::tokens::{Role, fixed, radius, settings, size, space};
use super::tooltip::{Why, hint};

/// Container id for the maximised preview panel (layout tests check its 14 px margin).
pub const MAX_PANEL_ID: &str = "preview-max-panel";
/// The box the maximised video is fitted in (tests check the heading never overlaps it).
pub const MAX_VIDEO_ID: &str = "preview-max-video";

/// A keycap's sides round its label.
const CAP_PAD: f32 = 16.0;
/// The clips' shape (1920x1080).
const ASPECT: f32 = 16.0 / 9.0;

/// What a preview shows.
pub struct Hero<'a, Message> {
    pub title: &'a str,
    pub desc: &'a str,
    /// A Labs feature: "Labs" after the name.
    pub lab: bool,
    /// The feature's shortcut, one label per key (empty = not set).
    pub keys: Vec<String>,
    /// The stage is shown.
    pub shown: bool,
    /// Hide / Show preview; `None` = no clip yet.
    pub toggle: Option<Message>,
    /// Play / Replay / Downloading button: `(label, on_press)`.
    pub play: Option<(&'a str, Option<Message>)>,
    /// Optional "Bigger" maximise button on the clip's top-end corner (no shortcut).
    pub bigger: Option<Message>,
    /// Whether the preview sits in the narrow sticky side column (`beside`).
    pub beside: bool,
    /// One calm line under the controls (a download that failed, or the default resting note).
    pub note: Option<&'a str>,
    /// The frame now (`None`: not decoded yet, the stage stays dark).
    pub frame: Option<Handle>,
    /// Where the stage tells its width in px (the frames are made that size),
    /// the window's scale factor and its height (logical px).
    pub width: (Arc<AtomicU32>, f32, f32),
    /// Several clips: `(the one showing, how many, previous, next, "1 of N" text)`.
    pub pager: Option<(usize, usize, Message, Message, String)>,
    /// The hero's own words, in the app's language.
    pub words: Words<'a>,
}

/// What the hero writes itself.
#[derive(Debug, Clone, Copy)]
pub struct Words<'a> {
    pub eyebrow: &'a str,
    pub labs: &'a str,
    pub no_shortcut: &'a str,
    pub previous: &'a str,
    pub next: &'a str,
    pub default_note: &'a str,
    pub bigger: &'a str,
}

impl Default for Words<'_> {
    fn default() -> Self {
        Words {
            eyebrow: "How it works",
            labs: "Labs",
            no_shortcut: "Shortcut not set",
            previous: "Previous preview",
            next: "Next preview",
            default_note: "Plays once when opened, then rests on the last frame. A still picture if you reduce motion.",
            bigger: "Bigger",
        }
    }
}

pub fn hero<'a, Message: Clone + 'a>(h: Hero<'a, Message>) -> Element<'a, Message> {
    let w = h.words;
    let has_clip = h.toggle.is_some();

    let mut name_row = vec![text(Role::DEMO_TITLE, h.title).into()];
    if h.lab {
        name_row.push(sub(Role::CARD_DESC, w.labs).into());
    }
    let title_line = super::dir::row(name_row)
        .spacing(space::GAP)
        .align_y(iced::Bottom);

    let keys: Element<'a, Message> = match h.keys.is_empty() {
        true => sub(Role::CARD_DESC, w.no_shortcut).into(),
        false => row(h.keys.into_iter().map(|k| {
            let kw = super::text::width(
                &k,
                super::text::size(Role::KEYCAP),
                super::text::font(Role::KEYCAP),
            );
            container(keycap(k)).width(kw + CAP_PAD).into()
        }))
        .spacing(space::TRACK_PAD)
        .into(),
    };

    let play_btn = h.play.map(|(l, m)| {
        let icon_el = glyph(Icon::Refresh.glyph(), size::ICON_SMALL);
        button(
            super::dir::row([icon_el.into(), label(l).into()])
                .spacing(6)
                .align_y(Center),
            Kind::Elevated,
            m,
        )
    });

    let mut info = column![
        accent(Role::SECTION, w.eyebrow),
        title_line,
        paragraph(sub(Role::ROW_DESC, h.desc)),
        container(keys).padding(iced::Padding::ZERO.top(4).bottom(2)),
    ]
    .spacing(6)
    .width(Fill)
    .align_x(super::dir::start());

    if let Some(btn) = play_btn {
        let bar = container(progress::bar(if h.shown && h.frame.is_some() {
            1.0
        } else {
            0.0
        }))
        .width(Fill);
        info = info.push(
            super::dir::row([btn, bar.into()])
                .spacing(10)
                .align_y(Center),
        );
    }

    if let Some((at, n, prev, next, of_text)) = h.pager {
        info = info.push(pager_row(at, n, prev, next, of_text, w));
    }

    if has_clip {
        let note_text = h.note.unwrap_or(w.default_note);
        info = info.push(paragraph(muted(Role::ROW_DESC, note_text)));
    }

    let body: Element<'a, Message> = if !has_clip {
        info.into()
    } else if h.beside {
        let media = media_box(h.frame, h.width, None, h.bigger, w.bigger);
        column![media, info].spacing(12).width(Fill).into()
    } else {
        let media = media_box(
            h.frame,
            h.width,
            Some((settings::DEMO_W, settings::DEMO_H)),
            h.bigger,
            w.bigger,
        );
        super::dir::row([media, info.into()])
            .spacing(settings::DEMO_GAP)
            .align_y(Center)
            .into()
    };

    container(body)
        .padding(settings::DEMO_PAD)
        .width(Fill)
        .style(|_| {
            let bg = if current().light {
                c().bg
            } else {
                fixed::DEMO_DARK_BG
            };
            container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(settings::SECTION_RADIUS)
                    .width(1)
                    .color(c().divider),
                ..container::Style::default()
            }
        })
        .into()
}

/// A clip alone, as wide as its room: its `frame` (or still) with one control at the lower start
/// corner (Watch, or that it downloads) and a `note` under it (the download failed).
pub fn stage<'a, Message: Clone + 'a>(
    frame: Option<Handle>,
    size: (Arc<AtomicU32>, f32, f32),
    control: Option<(&'a str, Option<Message>)>,
    note: Option<&'a str>,
) -> Element<'a, Message> {
    let base = media_box(frame, size, None, None, "");
    let control = control.map(|(words, on)| {
        container(super::button::labelled(
            Icon::Play.glyph(),
            words,
            super::button::labelled_width(words),
            Kind::Accent,
            false,
            on,
        ))
        .padding(settings::PREVIEW_BIGGER_INSET)
        .width(Fill)
        .height(Fill)
        .align_x(super::dir::start())
        .align_y(iced::alignment::Vertical::Bottom)
    });
    let shown = stack![base].push(control);
    column![shown]
        .push(note.map(|n| paragraph(muted(Role::ROW_DESC, n))))
        .spacing(6)
        .into()
}

fn media_box<'a, Message: Clone + 'a>(
    frame: Option<Handle>,
    (width, scale, win_h): (Arc<AtomicU32>, f32, f32),
    fixed: Option<(f32, f32)>,
    bigger: Option<Message>,
    bigger_tip: &'a str,
) -> Element<'a, Message> {
    let media: Element<'a, Message> = Element::new(Media {
        frame,
        width,
        scale,
        win_h,
        fixed,
        radius: settings::DEMO_MEDIA_RADIUS,
        fill_box: false,
        cover: true,
    });
    let box_ = container(media).style(|_| container::Style {
        background: Some(c().track_glass.into()),
        border: Border::default()
            .rounded(settings::DEMO_MEDIA_RADIUS)
            .width(1)
            .color(c().divider),
        ..container::Style::default()
    });
    let base: Element<'a, Message> = match fixed {
        Some((w, h)) => box_.width(w).height(h).into(),
        None => box_.width(Fill).into(),
    };
    let Some(on_bigger) = bigger else {
        return base;
    };
    // a press anywhere on the clip opens the big one too (the button above takes its own press)
    let base: Element<'a, Message> = mouse_area(base)
        .on_press(on_bigger.clone()) // mouse only: the "Bigger" button over it is the keyboard's way
        .interaction(mouse::Interaction::Pointer)
        .into();
    // Rounded "Bigger" button on the clip's top-end corner (top-start in Arabic RTL), no shortcut
    let btn = super::focus::press(
        super::tile::button(
            container(glyph(Icon::Maximize2.glyph(), size::ICON).color(Color::WHITE)).center(Fill),
        )
        .width(settings::PREVIEW_BIGGER_BTN)
        .height(settings::PREVIEW_BIGGER_BTN)
        .padding(0)
        .style(|_, status| {
            let hot = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: Some(
                    if hot {
                        fixed::PREVIEW_BTN_HOT
                    } else {
                        fixed::PREVIEW_BTN_BG
                    }
                    .into(),
                ),
                border: Border::default()
                    .rounded(radius::TRACK)
                    .width(1)
                    .color(if hot {
                        fixed::PREVIEW_WHITE_38
                    } else {
                        fixed::PREVIEW_WHITE_20
                    }),
                ..iced::widget::button::Style::default()
            }
        }),
        radius::TRACK,
        Some(on_bigger),
    );
    let btn = hint(btn, bigger_tip, Why::Icon, Position::Bottom);
    let overlay = container(super::dir::row([Space::new().width(Fill).into(), btn]))
        .padding(settings::PREVIEW_BIGGER_INSET)
        .width(Fill);
    stack![base, overlay].into()
}

/// Variant A maximised preview panel (over the content card only, 14 px margin, 22 px corners).
pub struct Maximised<'a, Message> {
    pub eyebrow: &'a str,
    pub title: &'a str,
    pub desc: &'a str,
    pub frame: Option<Handle>,
    pub width: (Arc<AtomicU32>, f32, f32),
    pub playing: bool,
    pub elapsed_secs: u32,
    pub total_secs: u32,
    /// How far into the clip, 0..1 (its real length).
    pub share: f32,
    pub reduced_motion: bool,
    pub rm_label: &'a str,
    pub on_play_pause: Option<Message>,
    /// The clip's own width over its height, from its source (`None`: measured from the frame).
    pub aspect: Option<f32>,
    /// A press or drag on the bar: the thousandths of the clip under the pointer (`None`: not seekable).
    pub on_seek: Option<fn(u16, bool) -> Message>,
    pub on_close: Message,
    pub pager: Option<(usize, usize, Message, Message, String)>,
    pub prev_tip: &'a str,
    pub next_tip: &'a str,
}

fn format_mm_ss(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Crisp Play triangle or two-bar Pause mark drawn in `PREVIEW_PANEL_BG` on the white button.
struct PlayPauseMark {
    playing: bool,
}

impl<Message> canvas::Program<Message> for PlayPauseMark {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        if self.playing {
            let bw = 3.2;
            let bh = 13.0;
            let gap = 3.6;
            let y = (h - bh) * 0.5;
            let x0 = (w - (2.0 * bw + gap)) * 0.5;
            for x in [x0, x0 + bw + gap] {
                frame.fill(
                    &Path::rounded_rectangle(Point::new(x, y), Size::new(bw, bh), 1.2.into()),
                    fixed::PREVIEW_PANEL_BG,
                );
            }
        } else {
            let tri = Path::new(|b| {
                let cx = w * 0.5 + 1.0;
                let cy = h * 0.5;
                b.move_to(Point::new(cx - 5.0, cy - 6.5));
                b.line_to(Point::new(cx + 6.5, cy));
                b.line_to(Point::new(cx - 5.0, cy + 6.5));
                b.close();
            });
            frame.fill(&tri, fixed::PREVIEW_PANEL_BG);
        }
        vec![frame.into_geometry()]
    }
}

/// Renders Variant A: soft dim over the full content card + centred rounded panel (`14 px` margin,
/// `22 px` radius) with the 16:9 clip filling the panel (cover, no letterbox bars) and title +
/// controls overlaid.
pub fn maximised<'a, Message: Clone + 'a>(m: Maximised<'a, Message>) -> Element<'a, Message> {
    let dim = mouse_area(
        container(Space::new().width(Fill).height(Fill))
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(
                    if current().light {
                        fixed::PREVIEW_DIM_LIGHT
                    } else {
                        fixed::PREVIEW_DIM_DARK
                    }
                    .into(),
                ),
                border: Border::default().rounded(settings::CARD_RADIUS),
                ..container::Style::default()
            }),
    )
    .on_press(m.on_close.clone()); // mouse only: a press on the dim closes the panel (Esc is the host's)

    let media: Element<'a, Message> = Element::new(Media {
        frame: m.frame.clone(),
        width: m.width.0,
        scale: m.width.1,
        win_h: m.width.2,
        fixed: None,
        radius: settings::DEMO_MEDIA_RADIUS,
        fill_box: true,
        cover: false,
    });

    let top_text = column![
        iced::widget::text(if super::dir::rtl() {
            m.eyebrow.to_string()
        } else {
            m.eyebrow.to_uppercase()
        })
        .size(super::text::size(Role::SECTION))
        .font(super::text::font(Role::SECTION))
        .color(fixed::PREVIEW_EYEBROW),
        iced::widget::text(m.title)
            .size(super::text::size(Role::PREVIEW_MAX_TITLE))
            .font(super::text::font(Role::PREVIEW_MAX_TITLE))
            .color(Color::WHITE),
        iced::widget::text(m.desc)
            .size(super::text::size(Role::ROW_TITLE))
            .font(super::text::font(Role::ROW_DESC))
            .color(fixed::PREVIEW_WHITE_78),
    ]
    .spacing(3)
    .width(Fill)
    .align_x(super::dir::start());

    let esc_chip = container(
        iced::widget::text("Esc")
            .size(10.5)
            .font(super::text::MONO)
            .color(fixed::PREVIEW_WHITE_82),
    )
    .padding([3, 7])
    .style(|_| container::Style {
        background: Some(fixed::PREVIEW_WHITE_12.into()),
        border: Border::default()
            .rounded(radius::KEYCAP)
            .width(1)
            .color(fixed::PREVIEW_WHITE_20),
        ..container::Style::default()
    });
    let close_btn = super::focus::press(
        super::tile::button(
            container(glyph(Icon::Close.glyph(), 16.0).color(Color::WHITE)).center(Fill),
        )
        .width(settings::PREVIEW_MAX_CLOSE)
        .height(settings::PREVIEW_MAX_CLOSE)
        .padding(0)
        .style(|_, status| {
            let hot = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: Some(
                    if hot {
                        fixed::PREVIEW_CLOSE_HOT
                    } else {
                        fixed::PREVIEW_CLOSE_BG
                    }
                    .into(),
                ),
                border: Border::default()
                    .rounded(settings::DEMO_MEDIA_RADIUS)
                    .width(1)
                    .color(if hot {
                        fixed::PREVIEW_WHITE_42
                    } else {
                        fixed::PREVIEW_WHITE_22
                    }),
                ..iced::widget::button::Style::default()
            }
        }),
        settings::DEMO_MEDIA_RADIUS,
        Some(m.on_close),
    );
    let top_bar = container(
        super::dir::row([
            top_text.into(),
            super::dir::row([esc_chip.into(), close_btn.into()])
                .spacing(8)
                .align_y(Center)
                .into(),
        ])
        .spacing(16)
        .align_y(iced::Alignment::Start),
    )
    .width(Fill)
    .padding(iced::Padding::from([20.0, 24.0]).bottom(12.0));

    let pp_btn = super::focus::press(
        super::tile::button(
            iced::widget::canvas(PlayPauseMark { playing: m.playing })
                .width(Fill)
                .height(Fill),
        )
        .width(settings::PREVIEW_MAX_PLAY)
        .height(settings::PREVIEW_MAX_PLAY)
        .padding(0)
        .style(|_, _| iced::widget::button::Style {
            background: Some(Color::WHITE.into()),
            border: Border::default().rounded(radius::FULL),
            ..iced::widget::button::Style::default()
        }),
        radius::FULL,
        m.on_play_pause.clone(),
    );
    let time_label = |secs: u32| {
        iced::widget::text(format_mm_ss(secs))
            .size(12.0)
            .font(super::text::MONO)
            .color(fixed::PREVIEW_WHITE_86)
    };
    let bar = progress::bar_on(m.share, fixed::PREVIEW_WHITE_28);
    let bar: Element<'a, Message> = match m.on_seek {
        Some(to) => Element::new(Seek { track: bar, to }),
        None => bar,
    };
    let track = container(bar).width(Fill);
    let mut ctl_items: Vec<Element<'a, Message>> = vec![
        pp_btn.into(),
        time_label(m.elapsed_secs).into(),
        track.into(),
        time_label(m.total_secs).into(),
    ];
    if let Some((_, _, prev, next, of_text)) = m.pager {
        let nav_btn = |ic: Icon, tip_text: &'a str, msg: Message| {
            let b = super::focus::press(
                super::tile::button(
                    container(glyph(ic.directed().glyph(), 14.0).color(Color::WHITE)).center(Fill),
                )
                .width(30.0)
                .height(30.0)
                .padding(0)
                .style(|_, _| iced::widget::button::Style {
                    background: Some(fixed::PREVIEW_WHITE_14.into()),
                    border: Border::default().rounded(radius::CONTROL),
                    ..iced::widget::button::Style::default()
                }),
                radius::CONTROL,
                Some(msg),
            );
            hint(b, tip_text, Why::Icon, Position::Top)
        };
        ctl_items.push(
            super::dir::row([
                nav_btn(Icon::Back, m.prev_tip, prev),
                iced::widget::text(of_text)
                    .size(12.0)
                    .font(super::text::MONO)
                    .color(fixed::PREVIEW_WHITE_86)
                    .into(),
                nav_btn(Icon::Forward, m.next_tip, next),
            ])
            .spacing(8)
            .align_y(Center)
            .into(),
        );
    }
    let bottom_bar = container(super::dir::row(ctl_items).spacing(14).align_y(Center))
        .width(Fill)
        .padding(iced::Padding::from([14.0, 26.0]));

    // The heading sits above the video and the controls under it, never on it: the video is the
    // largest 16:9 box in what is left of the panel (the still-frame note rests on it).
    let video: Element<'a, Message> = if m.reduced_motion {
        let rm_chip = container(
            iced::widget::text(m.rm_label)
                .size(12.0)
                .font(super::text::font(Role::CONTROL))
                .color(Color::WHITE),
        )
        .padding([6, 14])
        .style(|_| container::Style {
            background: Some(fixed::PREVIEW_RM_BG.into()),
            border: Border::default()
                .rounded(radius::FULL)
                .width(1)
                .color(fixed::PREVIEW_WHITE_22),
            ..container::Style::default()
        });
        stack![media, container(rm_chip).center(Fill)].into()
    } else {
        media
    };
    let video: Element<'a, Message> = container(video).id(Id::new(MAX_VIDEO_ID)).into();
    let player = Element::new(Player {
        parts: [top_bar.into(), video, bottom_bar.into()],
        frame: m.frame,
        aspect: m.aspect.filter(|a| a.is_finite() && *a > 0.0),
    });
    let panel = container(player)
        .id(Id::new(MAX_PANEL_ID))
        .style(|_| container::Style {
            background: Some(fixed::PREVIEW_PANEL_BG.into()),
            border: Border::default()
                .rounded(settings::PREVIEW_MAX_RADIUS)
                .width(1)
                .color(fixed::PREVIEW_WHITE_12),
            ..container::Style::default()
        });

    // the group (heading, video, controls) sits in the middle of the window, as big as it needs
    let framed = container(panel)
        .padding(settings::PREVIEW_MAX_MARGIN)
        .center(Fill);

    stack![dim, framed].width(Fill).height(Fill).into()
}

/// The panel's progress bar: a press or drag on it sends the thousandths of the clip under the
/// pointer (flipped right to left), each value once; `true`: the button is let go (the seek
/// itself; before it the bar only follows the pointer).
struct Seek<'a, Message> {
    track: Element<'a, Message>,
    to: fn(u16, bool) -> Message,
}

#[derive(Default)]
struct Held {
    down: bool,
    last: Option<u16>,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Seek<'_, Message> {
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<Held>()
    }
    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(Held::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.track)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.track));
    }
    fn size(&self) -> Size<Length> {
        self.track.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        (self.track.as_widget_mut()).layout(&mut tree.children[0], renderer, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        (self.track.as_widget()).draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let held = tree.state.downcast_mut::<Held>();
        let bounds = layout.bounds();
        let released = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        );
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                *held = Held {
                    down: true,
                    last: None,
                };
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if held.down => {}
            _ if released && held.down => held.down = false,
            _ => return,
        }
        let here = cursor.position().map(|at| {
            let share = ((at.x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0);
            let share = if super::dir::rtl() {
                1.0 - share
            } else {
                share
            };
            (share * 1000.0).round() as u16
        });
        // (let go with the pointer out of the window: where it was last)
        if let Some(per_mille) = here.or(held.last)
            && (released || held.last != Some(per_mille))
        {
            held.last = Some(per_mille);
            shell.publish((self.to)(per_mille, released));
        }
        shell.capture_event();
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        match cursor.is_over(layout.bounds()) {
            true => mouse::Interaction::Pointer,
            false => mouse::Interaction::None,
        }
    }
}

/// The arrows, dots (active 16 px pill in accent, inactive 6 px in rim) and "1 of N" count.
fn pager_row<'a, Message: Clone + 'a>(
    at: usize,
    n: usize,
    prev: Message,
    next: Message,
    of_text: String,
    w: Words<'a>,
) -> Element<'a, Message> {
    let arrow = |glyph_ic: Icon, tip_label: &'a str, m: Message| {
        let b = icon_button(
            glyph_ic.directed().glyph(),
            icon_button::State::default(),
            Some(m),
        );
        hint(b, tip_label, Why::Icon, Position::Top)
    };
    let dots = row((0..n).map(|i| {
        let on = i == at;
        container(Space::new())
            .width(if on {
                settings::PAGER_DOT_ON
            } else {
                settings::PAGER_DOT
            })
            .height(settings::PAGER_DOT)
            .style(move |_| container::Style {
                background: Some(if on { c().accent } else { c().rim }.into()),
                border: Border::default().rounded(radius::FULL),
                ..container::Style::default()
            })
            .into()
    }))
    .spacing(space::GAP);
    super::dir::row([
        arrow(Icon::Back, w.previous, prev),
        dots.into(),
        arrow(Icon::Forward, w.next, next),
        sub(Role::META, of_text).into(),
    ])
    .spacing(space::GAP)
    .align_y(Center)
    .into()
}

const MAX_W: f32 = 820.0;
const HEIGHT_SHARE: f32 = 0.42;
const MIN_W: f32 = 353.0;
const NATIVE: f32 = 1920.0;

pub fn stage_width(avail: f32, win_h: f32, scale: f32) -> f32 {
    let w = avail
        .min(MAX_W)
        .min(HEIGHT_SHARE * win_h * ASPECT)
        .max(MIN_W)
        .min(NATIVE / scale.max(0.1));
    w.min(avail).round()
}

/// The narrowest stage width (px) the decoder is asked for (B1).
const MIN_DECODE_PX: u32 = 64;

struct Media {
    frame: Option<Handle>,
    width: Arc<AtomicU32>,
    scale: f32,
    win_h: f32,
    fixed: Option<(f32, f32)>,
    radius: f32,
    fill_box: bool,
    cover: bool,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Media {
    fn size(&self) -> Size<Length> {
        match (self.fixed, self.fill_box) {
            (Some((w, h)), _) => Size::new(Length::Fixed(w), Length::Fixed(h)),
            (None, true) => Size::new(Length::Fill, Length::Fill),
            (None, false) => Size::new(Length::Fill, Length::Shrink),
        }
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let (w, h) = match (self.fixed, self.fill_box) {
            (Some((fw, fh)), _) => (fw.min(limits.max().width), fh),
            (None, true) => {
                let max = limits.max();
                let w = if max.width.is_finite() {
                    max.width
                } else {
                    960.0
                };
                let h = if max.height.is_finite() {
                    max.height
                } else {
                    (w / ASPECT).round()
                };
                (w, h)
            }
            (None, false) => {
                let avail = limits.max().width;
                let avail = if avail.is_finite() { avail } else { 340.0 };
                let w = stage_width(avail, self.win_h, self.scale);
                (w, (w / ASPECT).round())
            }
        };
        let px = (w * self.scale).round().max(1.0) as u32;
        // B1: a minimised window lays the stage out a pixel wide: keep the last real width, or
        // the decoder makes 1 px frames that the renderer then places a clip off
        if px >= MIN_DECODE_PX {
            self.width.store(px, Ordering::Relaxed);
        }
        layout::Node::new(Size::new(w, h))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let Some(frame) = &self.frame else {
            return;
        };
        let bounds = layout.bounds();
        // B1: not a 1 to 3 px frame (decoded for the stage a minimised window laid out); the
        // renderer places a picture by whole picture pixels, so it landed a clip off, over
        // the title bar, and stayed (the next frames repaint only the clip's own place)
        if let Handle::Rgba { width, height, .. } = frame
            && (*width < 4 || *height < 4)
        {
            return;
        }
        // cover: the clip fills its rounded block, no letterbox bars (owner, F-01f); the
        // maximised panel is 16:9 (AspectFit), so a 16:9 clip is never cropped there
        let rounded = super::thumb::round_handle(frame, bounds.size(), self.radius, self.cover);
        let image = Image {
            filter_method: FilterMethod::Linear,
            border_radius: self.radius.into(),
            snap: true,
            ..Image::new(rounded)
        };
        renderer.draw_image(image, bounds, bounds);
    }
}

/// The maximised player's three parts stacked to their content: the heading, the video (the largest
/// box of the clip's own aspect that fits, 16:9 until the first frame says otherwise) and the
/// controls straight under it. It is only as big as that group (`container` centres it in the window).
struct Player<'a, Message> {
    parts: [Element<'a, Message>; 3],
    frame: Option<Handle>,
    aspect: Option<f32>,
}

/// The clip's aspect from a frame's size. The frames are decoded at the width the stage asks for
/// (`Media::layout` tells it), so their heights are ROUNDED and a frame's own w / h moves by a
/// fraction of a percent with the width, between decoded frames and the still: a box fitted to
/// that moved by a pixel from frame to frame and the picture jumped. Quantised, every frame of a
/// clip gives the same aspect, so the layout depends on the clip and the window only.
fn clip_aspect(w: u32, h: u32) -> f32 {
    let a = w as f32 / h as f32;
    match (a - ASPECT).abs() < 0.01 {
        true => ASPECT, // the usual clip, exactly
        false => (a * 50.0).round() / 50.0,
    }
}

/// The video's side padding inside the panel.
const PLAYER_PAD: f32 = 20.0;
/// The narrowest panel (the controls need room even for a tall clip).
const PLAYER_MIN_W: f32 = 520.0;

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Player<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max = limits.max();
        let cap = max.width.min(settings::PREVIEW_MAX_W);
        // the clip's own aspect when it is known: the box then depends on the clip and the window
        // only, never on the size of the frame decoded now
        let aspect = self.aspect.unwrap_or_else(|| {
            (self.frame.as_ref())
                .and_then(|f| renderer.measure_image(f))
                .filter(|s| s.width > 0 && s.height > 0)
                .map_or(ASPECT, |s| clip_aspect(s.width, s.height))
        });
        let measure = |this: &mut Self, tree: &mut Tree, i: usize, w: f32| {
            let l = layout::Limits::new(Size::ZERO, Size::new(w, f32::INFINITY));
            this.parts[i]
                .as_widget_mut()
                .layout(&mut tree.children[i], renderer, &l)
        };
        // The heading and the controls wrap at the panel's FINAL width, which the video's size sets
        // (and their height sets back): settle it from the widest the panel can be.
        let mut panel_w = cap;
        let (mut vw, mut vh) = (1.0, 1.0);
        for _ in 0..4 {
            let (head_h, foot_h) = (
                measure(self, tree, 0, panel_w).size().height,
                measure(self, tree, 2, panel_w).size().height,
            );
            let room = (max.height - head_h - foot_h).max(1.0);
            let fit_w = (cap - 2.0 * PLAYER_PAD).max(1.0);
            (vw, vh) = match fit_w / aspect <= room {
                true => (fit_w, fit_w / aspect),
                false => (room * aspect, room),
            };
            (vw, vh) = (vw.round().max(1.0), vh.round().max(1.0));
            let next = (vw + 2.0 * PLAYER_PAD).max(PLAYER_MIN_W.min(cap)).round();
            let settled = (next - panel_w).abs() < 1.0;
            panel_w = next;
            if settled {
                break;
            }
        }
        let mut head = measure(self, tree, 0, panel_w);
        let mut foot = measure(self, tree, 2, panel_w);
        let (head_h, foot_h) = (head.size().height, foot.size().height);
        // (settled at this width; a last change of height only shrinks the video, never the window)
        let room = (max.height - head_h - foot_h).max(1.0);
        if vh > room {
            (vw, vh) = ((room * aspect).round().max(1.0), room.round().max(1.0));
        }
        let video_l = layout::Limits::new(Size::new(vw, vh), Size::new(vw, vh));
        let mut video =
            self.parts[1]
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, &video_l);
        head.move_to_mut(Point::ORIGIN);
        video.move_to_mut(Point::new(((panel_w - vw) * 0.5).round(), head_h));
        foot.move_to_mut(Point::new(0.0, head_h + vh));
        layout::Node::with_children(
            Size::new(panel_w, head_h + vh + foot_h),
            vec![head, video, foot],
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((part, t), l) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            part.as_widget()
                .draw(t, renderer, theme, style, l, cursor, viewport);
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((part, t), l) in (self.parts.iter_mut())
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut().operate(t, l, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((part, t), l) in (self.parts.iter_mut())
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut()
                .update(t, event, l, cursor, renderer, clipboard, shell, viewport);
        }
        // a press on the panel is the panel's, wherever on it: it must not fall through to the
        // dim under it (which closes the preview)
        let pressed = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Touch(iced::touch::Event::FingerPressed { .. })
        );
        if pressed && cursor.is_over(layout.bounds()) {
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        (self.parts.iter().zip(&tree.children).zip(layout.children()))
            .map(|((p, t), l)| {
                p.as_widget()
                    .mouse_interaction(t, l, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let found: Vec<_> = (self.parts.iter_mut())
            .zip(&mut tree.children)
            .zip(layout.children())
            .filter_map(|((p, t), l)| {
                p.as_widget_mut()
                    .overlay(t, l, renderer, viewport, translation)
            })
            .collect();
        (!found.is_empty()).then(|| overlay::Group::with_children(found).overlay())
    }
}

#[cfg(test)]
mod b1_tests {
    use super::*;
    use iced::widget::Space;
    use iced::widget::column as col;

    fn page(top: f32, frame: Handle) -> Element<'static, ()> {
        page_with(top, frame, Arc::new(AtomicU32::new(0)))
    }

    fn page_with(top: f32, frame: Handle, wide: Arc<AtomicU32>) -> Element<'static, ()> {
        let h = hero(Hero {
            title: "Ask AI",
            desc: "Ask a question.",
            lab: false,
            keys: vec!["Ctrl".into(), "E".into()],
            shown: true,
            toggle: Some(()),
            play: None,
            bigger: None,
            beside: false,
            note: None,
            frame: Some(frame),
            width: (wide, 1.0, 800.0),
            pager: None,
            words: Words::default(),
        });
        col![Space::new().height(top), h].into()
    }

    /// B1: a one pixel frame (decoded for the stage a minimised window laid out) is not drawn. The renderer places a picture by whole picture pixels, so a
    /// one pixel frame stretched over the clip landed a clip's width right and a whole clip up
    /// (over the title bar), and the next frames never painted there again.
    #[test]
    fn b1_a_one_pixel_frame_is_not_drawn() {
        use iced::advanced::{graphics::Viewport, mouse, renderer};
        use iced_runtime::user_interface::{Cache, UserInterface};
        let logical = Size::new(1280.0, 680.0);
        let (w, h) = (2560u32, 1360u32);
        let ink = |frame: Handle| {
            let mut r = crate::shared::kit::testing::shot::renderer();
            let mut ui =
                UserInterface::build(page(150.0, frame), logical, Cache::default(), &mut r);
            let style = renderer::Style {
                text_color: iced::Color::WHITE,
            };
            ui.draw(
                &mut r,
                &iced::Theme::Dark,
                &style,
                mouse::Cursor::Unavailable,
            );
            let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
            let mut mask = tiny_skia::Mask::new(w, h).unwrap();
            let viewport = Viewport::with_physical_size(Size::new(w, h), 2.0);
            let bg = crate::shared::kit::themes::c().bg;
            r.draw(
                &mut pixmap.as_mut(),
                &mut mask,
                &viewport,
                &[Rectangle::with_size(logical)],
                bg,
            );
            // the rows above the clip's card: only the window's own pixels
            let top = &pixmap.data()[..(300 * w as usize) * 4];
            top.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] == [251, 250, 250])
                .count()
        };
        let px = |n: u32| {
            let mut data = Vec::new();
            for _ in 0..n * n {
                data.extend_from_slice(&[250, 250, 251, 255]);
            }
            Handle::from_rgba(n, n, data)
        };
        assert_eq!(ink(px(1)), 0, "a one pixel frame is left out");
        assert_eq!(ink(px(3)), 0, "so is a three pixel one");
    }

    /// B1: a minimised window's one pixel wide stage does not become the width the decoder is asked
    /// for: the last real one stays.
    #[test]
    fn b1_a_minimised_stage_keeps_the_last_real_width() {
        let wide = Arc::new(AtomicU32::new(0));
        let px = Handle::from_rgba(2, 2, vec![9; 16]);
        let mut seen = Vec::new();
        for size in [900.0, 20.0, 900.0] {
            let _ = crate::shared::kit::testing::shot::render(
                page_with(0.0, px.clone(), wide.clone()),
                size as u32,
                700,
            );
            seen.push(wide.load(Ordering::Relaxed));
        }
        assert!(seen[0] >= MIN_DECODE_PX, "{seen:?}");
        assert_eq!(seen[1], seen[0], "the tiny layout left it: {seen:?}");
    }

    /// B1: the clip's frame is drawn at one place per frame, and what a page that moved (the new
    /// page's first frame was laid out under the old scroll offset) leaves behind is redrawn:
    /// the second frame's damage covers the first frame's picture AND the second's.
    #[test]
    fn b1_a_moved_clip_damages_where_it_was_and_where_it_is() {
        let px = |c: u8| Handle::from_rgba(2, 2, vec![c; 16]);
        let size = Size::new(900.0, 700.0);
        let frames = [page(0.0, px(255)), page(245.0, px(40))];
        let mut frames = frames.into_iter();
        let all = crate::shared::kit::testing::shot::damage(|_| frames.next(), size);
        let second = &all[1];
        let covers = |at: f32| {
            second
                .iter()
                .any(|r| r.y <= at + 24.0 && r.y + r.height >= at + settings::DEMO_H)
        };
        assert!(
            covers(settings::DEMO_PAD + 0.0),
            "the old picture is redrawn: {second:?}"
        );
        assert!(
            covers(245.0 + settings::DEMO_PAD),
            "the new picture is drawn: {second:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Seek, stage_width};

    #[test]
    fn the_stage_has_a_smart_size() {
        for (win_w, win_h, want) in [
            (800.0, 600.0, 448.0),
            (800.0, 400.0, 353.0),
            (1280.0, 720.0, 538.0),
            (1920.0, 1080.0, 806.0),
            (3440.0, 1440.0, 820.0),
        ] {
            let w = stage_width(win_w - 160.0, win_h, 1.0);
            assert_eq!(w, f32::min(want, win_w - 160.0), "{win_w}x{win_h}");
        }
        assert_eq!(stage_width(1760.0, 1080.0, 1.5), 806.0);
        assert_eq!(stage_width(3000.0, 3000.0, 3.0), 640.0);
        assert_eq!(stage_width(300.0, 600.0, 1.0), 300.0);
    }

    /// The bar's events one by one: (the pointer's x, the event) -> (messages, captured).
    fn seek_events(rtl: bool, events: &[(f32, iced::Event)]) -> Vec<(Vec<(u16, bool)>, bool)> {
        use iced::advanced::clipboard;
        use iced::widget::{Space, container};
        use iced::{Element, Fill, Point, Size, mouse};
        use iced_runtime::user_interface::{Cache, UserInterface};
        let _dir = crate::shared::kit::dir::scope(rtl);
        let track: Element<'_, (u16, bool)> = Space::new().width(Fill).height(18).into();
        let view = Element::new(Seek {
            track,
            to: |v, d| (v, d),
        });
        let mut renderer = crate::shared::kit::testing::shot::renderer();
        let mut ui = UserInterface::build(
            Element::from(container(view).width(Fill).height(Fill)),
            Size::new(400.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        events
            .iter()
            .map(|(x, e)| {
                let mut messages = Vec::new();
                let at = Point::new(*x, 5.0);
                let (_, st) = ui.update(
                    std::slice::from_ref(e),
                    mouse::Cursor::Available(at),
                    &mut renderer,
                    &mut clipboard::Null,
                    &mut messages,
                );
                (messages, st[0] == iced::event::Status::Captured)
            })
            .collect()
    }

    /// U-07 fix 3: the bar keeps the press, the drag and the release to itself, sends the held
    /// positions (`false`) and the let-go one (`true`).
    #[test]
    fn u07_the_seek_bar_captures_its_presses_drags_and_releases() {
        use iced::{Event, mouse::Button, mouse::Event as M};
        let got = seek_events(
            false,
            &[
                (
                    300.0,
                    Event::Mouse(M::CursorMoved {
                        position: iced::Point::new(300.0, 5.0),
                    }),
                ),
                (300.0, Event::Mouse(M::ButtonPressed(Button::Left))),
                (
                    100.0,
                    Event::Mouse(M::CursorMoved {
                        position: iced::Point::new(100.0, 5.0),
                    }),
                ),
                (100.0, Event::Mouse(M::ButtonReleased(Button::Left))),
            ],
        );
        assert_eq!(got[0], (vec![], false), "a move with no press is nobody's");
        assert_eq!(got[1], (vec![(750, false)], true), "press");
        assert_eq!(got[2], (vec![(250, false)], true), "drag");
        assert_eq!(got[3], (vec![(250, true)], true), "release");
    }

    /// U-07 fix 3: right to left the start of the clip is the bar's right end.
    #[test]
    fn u07_the_seek_bar_runs_right_to_left_in_arabic() {
        use iced::{Event, mouse::Button, mouse::Event as M};
        let got = seek_events(
            true,
            &[(390.0, Event::Mouse(M::ButtonPressed(Button::Left)))],
        );
        assert_eq!(got[0].0, vec![(25, false)], "the right end is the start");
    }
}
