//! Immediate-mode drawing on a canvas: lines, shapes and text (after the console's).

use crate::clip::{self, Rect};
use crate::theme::FONT;
use gpui::{
    App, Bounds, Hsla, PathBuilder, Pixels, Point, SharedString, TextAlign, TextRun, Window, font, point, px, quad,
    transparent_black,
};

pub fn pt(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

pub fn f(p: Pixels) -> f32 {
    f32::from(p)
}

/// Plain f32 view of a bounds: (x, y, w, h).
pub fn rect(b: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (f(b.origin.x), f(b.origin.y), f(b.size.width), f(b.size.height))
}

/// The part of the window that is drawn on now, with room for the edge of a line `width` wide.
fn seen(window: &Window, width: f32) -> Rect {
    let (x, y, w, h) = rect(window.content_mask().bounds);
    Rect(x, y, x + w, y + h).grown(width + 2.0)
}

/// Paints the lines, all of one path.
fn stroke(window: &mut Window, lines: Vec<Vec<(f32, f32)>>, width: f32, color: Hsla) {
    if lines.is_empty() {
        return;
    }
    let mut b = PathBuilder::stroke(px(width));
    for l in lines {
        b.move_to(pt(l[0].0, l[0].1));
        for p in &l[1..] {
            b.line_to(pt(p.0, p.1));
        }
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

pub fn polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, color: Hsla) {
    if pts.len() < 2 {
        return;
    }
    let lines = clip::line(pts, seen(window, width));
    stroke(window, lines, width, color);
}

pub fn dashed(window: &mut Window, pts: &[(f32, f32)], width: f32, dash: f32, color: Hsla) {
    let lines = clip::dashes(pts, dash, dash * 0.8, seen(window, width));
    stroke(window, lines, width, color);
}

pub fn fill_poly(window: &mut Window, pts: &[(f32, f32)], color: Hsla) {
    fill_polys(window, [pts], color);
}

/// Fills `shapes`, all drawn the same way round, as one: with no seam where two of them meet.
pub fn fill_polys<'a>(window: &mut Window, shapes: impl IntoIterator<Item = &'a [(f32, f32)]>, color: Hsla) {
    let seen = seen(window, 0.0);
    let mut b = PathBuilder::fill();
    let mut any = false;
    for pts in shapes {
        let pts = clip::shape(pts, seen);
        if pts.len() < 3 {
            continue;
        }
        any = true;
        b.move_to(pt(pts[0].0, pts[0].1));
        for p in &pts[1..] {
            b.line_to(pt(p.0, p.1));
        }
        b.close();
    }
    if any && let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn circle_pts(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    let n = ((r * 0.8) as usize).clamp(16, 96);
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

pub fn circle(window: &mut Window, cx: f32, cy: f32, r: f32, width: f32, color: Hsla) {
    polyline(window, &circle_pts(cx, cy, r), width, color);
}

pub fn fill_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    fill_poly(window, &circle_pts(cx, cy, r), color);
}

pub fn fill_rect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
    window.paint_quad(quad(
        Bounds { origin: pt(x, y), size: gpui::size(px(w), px(h)) },
        px(0.0),
        color,
        px(0.0),
        transparent_black(),
        Default::default(),
    ));
}

pub fn stroke_rect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, width: f32, color: Hsla) {
    polyline(window, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)], width, color);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
}

/// One line of text with its vertical centre at `y`.
#[allow(clippy::too_many_arguments)]
pub fn text(window: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, size: f32, color: Hsla, align: Align) {
    if s.is_empty() {
        return;
    }
    let s: SharedString = s.to_string().into();
    let run =
        TextRun { len: s.len(), font: font(FONT), color, background_color: None, underline: None, strikethrough: None };
    let shaped = window.text_system().shape_line(s, px(size), &[run], None);
    let w = f(shaped.width);
    let x0 = if align == Align::Center { x - w * 0.5 } else { x };
    let lh = size * 1.25;
    let _ = shaped.paint(pt(x0, y - lh * 0.5), px(lh), TextAlign::Left, None, window, cx);
}
