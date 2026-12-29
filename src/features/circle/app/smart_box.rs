//! The smart box (owner, 2026-12-28): a box or circle drawn near a window, picture or control
//! settles on it, and over the box the wheel steps to the next bigger or smaller one under the pointer (the
//! box as drawn is one of the steps). Snip's own finder does the looking (`Finder`: the
//! windows as frozen, topmost first; on Windows their controls, read once the first stroke
//! begins). X11 has windows only, Wayland neither: there a box stays as drawn and the wheel
//! zooms, as it does everywhere off the box.

use iced::{Point, Rectangle, Task};

use crate::app::App;
use crate::app::message::Message;
use crate::features::circle::screens::overlay;
use crate::features::snip::{Finder, Pick};

/// What the smart box knows in this opening (made as the first stroke begins).
pub(crate) struct Boxes {
    finder: Finder,
    /// The box as it was drawn: a step of the wheel too.
    drawn: Rectangle,
    /// Part of a notch (a touchpad sends many small ones).
    notch: f32,
}

/// How far (logical px) each edge of a drawn box may be from the target's: a circle is a rough
/// gesture, a dragged box a careful one.
fn reach(area: Rectangle, kind: overlay::Kind) -> f32 {
    let side = area.width.min(area.height);
    match kind {
        overlay::Kind::Loop => (side * 0.15).clamp(16.0, 48.0),
        _ => (side * 0.06).clamp(6.0, 16.0),
    }
}

impl App {
    /// A stroke begins at `at` (image px): the windows there are asked for their controls, so
    /// they are known by the time it ends.
    pub(crate) fn look_for_boxes(&mut self, at: Point) -> Task<Message> {
        let mut read = Task::none();
        if self.o.boxes.is_none() && !self.o.windows.is_empty() {
            let mut finder = Finder::new(self.o.windows.clone(), self.place(), false, None);
            finder.set_monitors(self.monitors());
            if cfg!(windows) {
                let (ask, asked) = std::sync::mpsc::channel();
                finder.set_reader(ask, 0);
                read = self.read_controls(asked);
            }
            self.o.boxes = Some(Box::new(Boxes {
                finder,
                drawn: Rectangle::default(),
                notch: 0.0,
            }));
        }
        if let Some(b) = &mut self.o.boxes {
            b.finder.point(at);
        }
        read
    }

    /// Controls of a window arrived (`read_controls`).
    pub(crate) fn boxes_found(&mut self, controls: Vec<Pick>) {
        if let Some(b) = &mut self.o.boxes {
            b.finder.add_controls(controls);
        }
    }

    /// The box `area`, just drawn, settled on what it was drawn round, if anything is that near.
    pub(crate) fn settled_box(&mut self, area: Rectangle, kind: overlay::Kind) -> Rectangle {
        let zoom = self.o.view.zoom();
        let Some(b) = &mut self.o.boxes else {
            return area;
        };
        (b.drawn, b.notch) = (area, 0.0);
        match kind {
            overlay::Kind::Loop | overlay::Kind::Drag => (b.finder)
                .near(area, reach(area, kind) / zoom)
                .unwrap_or(area),
            // (a scribble marks words, not a box)
            _ => area,
        }
    }

    /// The wheel at `at` (screen px): over the box it takes the next bigger (`notches` > 0, as in
    /// Snip) or smaller one; `None`: not over a box with others round it, the wheel is the zoom's.
    pub(crate) fn step_box(&mut self, at: Point, notches: f32) -> Option<Task<Message>> {
        let p = self.o.view.to_image(at);
        let on = (self.o.selection)
            .filter(|s| s.kind != overlay::Kind::Word && s.area.contains(p))
            .filter(|_| self.handles() && self.o.ai_chat.is_none())?;
        let b = self.o.boxes.as_mut()?;
        if !b.finder.has_boxes_at(p) {
            return None;
        }
        b.notch += notches;
        if b.notch.abs() < 1.0 {
            return Some(Task::none());
        }
        let bigger = std::mem::take(&mut b.notch) > 0.0;
        let Some(next) = b.finder.next_box(p, on.area, b.drawn, bigger) else {
            return Some(Task::none()); // the last one that way
        };
        let o = &mut *self.o;
        (o.morph, o.text_mode, o.scan, o.word) = (None, None, None, None);
        self.select(next);
        if self.snaps()
            && let Some(sel) = &mut self.o.selection
        {
            (*sel, self.o.stroke) = overlay::snap(next);
        }
        Some(self.selected())
    }
}

#[cfg(test)]
mod tests {
    use iced::{Point, Rectangle, Size};

    use crate::app::App;
    use crate::app::tests::{drag, open_app};
    use crate::features::circle::screens::overlay;
    use crate::features::snip::Pick;
    use crate::shared::config::SelectStyle;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    const WINDOW: Rectangle = Rectangle {
        x: 100.0,
        y: 80.0,
        width: 500.0,
        height: 400.0,
    };
    const PICTURE: Rectangle = Rectangle {
        x: 150.0,
        y: 150.0,
        width: 200.0,
        height: 120.0,
    };

    /// A 1000 x 700 screen with a window that has a picture in it, another window behind.
    fn app() -> App {
        let mut app = open_app(1000, 700, 1.0);
        app.o.behaviour.style = SelectStyle::Snap;
        app.o.windows = vec![
            Pick::window(WINDOW, "Page", 1),
            Pick::window(rect(0.0, 0.0, 900.0, 600.0), "Behind", 2),
        ];
        app
    }

    fn draw(app: &mut App, r: Rectangle, off: f32) {
        let (a, b) = (
            r.position(),
            r.position() + Size::new(r.width, r.height).into(),
        );
        app.o.selection = None; // (a press in the last one would move it)
        let _ = app.look_for_boxes(a);
        app.boxes_found(vec![Pick::control(PICTURE, "image: Cat", 1)]);
        drag(
            app,
            a + iced::Vector::new(off, off),
            b - iced::Vector::new(off, off),
            false,
        );
    }

    fn wheel(app: &mut App, at: Point, notches: f32) {
        let _ = app.on_overlay(overlay::Event::Zoom { at, notches });
    }

    #[test]
    fn a_box_drawn_near_a_window_or_a_control_settles_on_it_others_stay() {
        let mut app = app();
        draw(&mut app, PICTURE, 6.0);
        assert_eq!(app.area(), PICTURE);
        draw(&mut app, WINDOW, -9.0);
        assert_eq!(app.area(), WINDOW);
        let mine = rect(220.0, 200.0, 180.0, 160.0);
        draw(&mut app, mine, 0.0);
        assert_eq!(app.area(), mine, "nothing there: as drawn");
        // the window behind is covered where the box's middle is: never a target there
        draw(&mut app, rect(0.0, 0.0, 900.0, 600.0), 5.0);
        assert_eq!(app.area(), rect(5.0, 5.0, 890.0, 590.0));
    }

    #[test]
    fn over_the_box_the_wheel_steps_elsewhere_it_zooms() {
        let mut app = app();
        let mine = rect(160.0, 160.0, 60.0, 50.0);
        draw(&mut app, mine, 0.0);
        let over = Point::new(180.0, 180.0);
        let mut seen = vec![app.area()];
        for _ in 0..4 {
            wheel(&mut app, over, 1.0);
            seen.push(app.area());
        }
        let screen = rect(0.0, 0.0, 1000.0, 700.0);
        assert_eq!(seen, [mine, PICTURE, WINDOW, screen, screen]);
        for want in [WINDOW, PICTURE, mine, mine] {
            wheel(&mut app, over, -1.0);
            assert_eq!(app.area(), want);
        }
        // a touchpad's small steps add up to one
        wheel(&mut app, over, 0.4);
        assert_eq!(app.area(), mine);
        wheel(&mut app, over, 0.7);
        assert_eq!(app.area(), PICTURE);
        assert_eq!(app.o.view.zoom(), 1.0);
        assert!(app.o.zoom.is_none());
        wheel(&mut app, Point::new(900.0, 650.0), 1.0);
        assert!(
            app.view_moving() || app.o.view.zoom() > 1.0,
            "off the box: the zoom"
        );
        assert_eq!(app.area(), PICTURE);
    }

    /// Wayland lists no windows: as before.
    #[test]
    fn without_a_window_list_a_box_stays_and_the_wheel_zooms() {
        let mut app = app();
        app.o.windows.clear();
        draw(&mut app, PICTURE, 6.0);
        assert_eq!(app.area(), rect(156.0, 156.0, 188.0, 108.0));
        wheel(&mut app, PICTURE.center(), 1.0);
        assert!(app.view_moving() || app.o.view.zoom() > 1.0);
    }
}
