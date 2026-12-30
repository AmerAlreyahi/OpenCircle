//! A formula drawn as in a textbook (owner, 2026-12-30: "real math"): RaTeX reads the LaTeX and lays
//! it out with KaTeX's fonts, its shapes are filled here in the theme's text colour, sharp at every
//! size. What it can't draw (`draws`: a mistake, a letter its fonts lack, such as Arabic) the
//! caller shows as text (`ask_ai::math`).
use iced::widget::canvas::{self, Frame, Path};
use iced::{Element, Point, Rectangle, Renderer, Theme, mouse};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::themes::c;

/// A model's answer is untrusted: a longer formula stays text (RaTeX limits its depth itself).
const MAX_LEN: usize = 4_000;
/// And one that would be drawn bigger than this (em).
const MAX_SIDE: f32 = 400.0;
/// KaTeX's formulas are this much bigger than the text round them.
const BIGGER: f32 = 1.21;
/// The thread a formula is laid out on: a fault there is no crash (`log`).
pub const THREAD: &str = "formula";
/// Formulas kept laid out.
const KEPT: usize = 128;

/// A formula's shapes, in em, from its top left.
struct Laid {
    shapes: Vec<Path>,
    width: f32,
    height: f32,
}

/// An outline's step (points in em).
#[derive(Clone, Copy)]
enum Step {
    Move([f32; 2]),
    Line([f32; 2]),
    Quad([f32; 2], [f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

thread_local!(static LAID: RefCell<HashMap<String, Option<Rc<Laid>>>> = RefCell::default());

/// Whether `latex` can be drawn.
pub fn draws(latex: &str) -> bool {
    laid(latex).is_some()
}

/// `latex` for text of `size` px; `None`: it can't be drawn.
pub fn formula<'a, M: 'a>(latex: &str, size: f32) -> Option<Element<'a, M>> {
    let laid = laid(latex)?;
    let em = size * BIGGER;
    let (w, h) = ((laid.width * em).ceil(), (laid.height * em).ceil());
    Some(
        canvas::Canvas::new(Drawn { laid, em })
            .width(w)
            .height(h)
            .into(),
    )
}

fn laid(latex: &str) -> Option<Rc<Laid>> {
    LAID.with_borrow_mut(|kept| {
        if let Some(known) = kept.get(latex) {
            return known.clone();
        }
        if kept.len() >= KEPT {
            kept.clear();
        }
        let laid = lay_out(latex).map(Rc::new);
        kept.insert(latex.to_string(), laid.clone());
        laid
    })
}

/// On a thread of its own: room enough for a deep formula, and a fault in the library ends there.
fn lay_out(latex: &str) -> Option<Laid> {
    if latex.len() > MAX_LEN {
        return None;
    }
    let latex = latex.to_string();
    let work = move || shapes(&latex);
    let thread = std::thread::Builder::new()
        .name(THREAD.into())
        .stack_size(16 << 20)
        .spawn(work);
    let (outlines, width, height) = thread.ok()?.join().ok()??;
    let shapes = outlines.iter().map(|steps| path(steps)).collect();
    Some(Laid {
        shapes,
        width,
        height,
    })
}

fn path(steps: &[Step]) -> Path {
    let p = |[x, y]: [f32; 2]| Point::new(x, y);
    Path::new(|b| {
        for step in steps {
            match *step {
                Step::Move(to) => b.move_to(p(to)),
                Step::Line(to) => b.line_to(p(to)),
                Step::Quad(a, to) => b.quadratic_curve_to(p(a), p(to)),
                Step::Cubic(a, z, to) => b.bezier_curve_to(p(a), p(z), p(to)),
                Step::Close => b.close(),
            }
        }
    })
}

type Outlines = (Vec<Vec<Step>>, f32, f32);

fn shapes(latex: &str) -> Option<Outlines> {
    use ratex_types::display_item::DisplayItem as Item;
    use ratex_types::path_command::PathCommand as To;
    let read = ratex_parser::parser::parse(latex).ok()?;
    let list = ratex_layout::layout(&read, &ratex_layout::LayoutOptions::default());
    let list = ratex_layout::to_display_list(&list);
    let (width, height) = (list.width as f32, list.total_height() as f32);
    let sane = |v: f32| v.is_finite() && v > 0.0 && v < MAX_SIDE;
    if !sane(width) || !sane(height) {
        return None;
    }
    let mut fonts: HashMap<String, Box<[u8]>> = HashMap::new();
    let mut out = Vec::with_capacity(list.items.len());
    let block = |x: f64, y: f64, w: f64, h: f64| {
        let [l, t, r, b] = [x, y, x + w, y + h].map(|v| v as f32);
        vec![
            Step::Move([l, t]),
            Step::Line([r, t]),
            Step::Line([r, b]),
            Step::Line([l, b]),
            Step::Close,
        ]
    };
    for item in &list.items {
        match item {
            Item::GlyphPath {
                x,
                y,
                scale,
                font,
                char_code,
                ..
            } => {
                let id = ratex_font::FontId::parse(font)?;
                if !fonts.contains_key(font) {
                    let bytes = ratex_katex_fonts::ttf_bytes(&format!("KaTeX_{font}.ttf"))?;
                    fonts.insert(font.clone(), bytes.into_owned().into());
                }
                let face = ttf_parser::Face::parse(&fonts[font], 0).ok()?;
                let letter = ratex_font::katex_ttf_glyph_char(id, *char_code);
                let glyph = face.glyph_index(letter)?;
                let k = *scale as f32 / f32::from(face.units_per_em());
                let mut outline = Outline {
                    at: [*x as f32, *y as f32],
                    k,
                    steps: Vec::new(),
                };
                // (a space has none)
                if face.outline_glyph(glyph, &mut outline).is_some() {
                    out.push(outline.steps);
                }
            }
            Item::Line {
                x,
                y,
                width,
                thickness,
                ..
            } => out.push(block(*x, y - thickness / 2.0, *width, *thickness)),
            Item::Rect {
                x,
                y,
                width,
                height,
                ..
            } => out.push(block(*x, *y, *width, *height)),
            Item::Path { fill: false, .. } => return None,
            Item::Path { x, y, commands, .. } => {
                let p = |a: &f64, b: &f64| [(x + a) as f32, (y + b) as f32];
                // each part by itself: they may turn against each other
                for part in commands.split_inclusive(|c| matches!(c, To::Close)) {
                    out.push(
                        (part.iter())
                            .map(|c| match c {
                                To::MoveTo { x, y } => Step::Move(p(x, y)),
                                To::LineTo { x, y } => Step::Line(p(x, y)),
                                To::QuadTo { x1, y1, x, y } => Step::Quad(p(x1, y1), p(x, y)),
                                To::CubicTo {
                                    x1,
                                    y1,
                                    x2,
                                    y2,
                                    x,
                                    y,
                                } => Step::Cubic(p(x1, y1), p(x2, y2), p(x, y)),
                                To::Close => Step::Close,
                            })
                            .collect(),
                    );
                }
            }
        }
    }
    Some((out, width, height))
}

/// A letter's outline: the font's units, up is up, to em, down is up.
struct Outline {
    at: [f32; 2],
    k: f32,
    steps: Vec<Step>,
}

impl Outline {
    fn p(&self, x: f32, y: f32) -> [f32; 2] {
        [self.at[0] + x * self.k, self.at[1] - y * self.k]
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Move(self.p(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Line(self.p(x, y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.steps.push(Step::Quad(self.p(x1, y1), self.p(x, y)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, z) = (self.p(x1, y1), self.p(x2, y2));
        self.steps.push(Step::Cubic(a, z, self.p(x, y)));
    }
    fn close(&mut self) {
        self.steps.push(Step::Close);
    }
}

struct Drawn {
    laid: Rc<Laid>,
    em: f32,
}

impl<M> canvas::Program<M> for Drawn {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.scale(self.em);
        for shape in &self.laid.shapes {
            frame.fill(shape, c().text);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's formulas (2026-12-30) are drawn; a mistake, a letter the fonts lack and a
    /// formula made to break it come back as "can't", at once.
    #[test]
    fn formulas_are_drawn_or_said_not_to_be() {
        for ok in [
            r"\frac{a+b}{c} = 5",
            r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
            r"\int_a^b f(x)\,dx = F(b) - F(a)",
            r"\begin{bmatrix} 1 & 2 \\ 3 & 4 \end{bmatrix}",
            r"\mu = \frac{1}{N}\sum_{i=1}^{N} x_i",
            r"\$1{,}020 + \$51 = \mathbf{\$1{,}071}",
        ] {
            assert!(draws(ok), "{ok}");
        }
        let deep = format!("{}x{}", r"\sqrt{".repeat(300), "}".repeat(300));
        let chain = r"\sqrt".repeat(700);
        let bomb = r"\def\a{xxxxxxxxxx}\def\b{\a\a\a\a\a\a\a\a}\def\c{\b\b\b\b\b\b\b\b}\def\d{\c\c\c\c\c\c\c\c}\def\e{\d\d\d\d\d\d\d\d}\def\f{\e\e\e\e\e\e\e\e}\f\f\f\f";
        let huge = r"\rule{99999em}{99999em}";
        let start = std::time::Instant::now();
        for bad in [
            r"\frac{a}{",
            r"\text{السعر} = 5",
            &deep,
            &chain,
            bomb,
            huge,
            &"x".repeat(MAX_LEN + 1),
        ] {
            assert!(!draws(bad), "{}", &bad[..bad.len().min(40)]);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
