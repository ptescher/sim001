//! Shapes for things a few millimetres across, seen close up: turned parts, bent rods and
//! straps, plates and blocks, added to one mesh.
//!
//! They are built in millimetres and scaled to metres at the end: `GeoBuilder` leaves out
//! triangles too small to have a normal, which in metres would be most of these.

use crate::mesh_util::GeoBuilder;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// How square a rod's section is, as in `mesh_util::loft_n`.
const ROD_EXPONENT: f32 = 3.0;

#[derive(Default)]
pub struct SmallParts(GeoBuilder);

impl SmallParts {
    /// The mesh, in metres.
    pub fn build(self) -> Mesh {
        self.0.build().scaled_by(Vec3::splat(0.001))
    }

    /// The mesh (in metres) of what `add` puts in it.
    pub fn one(add: impl FnOnce(&mut Self)) -> Mesh {
        let mut parts = Self::default();
        add(&mut parts);
        parts.build()
    }

    /// A part turned about `at`'s Y axis: `profile` is (radius, height), counter-clockwise (up the
    /// outside, in over the top, down the inside). Corners sharper than 45 degrees stay sharp.
    pub fn turned(&mut self, at: Transform, segments: usize, profile: &[(f32, f32)]) {
        let along: Vec<Vec2> =
            profile.windows(2).map(|w| Vec2::new(w[1].0 - w[0].0, w[1].1 - w[0].1).normalize_or_zero()).collect();
        let mut below: Vec<u32> = Vec::new();
        for (i, w) in profile.windows(2).enumerate() {
            if i == 0 || along[i].dot(along[i - 1]) < 0.7 {
                below = self.ring(at, segments, w[0]);
            }
            let above = self.ring(at, segments, w[1]);
            for j in 0..segments {
                let (s, c) = ((j as f32 + 0.5) / segments as f32 * TAU).sin_cos();
                let out = Vec3::new(along[i].y * c, -along[i].x, along[i].y * s);
                self.0.quad(below[j], below[j + 1], above[j + 1], above[j], at.rotation * out);
            }
            below = above;
        }
    }

    fn ring(&mut self, at: Transform, segments: usize, (r, y): (f32, f32)) -> Vec<u32> {
        (0..=segments)
            .map(|j| {
                let u = j as f32 / segments as f32;
                let (s, c) = (u * TAU).sin_cos();
                self.0.vert(at * Vec3::new(r * c, y, r * s), Vec2::new(u, y))
            })
            .collect()
    }

    /// A solid cylinder standing on `at`.
    pub fn cylinder(&mut self, at: Transform, segments: usize, radius: f32, height: f32) {
        self.turned(at, segments, &[(0.0, 0.0), (radius, 0.0), (radius, height), (0.0, height)]);
    }

    /// A rod or strap along a smooth curve through `points`. Its section is a rounded rectangle:
    /// `half.x` is half its width across `up`, `half.y` half its thickness along it.
    pub fn rod(&mut self, points: &[Vec3], half: Vec2, up: Vec3) {
        let path = smooth(points, 8);
        let segments = 10;
        let mut rings: Vec<Vec<u32>> = Vec::new();
        for (i, &p) in path.iter().enumerate() {
            let t = (path[(i + 1).min(path.len() - 1)] - path[i.saturating_sub(1)]).normalize_or(Vec3::Z);
            let side = t.cross(up).normalize_or(t.any_orthonormal_vector());
            let over = side.cross(t);
            let ring = (0..=segments).map(|j| {
                let u = j as f32 / segments as f32;
                let (s, c) = (u * TAU).sin_cos();
                let round = |v: f32| v.signum() * v.abs().powf(2.0 / ROD_EXPONENT);
                self.0.vert(
                    p + side * half.x * round(c) + over * half.y * round(s),
                    Vec2::new(u, i as f32 / (path.len() - 1) as f32),
                )
            });
            rings.push(ring.collect());
        }
        for (i, w) in rings.windows(2).enumerate() {
            let middle = 0.5 * (path[i] + path[i + 1]);
            for j in 0..segments {
                let out = 0.5 * (self.0.pos[w[0][j] as usize] + self.0.pos[w[1][j + 1] as usize]) - middle;
                self.0.quad(w[0][j], w[0][j + 1], w[1][j + 1], w[1][j], out);
            }
        }
        let last = path.len() - 1;
        for (ring, out) in [(&rings[0], path[0] - path[1]), (&rings[last], path[last] - path[last - 1])] {
            let edge: Vec<Vec3> = ring.iter().map(|&v| self.0.pos[v as usize]).collect();
            self.face(&edge, out);
        }
    }

    /// A plate standing on `at`: `outline` is (x, z), convex, `height` thick.
    pub fn plate(&mut self, at: Transform, outline: &[Vec2], height: f32) {
        let edge = |y: f32| -> Vec<Vec3> { outline.iter().map(|p| at * Vec3::new(p.x, y, p.y)).collect() };
        let (low, high) = (edge(0.0), edge(height));
        self.face(&low, at.rotation * Vec3::NEG_Y);
        self.face(&high, at.rotation * Vec3::Y);
        let middle = at * Vec3::new(0.0, 0.5 * height, 0.0);
        for i in 0..outline.len() {
            let j = (i + 1) % outline.len();
            let side = [low[i], low[j], high[j], high[i]];
            self.face(&side, side.iter().sum::<Vec3>() / 4.0 - middle);
        }
    }

    /// A block centred on `at`, each face with the whole texture on it.
    pub fn block(&mut self, at: Transform, size: Vec3) {
        let h = 0.5 * size;
        for (n, u, v) in [(Vec3::X, Vec3::Z, Vec3::Y), (Vec3::Y, Vec3::Z, Vec3::X), (Vec3::Z, Vec3::X, Vec3::Y)] {
            for n in [n, -n] {
                let corner = |a: f32, b: f32| at * ((n + u * a + v * b) * h);
                let ids = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(a, b)| self.0.vert(corner(a, b), Vec2::new(0.5 + 0.5 * a, 0.5 - 0.5 * b)));
                self.0.quad(ids[0], ids[1], ids[2], ids[3], at.rotation * n);
            }
        }
    }

    /// A flat convex face.
    fn face(&mut self, edge: &[Vec3], out: Vec3) {
        let ids: Vec<u32> = edge.iter().map(|&p| self.0.vert(p, Vec2::new(p.x, p.z) * 0.1)).collect();
        for i in 1..ids.len() - 1 {
            self.0.tri(ids[0], ids[i], ids[i + 1], out);
        }
    }
}

/// A Catmull-Rom curve through `points`, `steps` pieces between each two.
fn smooth(points: &[Vec3], steps: usize) -> Vec<Vec3> {
    let n = points.len();
    assert!(n >= 2, "a rod has two ends");
    if n == 2 {
        return points.to_vec();
    }
    let mut path = Vec::with_capacity((n - 1) * steps + 1);
    for i in 0..n - 1 {
        let (b, c) = (points[i], points[i + 1]);
        let a = if i == 0 { 2.0 * b - c } else { points[i - 1] };
        let d = if i + 2 < n { points[i + 2] } else { 2.0 * c - b };
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            path.push(
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t),
            );
        }
    }
    path.push(points[n - 1]);
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prop::tests::points;

    /// Parts a fraction of a millimetre across keep all their triangles, and come out in metres.
    #[test]
    fn a_tiny_part_is_whole_and_in_metres() {
        let m = SmallParts::one(|s| s.cylinder(Transform::IDENTITY, 12, 0.3, 0.2));
        assert_eq!(m.indices().unwrap().len() / 3, 4 * 12, "two triangles a side, one an end, a segment");
        let widest = points(&m).iter().map(|p| p.x).fold(0.0, f32::max);
        assert!((widest - 0.0003).abs() < 1e-6, "{widest} m");
    }

    #[test]
    fn a_rod_goes_through_its_points() {
        let through = [Vec3::ZERO, Vec3::new(3.0, 2.0, 0.0), Vec3::new(6.0, 0.0, 1.0)];
        let path = smooth(&through, 8);
        for p in through {
            assert!(path.iter().any(|q| q.distance(p) < 1e-4), "misses {p}");
        }
    }
}
