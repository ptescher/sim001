//! Lines and shapes cut to the part of the window that shows, before GPUI gets them.
//!
//! Under a camera near the ground, a ring or a route can reach thousands of pixels past the window.
//! GPUI sorts the whole of a path into small cells, seen or not, so what does not show costs as
//! much as what does.

type P = (f32, f32);

/// A rectangle: its left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);

impl Rect {
    /// The rectangle with `by` more on each side.
    pub fn grown(self, by: f32) -> Rect {
        Rect(self.0 - by, self.1 - by, self.2 + by, self.3 + by)
    }

    fn holds(self, p: P) -> bool {
        p.0 >= self.0 && p.0 <= self.2 && p.1 >= self.1 && p.1 <= self.3
    }
}

fn along(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The part of the line from `a` to `b` in `r`, as shares of its length (Liang and Barsky).
fn inside(a: P, b: P, r: Rect) -> Option<(f32, f32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for (d, room) in [(-dx, a.0 - r.0), (dx, r.2 - a.0), (-dy, a.1 - r.1), (dy, r.3 - a.1)] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            from = from.max(room / d);
        } else {
            to = to.min(room / d);
        }
    }
    (from <= to).then_some((from, to))
}

/// The pieces of the line through `pts` that are in `r`.
pub fn line(pts: &[P], r: Rect) -> Vec<Vec<P>> {
    if pts.iter().all(|&p| r.holds(p)) {
        return vec![pts.to_vec()];
    }
    let mut pieces: Vec<Vec<P>> = vec![];
    // The last piece goes on into the next segment.
    let mut open = false;
    for s in pts.windows(2) {
        let Some((from, to)) = inside(s[0], s[1], r) else {
            open = false;
            continue;
        };
        if !open || from > 0.0 {
            pieces.push(vec![along(s[0], s[1], from)]);
        }
        pieces.last_mut().expect("a piece was begun").push(along(s[0], s[1], to));
        open = to >= 1.0;
    }
    pieces
}

/// The dashes of the line through `pts` that are in `r`: `dash` long, `gap` apart, counted from
/// the start of the line, seen or not, so that they stay where they are as the window moves over
/// them.
pub fn dashes(pts: &[P], dash: f32, gap: f32, r: Rect) -> Vec<Vec<P>> {
    let period = dash + gap;
    let mut pieces: Vec<Vec<P>> = vec![];
    let mut start = 0.0;
    // The dash that reached the end of the last segment goes on round the corner.
    let mut open = None;
    for s in pts.windows(2) {
        let length = (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1);
        if length == 0.0 {
            continue;
        }
        let end = start + length;
        let was_open = open.take();
        if let Some((from, to)) = inside(s[0], s[1], r) {
            let (from, to) = (start + from * length, start + to * length);
            let mut k = (from / period).floor();
            while k * period < to {
                let (a, b) = ((k * period).max(start), (k * period + dash).min(end));
                if b > a && b >= from {
                    if a > start || was_open != Some(k) {
                        pieces.push(vec![along(s[0], s[1], (a - start) / length)]);
                    }
                    pieces.last_mut().expect("a dash was begun").push(along(s[0], s[1], (b - start) / length));
                    if b == end {
                        open = Some(k);
                    }
                }
                k += 1.0;
            }
        }
        start = end;
    }
    pieces
}

/// The part of the shape round `pts` that is in `r` (Sutherland and Hodgman). Where the shape
/// leaves the rectangle and comes back, its edge runs along the rectangle's.
pub fn shape(pts: &[P], r: Rect) -> Vec<P> {
    let mut out = pts.to_vec();
    if out.iter().all(|&p| r.holds(p)) {
        return out;
    }
    // How far inside each side of the rectangle a point is.
    let sides: [fn(P, Rect) -> f32; 4] = [|p, r| p.0 - r.0, |p, r| r.2 - p.0, |p, r| p.1 - r.1, |p, r| r.3 - p.1];
    for side in sides {
        let whole = std::mem::take(&mut out);
        let Some(&last) = whole.last() else { break };
        let mut before = last;
        for p in whole {
            let (was, is) = (side(before, r), side(p, r));
            if (was < 0.0) != (is < 0.0) {
                out.push(along(before, p, was / (was - is)));
            }
            if is >= 0.0 {
                out.push(p);
            }
            before = p;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect(0.0, 0.0, 100.0, 50.0);

    fn area(pts: &[P]) -> f32 {
        let next = pts.iter().cycle().skip(1);
        (pts.iter().zip(next).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>() * 0.5).abs()
    }

    #[test]
    fn what_shows_whole_is_left_as_it_is() {
        let pts = [(10.0, 10.0), (90.0, 10.0), (50.0, 40.0)];
        assert_eq!(line(&pts, R), vec![pts.to_vec()]);
        assert_eq!(shape(&pts, R), pts.to_vec());
    }

    #[test]
    fn what_does_not_show_is_gone() {
        let pts = [(200.0, 10.0), (300.0, 10.0), (250.0, 40.0)];
        assert!(line(&pts, R).is_empty());
        assert!(dashes(&pts, 3.0, 2.0, R).is_empty());
        assert!(shape(&pts, R).is_empty());
    }

    #[test]
    fn a_line_that_leaves_and_comes_back_is_two_pieces() {
        let pieces = line(&[(50.0, 10.0), (150.0, 10.0), (150.0, 40.0), (50.0, 40.0)], R);
        assert_eq!(pieces, vec![vec![(50.0, 10.0), (100.0, 10.0)], vec![(100.0, 40.0), (50.0, 40.0)]]);
    }

    #[test]
    fn a_line_right_across_keeps_the_middle() {
        assert_eq!(line(&[(-1000.0, 25.0), (1000.0, 25.0)], R), vec![vec![(0.0, 25.0), (100.0, 25.0)]]);
    }

    #[test]
    fn a_shape_is_cut_to_the_part_that_shows() {
        assert_eq!(area(&shape(&[(50.0, 25.0), (500.0, 25.0), (500.0, 500.0), (50.0, 500.0)], R)), 50.0 * 25.0);
        // One that covers the rectangle is the rectangle.
        assert_eq!(area(&shape(&[(-900.0, -900.0), (900.0, -900.0), (900.0, 900.0), (-900.0, 900.0)], R)), 5000.0);
    }

    #[test]
    fn dashes_stay_where_they_are_when_the_window_moves() {
        let pts = [(-1000.0, 25.0), (1000.0, 25.0)];
        let all = dashes(&pts, 6.0, 4.0, Rect(-2000.0, 0.0, 2000.0, 50.0));
        assert_eq!(all.len(), 200);
        let seen = dashes(&pts, 6.0, 4.0, R);
        assert!((10..=12).contains(&seen.len()), "only those in the window: {}", seen.len());
        for d in &seen {
            assert!(all.iter().any(|a| (a[0].0 - d[0].0).abs() < 0.01 && (a[1].0 - d[1].0).abs() < 0.01), "{d:?}");
        }
    }

    #[test]
    fn a_dash_goes_round_a_corner_in_one_piece() {
        let d = dashes(&[(10.0, 10.0), (14.0, 10.0), (14.0, 30.0)], 6.0, 4.0, R);
        assert_eq!(d[0], vec![(10.0, 10.0), (14.0, 10.0), (14.0, 12.0)]);
        assert_eq!(d[1], vec![(14.0, 16.0), (14.0, 22.0)]);
    }
}
