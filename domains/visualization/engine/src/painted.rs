//! A mesh of flat faces, each in its own colour (`Mesh::ATTRIBUTE_COLOR`), so that a whole town or
//! a marina is a few materials. (The ray tracer does not read the colours of vertices: there the
//! faces are their material's colour.)

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

pub type Rgb = [f32; 3];

#[derive(Default)]
pub struct Painted {
    pub pos: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    tangent: Vec<[f32; 4]>,
    pub colour: Vec<[f32; 4]>,
    pub idx: Vec<u32>,
}

impl Painted {
    /// A flat face through `p`, counter-clockwise as seen from its front. Its texture's u goes from the
    /// first point to the second.
    pub fn face(&mut self, p: &[Vec3], uv: &[Vec2], colour: Rgb) {
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        let along = (p[1] - p[0]).normalize_or(Vec3::X);
        let first = self.pos.len() as u32;
        for (p, uv) in p.iter().zip(uv) {
            self.pos.push(p.to_array());
            self.normal.push(normal.to_array());
            self.uv.push(uv.to_array());
            self.tangent.push([along.x, along.y, along.z, 1.0]);
            self.colour.push([colour[0], colour[1], colour[2], 1.0]);
        }
        for k in 1..p.len() as u32 - 1 {
            self.idx.extend([first, first + k, first + k + 1]);
        }
    }

    /// A face with no texture on it.
    pub fn plain(&mut self, p: &[Vec3], colour: Rgb) {
        self.face(p, &[Vec2::ZERO; 8][..p.len()], colour);
    }

    /// A box of `size` round `centre` in the frame `at`, without its underside.
    pub fn block(&mut self, at: &Transform, centre: Vec3, size: Vec3, colour: Rgb) {
        let h = size / 2.0;
        let square = Vec4::new(-h.x, h.x, -h.z, h.z);
        self.taper(at, centre - Vec3::Y * h.y, [square, square], size.y, colour);
    }

    /// A box whose top is not as wide as its foot: `sides` are the least and most x and z of its foot
    /// and of its top, from `foot`, and it is `high`. Without its underside.
    pub fn taper(&mut self, at: &Transform, foot: Vec3, sides: [Vec4; 2], high: f32, colour: Rgb) {
        let p = |x: usize, top: usize, z: usize| {
            let s = sides[top].to_array();
            at.transform_point(foot + Vec3::new(s[x], top as f32 * high, s[2 + z]))
        };
        self.plain(&[p(0, 1, 1), p(1, 1, 1), p(1, 1, 0), p(0, 1, 0)], colour);
        self.plain(&[p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)], colour);
        self.plain(&[p(1, 0, 0), p(0, 0, 0), p(0, 1, 0), p(1, 1, 0)], colour);
        self.plain(&[p(1, 0, 1), p(1, 0, 0), p(1, 1, 0), p(1, 1, 1)], colour);
        self.plain(&[p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)], colour);
    }

    /// An upright post of six sides, with its top.
    pub fn post(&mut self, foot: Vec3, height: f32, radius: f32, colour: Rgb) {
        let ring = |k: usize, y: f32| {
            let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
            foot + Vec3::new(radius * s, y, radius * c)
        };
        for k in 0..6 {
            self.plain(&[ring(k, 0.0), ring(k + 1, 0.0), ring(k + 1, height), ring(k, height)], colour);
        }
        self.plain(&std::array::from_fn::<_, 6, _>(|k| ring(k, height)), colour);
    }

    pub fn build(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangent)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colour)
            .with_inserted_indices(Indices::U32(self.idx))
    }

    /// Spawns it in square tiles `side` metres wide.
    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mat: &Handle<StandardMaterial>,
        side: f32,
        name: &'static str,
    ) {
        if self.idx.is_empty() {
            return;
        }
        for tile in crate::mesh_util::tiles(self.build(), side) {
            commands.spawn((crate::model::rt(meshes.add(tile), mat.clone(), Transform::IDENTITY), Name::new(name)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocks_faces_look_outwards() {
        let mut p = Painted::default();
        let at = Transform::from_xyz(5.0, 1.0, 2.0).with_rotation(Quat::from_rotation_y(0.7));
        p.block(&at, Vec3::Y, Vec3::new(2.0, 1.0, 3.0), [1.0; 3]);
        p.post(Vec3::new(5.0, 2.0, 2.0), 1.0, 0.2, [1.0; 3]);
        let middle = Vec3::new(5.0, 2.0, 2.0);
        for (pos, n) in p.pos.iter().zip(&p.normal) {
            assert!((Vec3::from(*pos) - middle).dot(Vec3::from(*n)) >= -1e-4, "{pos:?} {n:?}");
        }
    }
}
