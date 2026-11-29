//! Snip's picture as the user sees it (owner, 2026-11-16): the overlay's own bar
//! and its open AI chat drawn into the frozen frame, the way "Snip the
//! translated page" puts the translation in (`Session::seen`). Drawn by the same
//! views the windows use (`bottom_bar`, the chat panel), off screen
//! (`app::offscreen`): no new OS capture, so nothing asks again on Wayland.
//! The edge glow, the selection brackets and Snip's own parts stay out.

use iced::widget::{image, pin, stack};
use iced::{Element, Point, Rectangle, Size, Vector};

use super::message::{Message, Purpose};
use super::{App, SLIDE};
use crate::features::circle::screens::overlay::View;
use crate::features::snip::screens::pick::{OWN, Pick, Place};

/// What one screen's window draws of ours: its logical rects.
type Parts = Vec<Rectangle>;

impl App {
    /// Draws the bar (`with_bar`) and the open AI chat into every screen's frame, and lists
    /// where they are as picks (physical desktop px, like the windows').
    /// Only in main mode: nothing else of ours is on the overlay's frame. The capture widget
    /// takes the bar's place (the bar is hidden while it shows), so then no bar is drawn.
    pub(crate) fn draw_own_ui(&mut self, with_bar: bool) -> Vec<Pick> {
        if !matches!(self.o.purpose, Purpose::Search) || self.o.edit.is_some() {
            return Vec::new();
        }
        let start = self.place();
        let mut found: Vec<(Place, Rectangle)> = Vec::new();
        let first = self.o.frame.as_ref().and_then(|frame| {
            self.paint_own(
                self.overlay,
                frame,
                start.scale,
                self.o.screen,
                None,
                with_bar,
            )
        });
        if let Some((frame, parts)) = first {
            self.o.frame = Some(frame);
            found.extend(parts.into_iter().map(|r| (start, r)));
        }
        let others: Vec<_> = (self.o.screens.iter().enumerate())
            .filter_map(|(i, s)| {
                let at = self.paint_own(
                    s.window,
                    &s.frame,
                    s.place.scale,
                    s.place.size(),
                    Some(s.view),
                    with_bar,
                )?;
                Some((i, s.place, at))
            })
            .collect();
        for (i, place, (frame, parts)) in others {
            self.o.screens[i].frame = frame;
            found.extend(parts.into_iter().map(|r| (place, r)));
        }
        found
            .into_iter()
            .map(|(place, r)| {
                let (x, y) = place.origin;
                let at = Point::new(x as f32 + r.x * place.scale, y as f32 + r.y * place.scale);
                Pick::window(
                    Rectangle::new(at, r.size() * place.scale),
                    "OpenCircle",
                    OWN,
                )
            })
            .collect()
    }

    /// `frame` (the screen drawn in `window`, `size` logical px at `scale`) with
    /// the bar and the chat that window draws, and where they are (its logical
    /// px). `view`: an other screen's map from the starting screen's px.
    fn paint_own(
        &self,
        window: iced::window::Id,
        frame: &image::Handle,
        scale: f32,
        size: Size,
        view: Option<View>,
        with_bar: bool,
    ) -> Option<(image::Handle, Parts)> {
        let to_screen = |r: Rectangle| view.map_or(r, |v| v.rect_to_screen(r));
        let mut layers: Vec<Element<'_, Message>> = Vec::new();
        let mut parts: Parts = Vec::new();
        if with_bar && self.bottom_bar_shown() && self.bar_window() == window {
            // where the user sees it: still sliding into place as the overlay opens
            let rise = (1.0 - self.appeared()) * SLIDE;
            let at = to_screen(Rectangle::new(
                self.bar_at() + Vector::new(0.0, rise),
                self.dock_size(),
            ));
            layers.push(pin(self.bottom_bar()).position(at.position()).into());
            parts.push(at);
        }
        if let Some((id, panel)) = &self.o.ai_chat
            && self.chat_window() == window
        {
            let id = *id;
            let at = to_screen(self.chat_card_at());
            let card = panel.view(at, size, self.o.chat_hover);
            layers.push(card.map(move |msg| Message::AiChat(id, msg)));
            parts.push(at);
        } else if let Some(chat) = (self.chat.as_ref())
            .filter(|_| self.o.chat_fixed.is_none() && self.chat_window() == window)
        {
            // the pinned chat where the overlay docked it (one it found pinned is in the grab
            // already, where it was): Snip's picture keeps it while its window is away
            let id = chat.id;
            let at = to_screen(self.chat_rect());
            let card = chat.panel.view(at, size, self.o.chat_hover);
            layers.push(card.map(move |msg| Message::AiChat(id, msg)));
            parts.push(at);
        }
        if layers.is_empty() {
            return None;
        }
        let drawn = super::offscreen::over(frame, scale, stack(layers).into())?;
        Some((drawn, parts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::open_app;
    use crate::features::ask_ai::screens::ai_chat::AiChat;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use crate::shared::picture::Crop;

    fn pixels(frame: &Option<image::Handle>) -> Vec<u8> {
        match frame {
            Some(image::Handle::Rgba { pixels, .. }) => pixels.to_vec(),
            _ => panic!("an rgba frame"),
        }
    }

    /// The pixels of `a` and `b` that differ inside (or outside) `rects`.
    fn differing(a: &[u8], b: &[u8], width: usize, rects: &[Rectangle], inside: bool) -> usize {
        (0..a.len() / 4)
            .filter(|&i| {
                let p = Point::new((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
                rects.iter().any(|r| r.contains(p)) == inside
                    && a[i * 4..i * 4 + 4] != b[i * 4..i * 4 + 4]
            })
            .count()
    }

    /// Snip pressed on the open overlay takes the picture as the user sees it:
    /// the bar and the chat in it (and as picks), the rest of the frame as it
    /// was; English and Arabic, both themes, 1x and 2x.
    #[test]
    fn the_picture_has_the_bar_and_the_chat_in_it() {
        for arabic in [false, true] {
            let _ar = arabic.then(crate::shared::kit::testing::arabic);
            for theme in [&SAPPHIRE, &DAYLIGHT] {
                for scale in [1.0, 2.0] {
                    themes::set(theme);
                    let (w, h) = (1280usize, 800u32);
                    let mut app = open_app(w as u32, h, scale);
                    let crop = Crop {
                        width: 8,
                        height: 8,
                        rgba: vec![200; 8 * 8 * 4],
                    };
                    app.o.ai_chat = Some((1, AiChat::open(crop, None, false).0));
                    let before = pixels(&app.o.frame);
                    let bar = Rectangle::new(app.bar_at(), app.dock_size()) * scale;
                    let card = app.chat_card_at() * scale;
                    let picks = app.draw_own_ui(true);
                    let after = pixels(&app.o.frame);
                    let name = format!("ar {arabic} {} {scale}x", theme.id);
                    assert!(
                        differing(&before, &after, w, &[bar], true) > 100,
                        "bar: {name}"
                    );
                    assert!(
                        differing(&before, &after, w, &[card], true) > 100,
                        "chat: {name}"
                    );
                    let strays = differing(&before, &after, w, &[bar, card], false);
                    assert_eq!(strays, 0, "the rest of the frame is as it was: {name}");
                    let rects: Vec<_> = picks.iter().map(|p| (p.label.as_str(), p.rect)).collect();
                    assert_eq!(
                        rects,
                        [("Window: OpenCircle", bar), ("Window: OpenCircle", card)],
                        "{name}"
                    );
                }
            }
        }
        themes::set(&SAPPHIRE);
    }

    /// W53 (owner, 2026-11-18: the chat flashed at Snip and at Snip's Copy): a chat pinned in
    /// this overlay (docked by it, so not in the grab) is in Snip's picture where it was; its
    /// window goes away under Snip and comes back before the overlay goes, never hidden and
    /// shown again where windows fade (Windows: clear and back, no blank first frame).
    #[test]
    fn a_pinned_chat_stays_on_screen_through_snip() {
        let mut app = open_app(1280, 800, 1.0);
        app.can_hide = true; // its own window, as on Windows and X11
        crate::app::tests::drag(
            &mut app,
            Point::new(50.0, 50.0),
            Point::new(150.0, 120.0),
            false,
        );
        let crop = app.crop().unwrap();
        drop(app.open_chat(crop, None));
        let id = app.o.ai_chat.as_ref().unwrap().0;
        crate::app::tests::pin_kept_open(&mut app, id);
        assert!(
            app.chat.is_some() && app.chat_win.is_some(),
            "pinned, in its window"
        );
        let card = app.chat_rect();
        let before = pixels(&app.o.frame);
        let _ = app.snip_here(None);
        let after = pixels(&app.o.frame);
        assert!(
            differing(&before, &after, 1280, &[card], true) > 100,
            "the chat in Snip's picture"
        );
        crate::app::windows::ALPHA_NOW.with(|c| c.borrow_mut().clear());
        let _ = app.sync_chat_window();
        assert!(
            app.chat_win.as_ref().unwrap().hidden,
            "its window away under Snip"
        );
        let _ = app.update(Message::Escape); // the widget's Esc is Back: the main bar again
        assert!(app.bottom_bar_shown(), "the main bar is back");
        let _ = app.update(Message::Escape); // the overlay closes
        assert!(app.o.is_none(), "closed");
        assert!(
            !app.chat_win.as_ref().unwrap().hidden,
            "back with the overlay's close"
        );
        let win = app.chat_win.as_ref().unwrap().id;
        let now: Vec<_> = crate::app::windows::ALPHA_NOW
            .with(|c| std::mem::take(&mut *c.borrow_mut()))
            .into_iter()
            .filter(|(w, _)| *w == win)
            .collect();
        let want = match crate::shared::platform::shape::can_fade() {
            true => vec![(win, 0.0), (win, 1.0)],
            false => Vec::new(),
        };
        assert_eq!(now, want);
    }

    /// Review fix 4: a new Snip session (here from a translated view's overlay) opens the widget at
    /// the remembered spot, not at an earlier session's drop point.
    #[test]
    fn a_new_snip_session_forgets_the_old_drop_point() {
        let mut app = open_app(1280, 800, 1.0);
        app.o.bar_left = Some(Point::new(10.0, 10.0));
        let _ = app.snip_here(None);
        assert!(app.o.bar_left.is_none());
    }

    /// U-06 item 9: the capture widget REPLACES the main bar: with nothing picked the bar is
    /// not drawn into the picture under the widget (it hides, the widget takes its spot);
    /// Snip pressed on a picked area (the toolbar replaces the bar) still keeps the bar's look.
    #[test]
    fn u06_9_the_widget_replaces_the_bar_instead_of_overlaying_it() {
        let mut app = open_app(1280, 800, 1.0);
        let before = pixels(&app.o.frame);
        let _ = app.snip_here(None);
        assert_eq!(pixels(&app.o.frame), before, "no bar under the widget");
        assert!(app.pick_switch_on() && !app.bottom_bar_shown());
        let mut picked = open_app(1280, 800, 1.0);
        let before = pixels(&picked.o.frame);
        let _ = picked.snip_here(Some(Rectangle::new(
            Point::new(100.0, 100.0),
            Size::new(300.0, 200.0),
        )));
        assert!(
            pixels(&picked.o.frame) != before,
            "a picked area: the bar is in the picture"
        );
    }
}
