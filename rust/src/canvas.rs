//! A small drawing surface: filled shapes, thick lines, and text.
//!
//! It draws at double size without smoothing, then shrinks, the same way the Python version does, so the two
//! make the same pictures.

use std::sync::LazyLock;

use ab_glyph::{Font, FontRef, Glyph, GlyphId, PxScale, ScaleFont, point};

pub type Color = [u8; 3];
pub type Point = (f64, f64);

static FONT: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!(
        "../../storypath_roller/data/fonts/DejaVuSans-Bold.ttf"
    ))
    .expect("the bundled font loads")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Color>,
}

/// Find the filled part of a shape, one row at a time. Corners sit on whole pixels, and edges are included.
fn fill(points: &[Point], mut span: impl FnMut(i64, i64, i64)) {
    let corners: Vec<(i64, i64)> = points.iter().map(|&(x, y)| (x as i64, y as i64)).collect();
    let (Some(top), Some(bottom)) = (
        corners.iter().map(|p| p.1).min(),
        corners.iter().map(|p| p.1).max(),
    ) else {
        return;
    };
    let edges: Vec<_> = (0..corners.len())
        .map(|i| (corners[i], corners[(i + 1) % corners.len()]))
        .map(|(a, b)| if a.1 <= b.1 { (a, b) } else { (b, a) })
        .collect();
    let mut crossings = Vec::new();
    for y in top..=bottom {
        crossings.clear();
        for &((x0, y0), (x1, y1)) in &edges {
            if y0 == y1 {
                if y == y0 {
                    span(y, x0.min(x1), x0.max(x1));
                }
            } else if (y0..y1).contains(&y) || (y == y1 && y == bottom) {
                crossings.push(x0 as f64 + (y - y0) as f64 * (x1 - x0) as f64 / (y1 - y0) as f64);
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.chunks_exact(2) {
            span(
                y,
                (pair[0] + 0.5).floor() as i64,
                (pair[1] - 0.5).ceil() as i64,
            );
        }
    }
}

/// The corners of a thick line.
fn thick_line(from: Point, to: Point, width: i64) -> [Point; 4] {
    let half_up = |n: f64| n.signum() * (n.abs() + 0.5).floor();
    let half_down = |n: f64| n.signum() * (n.abs() - 0.5).ceil();
    let (x0, y0, x1, y1) = (from.0.trunc(), from.1.trunc(), to.0.trunc(), to.1.trunc());
    let (dx, dy) = (x1 - x0, y1 - y0);
    let length = dx.hypot(dy).max(f64::MIN_POSITIVE);
    let half = (width - 1) as f64 / 2.0;
    let (near, far) = (half_down(half) / length, half_up(half) / length);
    let (x_near, x_far) = (half_down(near * dy), half_down(far * dy));
    let (y_near, y_far) = (half_up(near * dx), half_up(far * dx));
    [
        (x0 - x_near, y0 + y_far),
        (x1 - x_near, y1 + y_far),
        (x1 + x_far, y1 - y_near),
        (x0 + x_far, y0 - y_near),
    ]
}

impl Canvas {
    pub fn new(width: usize, height: usize, color: Color) -> Self {
        Self {
            width,
            height,
            pixels: vec![color; width * height],
        }
    }

    fn row(&mut self, y: i64, from: i64, to: i64, color: Color) {
        if y < 0 || y >= self.height as i64 || to < 0 || from >= self.width as i64 || from > to {
            return;
        }
        let start = y as usize * self.width;
        let (from, to) = (from.max(0) as usize, (to as usize).min(self.width - 1));
        self.pixels[start + from..=start + to].fill(color);
    }

    pub fn polygon(&mut self, points: &[Point], color: Color) {
        fill(points, |y, from, to| self.row(y, from, to, color));
    }

    pub fn line(&mut self, from: Point, to: Point, width: i64, color: Color) {
        self.polygon(&thick_line(from, to, width), color);
    }

    /// A line through several points, with round corners when it's thick enough to need them.
    pub fn path(&mut self, points: &[Point], width: i64, color: Color) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], width, color);
        }
        if width > 4 && points.len() > 2 {
            for &(x, y) in &points[1..points.len() - 1] {
                self.disc((x.trunc(), y.trunc()), width as f64 / 2.0, color);
            }
        }
    }

    fn disc(&mut self, (cx, cy): Point, radius: f64, color: Color) {
        let reach = radius.floor() as i64;
        for dy in -reach..=reach {
            let half = (radius * radius - (dy * dy) as f64).max(0.0).sqrt() as i64;
            self.row(cy as i64 + dy, cx as i64 - half, cx as i64 + half, color);
        }
    }

    /// Crosshatch the inside of a shape.
    pub fn hatch(&mut self, shape: &[Point], color: Color, step: usize, width: i64) {
        let low = |pick: fn(&Point) -> f64| {
            shape.iter().map(pick).fold(f64::INFINITY, f64::min) as i64 - 2
        };
        let high = |pick: fn(&Point) -> f64| {
            shape.iter().map(pick).fold(f64::NEG_INFINITY, f64::max) as i64 + 3
        };
        let (x0, y0) = (low(|p| p.0), low(|p| p.1));
        let (w, h) = (high(|p| p.0) - x0, high(|p| p.1) - y0);
        let mut lines = vec![false; (w * h) as usize];
        let mut mark = |points: &[Point]| {
            fill(points, |y, from, to| {
                if (0..h).contains(&y) && to >= 0 && from < w {
                    lines[(y * w + from.max(0)) as usize..=(y * w + to.min(w - 1)) as usize]
                        .fill(true);
                }
            });
        };
        for x in (-h..w + h).step_by(step) {
            let (x, h) = (x as f64, h as f64);
            mark(&thick_line((x, h), (x + h, 0.0), width));
            mark(&thick_line((x, 0.0), (x + h, h), width));
        }
        let local: Vec<Point> = shape
            .iter()
            .map(|&(x, y)| (x - x0 as f64, y - y0 as f64))
            .collect();
        fill(&local, |y, from, to| {
            for x in from.max(0)..=to.min(w - 1) {
                if lines[(y * w + x) as usize] {
                    self.row(y + y0, x + x0, x + x0, color);
                }
            }
        });
    }

    fn blend(&mut self, x: i64, y: i64, color: Color, strength: f32) {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        let pixel = &mut self.pixels[y as usize * self.width + x as usize];
        for (have, want) in pixel.iter_mut().zip(color) {
            *have = (f32::from(*have)
                + (f32::from(want) - f32::from(*have)) * strength.clamp(0.0, 1.0))
            .round() as u8;
        }
    }

    /// Write text centered up and down on a point. `outline` is an extra border, as a width and a color.
    pub fn text(
        &mut self,
        text: &str,
        at: Point,
        size: u32,
        align: Align,
        color: Color,
        outline: Option<(i64, Color)>,
    ) {
        let font = &*FONT;
        let em = font.units_per_em().unwrap_or(2048.0);
        let size = size as f32;
        let scaled = font.as_scaled(PxScale::from(size * font.height_unscaled() / em));
        let (rise, drop) = (
            (font.ascent_unscaled() * size / em).ceil(),
            (font.descent_unscaled() * size / em).floor(),
        );
        let mut pen = 0.0f32;
        let mut previous: Option<GlyphId> = None;
        let mut glyphs: Vec<Glyph> = Vec::new();
        for c in text.chars() {
            let id = font.glyph_id(c);
            pen += previous.map_or(0.0, |p| scaled.kern(p, id).round());
            glyphs.push(id.with_scale_and_position(scaled.scale(), point(pen, 0.0)));
            pen += scaled.h_advance(id).round();
            previous = Some(id);
        }
        let left = match align {
            Align::Left => 0.0,
            Align::Middle => pen / 2.0,
            Align::Right => pen,
        };
        let origin = point(at.0 as f32 - left, at.1 as f32 + (rise + drop) / 2.0);
        let mut ink: Vec<(i64, i64, f32)> = Vec::new();
        for mut glyph in glyphs {
            glyph.position += origin;
            if let Some(shape) = font.outline_glyph(glyph) {
                let corner = shape.px_bounds().min;
                shape.draw(|x, y, strength| {
                    if strength > 0.0 {
                        ink.push((
                            corner.x as i64 + i64::from(x),
                            corner.y as i64 + i64::from(y),
                            strength,
                        ));
                    }
                });
            }
        }
        if let Some((width, color)) = outline {
            for &(x, y, strength) in &ink {
                if strength > 0.5 {
                    self.disc((x as f64, y as f64), width as f64, color);
                }
            }
        }
        for (x, y, strength) in ink {
            self.blend(x, y, color, strength);
        }
    }

    /// Shrink to half size, which smooths every edge.
    pub fn half(&self) -> Canvas {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let (above, below) = (
                &self.pixels[2 * y * self.width..],
                &self.pixels[(2 * y + 1) * self.width..],
            );
            for x in 0..width {
                let four = [
                    above[2 * x],
                    above[2 * x + 1],
                    below[2 * x],
                    below[2 * x + 1],
                ];
                pixels.push(
                    [0, 1, 2].map(|c| {
                        ((four.iter().map(|p| u16::from(p[c])).sum::<u16>() + 2) / 4) as u8
                    }),
                );
            }
        }
        Canvas {
            width,
            height,
            pixels,
        }
    }
}
