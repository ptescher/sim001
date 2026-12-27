//! Thin things far away: the towers' legs, decks and cables of a bridge 15 km off are narrower than
//! a pixel, and as boxes they would flicker in and out between the pixels' centres.
//!
//! A strut is a flat ribbon that turns to face the camera and is never drawn narrower than
//! [`MIN_PIXELS`] (`ribbon.wesl`), so whatever the lens, the picture's size or the distance, it is
//! an unbroken line. What is much thinner than that, a cable, is see-through instead, in proportion
//! to how much of the ribbon it fills, down to a least `trace`: a line of full colour a pixel wide
//! would look ten times as thick as the cable is.
//!
//! The ray tracer takes only standard materials, so there a strut is a prism ([`Strut::prism`]) as
//! wide as a pixel is at a middling zoom.

use super::Soup;
use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

/// The narrowest a ribbon is drawn (`ribbon.wesl` has the same).
pub const MIN_PIXELS: f32 = 1.1;
/// The ray tracer's prisms are at least this wide, as an angle (rad).
const MIN_ANGLE: f32 = 0.0008;

/// A straight piece of a structure, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strut {
    pub a: Vec3,
    pub b: Vec3,
    /// Half its width at each end (m).
    pub half: [f32; 2],
    /// Its colour in the palette.
    pub uv: [f32; 2],
    /// 0: solid. Else it is see-through when it is thinner than its ribbon, but never less visible
    /// than this.
    pub trace: f32,
    /// Its colour has the haze in it already: no fog over it.
    pub hazed: bool,
}

impl Strut {
    /// Towards home, level.
    fn facing(&self) -> Vec3 {
        let m = -(self.a + self.b);
        Vec3::new(m.x, 0.0, m.z).normalize_or(Vec3::Y)
    }

    /// The strut as a solid of four sides. One that is only just visible, a hanger, is left out: many
    /// of them side by side, each as wide as a pixel, would be a wall.
    pub fn prism(&self, soup: &mut Soup) {
        if self.trace > 0.0 && self.trace < 0.1 {
            return;
        }
        // A cable is thinner than a pixel, a dotted line rather than a thick one.
        let least = MIN_ANGLE * if self.trace > 0.0 { 0.5 } else { 1.0 };
        let axis = (self.b - self.a).normalize_or(Vec3::Y);
        let side = axis.cross(self.facing()).normalize_or(Vec3::Y);
        let up = side.cross(axis);
        let ring = |p: Vec3, half: f32| {
            let h = half.max(0.5 * least * p.length());
            [side + up, up - side, -side - up, side - up].map(|d| p + d * h)
        };
        let (p, q) = (ring(self.a, self.half[0]), ring(self.b, self.half[1]));
        for k in 0..4 {
            let j = (k + 1) % 4;
            soup.face(&[p[j], p[k], q[k], q[j]], self.uv);
        }
    }
}

/// How ribbons are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Solid,
    /// Some of them are.
    SeeThrough,
    /// With the see-through ones, which are drawn after the atmosphere's haze, and without fog.
    Hazed,
}

impl Strut {
    fn look(&self) -> Look {
        match self.trace > 0.0 {
            _ if self.hazed => Look::Hazed,
            true => Look::SeeThrough,
            false => Look::Solid,
        }
    }
}

/// The struts as ribbons.
pub fn meshes(struts: &[Strut]) -> Vec<(Look, Mesh)> {
    [Look::Solid, Look::SeeThrough, Look::Hazed]
        .into_iter()
        .filter_map(|look| {
            let alike: Vec<&Strut> = struts.iter().filter(|s| s.look() == look).collect();
            (!alike.is_empty()).then(|| (look, mesh(&alike)))
        })
        .collect()
}

/// Each strut's four corners all lie on its axis; the vertex shader moves them out to the sides by
/// the half-width in the second UV, whose sign says which. The colour carries the axis.
fn mesh(struts: &[&Strut]) -> Mesh {
    let n = struts.len() * 4;
    let (mut pos, mut normal, mut uv) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    let (mut width, mut axis, mut idx) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n * 2));
    for s in struts {
        let base = pos.len() as u32;
        let d = (s.b - s.a).normalize_or(Vec3::Y);
        for (p, half) in [(s.a, -s.half[0]), (s.a, s.half[0]), (s.b, s.half[1]), (s.b, -s.half[1])] {
            pos.push(p.to_array());
            // Lit from above: a ribbon stands for sides that face all ways, some of them in the sun.
            normal.push([0.0, 1.0, 0.0f32]);
            uv.push(s.uv);
            width.push([half, s.trace]);
            axis.push([d.x, d.y, d.z, 1.0]);
        }
        idx.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, width)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, axis)
        .with_inserted_indices(Indices::U32(idx))
}

pub type RibbonMaterial = ExtendedMaterial<StandardMaterial, Ribbon>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Ribbon {}

const SHADER: &str = "embedded://visualization_engine/farland/ribbon.wesl";

impl MaterialExtension for Ribbon {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub fn ribbon_plugin(app: &mut App) {
    embedded_asset!(app, "ribbon.wesl");
    app.add_plugins(MaterialPlugin::<RibbonMaterial>::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_has_the_same_least_width() {
        assert!(include_str!("ribbon.wesl").contains(&format!("const MIN_PIXELS: f32 = {MIN_PIXELS:?};")));
    }

    #[test]
    fn a_far_strut_of_the_ray_tracer_is_as_wide_as_a_pixel() {
        let far = Vec3::new(-14_000.0, 0.0, 6000.0);
        let s = Strut { a: far, b: far + Vec3::Y * 200.0, half: [0.5; 2], uv: [0.0; 2], trace: 0.0, hazed: false };
        let mut soup = Soup::default();
        s.prism(&mut soup);
        let p: Vec<Vec3> = soup.pos.iter().map(|p| Vec3::from(*p)).collect();
        let across = p.iter().map(|q| (*q - p[0]).with_y(0.0).length()).fold(0.0, f32::max);
        assert!((12.0..24.0).contains(&across), "{across} m");
        // Its sides face outwards.
        for (q, n) in p.iter().zip(&soup.normal) {
            assert!((*q - s.a).with_y(0.0).dot(Vec3::from(*n)) > 0.0);
        }
    }

    /// A bridge has a hanger every 15 m: as solid as a pixel each, they would close the whole space
    /// under the cable for the ray tracer.
    #[test]
    fn the_ray_tracer_gets_no_hangers() {
        let strut =
            |trace| Strut { a: Vec3::X * 1e4, b: Vec3::X * 2e4, half: [0.1; 2], uv: [0.0; 2], trace, hazed: false };
        let faces = |trace| {
            let mut soup = Soup::default();
            strut(trace).prism(&mut soup);
            soup.pos.len() / 4
        };
        assert_eq!([0.0, 0.4, 0.03].map(faces), [4, 4, 0]);
    }

    #[test]
    fn what_has_the_haze_in_its_colour_is_drawn_apart() {
        let strut = |trace, hazed| Strut { a: Vec3::X, b: Vec3::Y, half: [1.0; 2], uv: [0.0; 2], trace, hazed };
        let looks = |s: &[Strut]| meshes(s).iter().map(|m| (m.0, m.1.count_vertices())).collect::<Vec<_>>();
        assert_eq!(
            looks(&[strut(0.0, true), strut(0.4, true), strut(0.4, false)]),
            [(Look::SeeThrough, 4), (Look::Hazed, 8)]
        );
    }
}
