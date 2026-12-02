//! The ski area's runs (`visualization_world::runs`), dressed by season. In winter each is groomed
//! in corduroy, pass by pass along its line, a little brighter than the snow in the trees (painted
//! into the ground, [`paint_winter`]), with red marker poles along its edges; two are floodlit for
//! night skiing, a tall pole every [`POLE_EVERY`] metres along one edge carrying two lamps turned
//! down onto the run, and their light lies in warm-white pools on the snow (baked into the
//! ground's glow, [`glow_lamps`]: no real lights), so that from the town at dusk the lit runs are
//! ribbons of light climbing the dark mountain. A snowcat grooms one of them, back and forth, its
//! headlights on ([`move_snowcat`]). In summer a run is a meadow strip through the forest, its
//! grass rougher and paler than a mown field, with bare earth showing where it was graded
//! ([`paint_summer`]).

use super::{PASS, Parts, RIB, colour, mix, smoothstep, snowcat_parts};
use crate::glow::Lamp;
use crate::model::rt;
use crate::terrain::{self, fbm, gradient_noise};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::TAU;
use visualization_world::runs::{self, Run};

/// A floodlight pole about this often along a lit run (m), this tall.
pub const POLE_EVERY: f32 = 32.0;
pub const POLE_HEIGHT: f32 = 14.0;
/// The floodlights' light: a warm white, whiter than the town's orange street lamps.
pub const FLOOD_LIGHT: [f32; 3] = [1.0, 0.72, 0.45];
/// How far a floodlight's light reaches on the snow (m), and how bright it is under it (a street
/// lamp's is 1): dim enough that the brightest of its pool, on groomed snow, stays well short of
/// white at blue hour's exposure ([`FLOOD_PEAK`]).
const FLOOD_REACH: f32 = 36.0;
const FLOOD_POWER: f32 = 0.38;
/// A pool's middle lies this share of the way from its pole across to the run's middle: the light
/// is brightest on the pole's side and falls off toward the far edge.
const FLOOD_AIM: f32 = 0.3;
/// The brightest a floodlit run may come out in the picture (1 is white).
pub const FLOOD_PEAK: f32 = 0.85;

/// The snowcat grooms the run at this speed (m/s), this far right of its middle.
pub const SNOWCAT_SPEED: f32 = 2.8;
const SNOWCAT_LANE: f32 = 7.0;
/// The run the snowcat grooms: the valley run, which is not floodlit, so its headlights show.
const GROOMED: usize = 2;

/// How much of (x, z) is run and which run, if any: its groomed snow out to a little inside the
/// forest's edge.
fn cover(x: f32, z: f32) -> Option<(runs::On, f32)> {
    let o = runs::on(x, z)?;
    let c = cover_of(&o);
    (c > 0.0).then_some((o, c))
}

/// How much of the point `o` on a run is groomed.
fn cover_of(o: &runs::On) -> f32 {
    1.0 - smoothstep(o.edge - 2.5, o.edge - 0.5, o.across.abs())
}

/// Where `p` is across the snowcat's line on the run `o` (m): the driver keeps to a line along the
/// run, give or take. Its signed distance from the run's middle line (smooth round the outside of
/// each bend of it, where the nearest point of the line is a corner, unlike `o.across`).
fn line(o: &runs::On, p: Vec2) -> f32 {
    let across = runs::runs().map_or(o.across, |r| {
        let l = &r.runs[o.run].line;
        let k = (o.along / runs::STEP) as i32;
        let (mut best, mut side) = (f32::MAX, 1.0);
        for i in (k - 10).max(0)..=(k + 10).min(l.len() as i32 - 2) {
            let (a, b) = (l[i as usize], l[i as usize + 1]);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(a + ab * t);
            if d < best {
                best = d;
                side = if ab.perp_dot(p - a) >= 0.0 { 1.0 } else { -1.0 };
            }
        }
        if best == f32::MAX { o.across } else { side * best }
    });
    across + 0.6 * gradient_noise(o.along / 110.0, 3.0 + o.run as f32 * 7.3)
}

/// The groomed snow of the runs at (x, z), if (x, z) is near one: how much of it is groomed (0 to
/// 1), and where it is across the snowcat's line (m), along which the tiller's ribs run.
pub fn groom(x: f32, z: f32) -> Option<(f32, f32)> {
    let o = runs::on(x, z)?;
    Some((cover_of(&o), line(&o, Vec2::new(x, z))))
}

/// The snow on the runs, given the snow `c` the ground has at (x, z): groomed in passes along each
/// run, each pass ribbed across and a little different from the next, a shaded seam where two
/// meet, brighter than the loose snow in the trees.
pub fn paint_winter(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let Some((o, cover)) = cover(x, z) else { return c };
    let uu = line(&o, Vec2::new(x, z)) + PASS * 0.5;
    let pass = (uu / PASS).floor();
    let at = uu / PASS - pass;
    let tone = 0.96 + 0.07 * terrain::hash_pub(pass as i32 + 31 * o.run as i32, 11);
    let seam = 1.0 - smoothstep(0.0, 0.12, at.min(1.0 - at));
    let rib = 0.5 + 0.5 * (TAU * uu / RIB).cos();
    let k = tone * (0.975 + 0.03 * rib) * (1.0 - 0.10 * seam) * (0.985 + 0.03 * fbm(x / 25.0, z / 25.0, 2));
    mix(c, [0.87 * k, 0.885 * k, 0.92 * k], cover)
}

/// A run in summer: a meadow strip through the forest, its grass longer, paler and yellower than
/// the trees' floor, in tussocks, with bare earth and stones showing in patches where it was
/// graded.
pub fn paint_summer(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let Some((_, cover)) = cover(x, z) else { return c };
    let tussock = 0.88 + 0.24 * fbm(x / 2.5, z / 2.5, 3);
    let dry = smoothstep(0.35, 0.7, fbm(x / 40.0 + 3.0, z / 40.0 - 8.0, 3));
    let grass = mix([0.075, 0.14, 0.03], [0.13, 0.15, 0.05], dry).map(|v| v * tussock);
    let bare = smoothstep(0.66, 0.78, fbm(x / 17.0 - 5.0, z / 17.0 + 2.0, 3));
    let earth = [0.15, 0.12, 0.085].map(|v| v * (0.85 + 0.3 * fbm(x / 0.7, z / 0.7, 2)));
    mix(c, mix(grass, earth, bare * 0.7), cover * 0.85)
}

/// A floodlight pole: its foot, and which way its lamps face (across the run, on the ground).
#[derive(Clone, Copy, Debug)]
pub struct Floodlight {
    pub foot: Vec3,
    pub toward: Vec2,
    /// The middle of the run, where its lamps are aimed.
    pub aim: Vec2,
}

/// The floodlights along the lit runs: a pole every [`POLE_EVERY`] metres just inside one edge,
/// the right going down where the run bends that way, the left where it bends the other, so that
/// they light it from the outside of its curves.
pub fn floodlights() -> Vec<Floodlight> {
    let Some(r) = runs::runs() else { return vec![] };
    let mut out = vec![];
    for (k, s) in slots() {
        let run = &r.runs[k];
        {
            let (p, d, _) = run.at(s);
            // On the outside of the bend, or the inside where another run or the town's piste
            // comes up to the outside: none standing out in another run.
            let first = outside(run, s);
            let place = [first, -first].into_iter().find_map(|side| {
                let toward = d.perp() * side;
                let foot = p + toward * (run.edge(k, s, side) - 1.2);
                let mine = runs::on(foot.x, foot.y).is_some_and(|o| o.run == k);
                (mine && visualization_world::village::piste(foot.x, foot.y) == 0.0).then_some((foot, toward))
            });
            let Some((foot, toward)) = place else { continue };
            let foot = Vec3::new(foot.x, terrain::ground_height(foot.x, foot.y), foot.y);
            out.push(Floodlight { foot, toward: -toward, aim: p });
        }
    }
    out
}

/// Where along the lit runs a floodlight lights the snow: (run, metres down it), about every
/// [`POLE_EVERY`] metres.
fn slots() -> Vec<(usize, f32)> {
    let Some(r) = runs::runs() else { return vec![] };
    let mut out = vec![];
    for (k, run) in r.runs.iter().enumerate().filter(|(_, run)| run.lit) {
        let n = ((run.length() - 30.0) / POLE_EVERY).floor().max(1.0) as usize;
        let step = (run.length() - 30.0) / n as f32;
        out.extend((0..=n).map(|i| (k, 15.0 + i as f32 * step)));
    }
    out
}

/// Which side of `run` is the outside of its bend `s` metres down it (1 on the right looking down,
/// -1 on the left): the side its line turns away from, over the next and last forty metres.
fn outside(run: &Run, s: f32) -> f32 {
    let (_, a, _) = run.at(s - 40.0);
    let (_, b, _) = run.at(s + 40.0);
    // Turning toward +perp (left in x-z) puts the outside on the other side.
    if a.perp_dot(b) > 0.0 { -1.0 } else { 1.0 }
}

/// The floodlights' light on the snow, for the ground's glow (`glow`): a warm-white pool in front
/// of each pole, brightest on its side of the run and between the poles darker, so that a lit run
/// is a chain of overlapping pools rather than an even band.
pub fn glow_lamps() -> Vec<Lamp> {
    floodlights()
        .iter()
        .map(|f| Lamp {
            at: f.foot.xz().lerp(f.aim, FLOOD_AIM),
            high: POLE_HEIGHT,
            power: FLOOD_POWER,
            reach: FLOOD_REACH,
            colour: FLOOD_LIGHT,
        })
        .collect()
}

/// Red marker poles along both edges of every run, about every fifty metres: (foot, on the right
/// going down).
pub fn markers() -> Vec<(Vec3, bool)> {
    let Some(r) = runs::runs() else { return vec![] };
    let mut out = vec![];
    for (k, run) in r.runs.iter().enumerate() {
        let n = (run.length() / 50.0).floor() as usize;
        for i in 1..n {
            let s = i as f32 * 50.0;
            for side in [-1.0f32, 1.0] {
                // The right-hand poles halfway between the left-hand ones.
                let s = if side > 0.0 { s + 25.0 } else { s };
                let (p, d, _) = run.at(s);
                let q = p + d.perp() * side * (run.edge(k, s, side) - 2.0);
                out.push((Vec3::new(q.x, terrain::ground_height(q.x, q.y), q.y), side > 0.0));
            }
        }
    }
    out
}

/// The snowcat grooming a run: up it and back down, again and again.
#[derive(Component)]
pub struct Snowcat;

/// Where the snowcat is `t` seconds in (its foot) and how it is turned: driving its run's length
/// up and back down at [`SNOWCAT_SPEED`], on the right of the run's middle the way it goes, square
/// to the slope along its way.
pub fn snowcat_at(t: f32) -> Option<(Vec3, Quat)> {
    let run = runs::runs()?.runs.get(GROOMED)?;
    let len = run.length() - 40.0;
    let m = (SNOWCAT_SPEED * t + 0.3 * len).rem_euclid(2.0 * len);
    let (s, up) = if m < len { (len - m + 20.0, true) } else { (m - len + 20.0, false) };
    let (p, d, _) = run.at(s);
    let way = if up { -d } else { d };
    // On the right of the middle the way it goes, crossing over as it turns at either end.
    let from_turn = m.min((m - len).abs()).min(2.0 * len - m);
    let at = p + way.perp() * -SNOWCAT_LANE * smoothstep(0.0, 25.0, from_turn);
    let h = terrain::ground_height(at.x, at.y);
    let ahead = at + way * 2.5;
    let pitch = ((terrain::ground_height(ahead.x, ahead.y)
        - terrain::ground_height(at.x - way.x * 2.5, at.y - way.y * 2.5))
        / 5.0)
        .atan();
    let turn = Quat::from_rotation_y(way.x.atan2(way.y)) * Quat::from_rotation_x(-pitch);
    Some((Vec3::new(at.x, h, at.y), turn))
}

/// Drives the snowcat on.
pub fn move_snowcat(time: Res<Time>, mut cats: Query<&mut Transform, With<Snowcat>>) {
    let Some((at, turn)) = snowcat_at(time.elapsed_secs()) else { return };
    for mut tr in &mut cats {
        tr.translation = at;
        tr.rotation = turn;
    }
}

/// The runs' poles and floodlights, and the snowcat grooming one, in winter.
pub fn spawn_runs(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    if runs::runs().is_none() || !crate::environment::winter() {
        return;
    }
    let red = colour(materials, [0.75, 0.05, 0.04], 0.6, 0.0);
    let orange = colour(materials, [1.0, 0.38, 0.02], 0.55, 0.0);
    let grey = colour(materials, [0.35, 0.36, 0.38], 0.5, 0.6);
    let dark = colour(materials, [0.03, 0.03, 0.035], 0.4, 0.2);
    let lamp = materials.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.88, 0.8),
        emissive: LinearRgba::rgb(FLOOD_LIGHT[0] * 400.0, FLOOD_LIGHT[1] * 400.0, FLOOD_LIGHT[2] * 400.0),
        ..default()
    });
    let tiled = |p: Parts, m: &Handle<StandardMaterial>, cmd: &mut Commands, meshes: &mut Assets<Mesh>| {
        crate::model::spawn_tiled(cmd, meshes, p.0.build(), m, NotShadowCaster);
    };

    // Marker poles: red, orange-topped on the right going down.
    let (mut poles, mut tops) = (Parts::default(), Parts::default());
    for (foot, right) in markers() {
        let h = if right { 1.55 } else { 1.9 };
        poles.bar(foot - Vec3::Y * 0.3, foot + Vec3::Y * h, 0.06);
        if right {
            tops.bar(foot + Vec3::Y * h, foot + Vec3::Y * 1.9, 0.065);
        }
    }
    tiled(poles, &red, commands, meshes);
    tiled(tops, &orange, commands, meshes);

    // The floodlights: a tall galvanised pole, a crossarm along the run, and two lamps on it turned
    // down toward the run's middle.
    let (mut masts, mut lamps) = (Parts::default(), Parts::default());
    for f in floodlights() {
        let toward = Vec3::new(f.toward.x, 0.0, f.toward.y);
        let along = Vec3::new(-f.toward.y, 0.0, f.toward.x);
        let top = f.foot + Vec3::Y * POLE_HEIGHT;
        masts.bar(f.foot - Vec3::Y * 0.4, top + Vec3::Y * 0.3, 0.28);
        masts.bar(top - along * 1.1, top + along * 1.1, 0.14);
        let face = Quat::from_rotation_arc(Vec3::Z, toward) * Quat::from_rotation_x(0.75);
        for s in [-0.85, 0.85] {
            lamps.cube(top + along * s + toward * 0.35 - Vec3::Y * 0.15, Vec3::new(0.8, 0.5, 0.3), face);
        }
    }
    tiled(masts, &grey, commands, meshes);
    tiled(lamps, &lamp, commands, meshes);

    // The snowcat, its headlights and the lamps on its roof on, one real light ahead of it on the
    // snow.
    let Some((at, turn)) = snowcat_at(0.0) else { return };
    let [body, black, steelwork, beacon] = snowcat_parts();
    let mut lights = Parts::default();
    for x in [-0.8, 0.8] {
        lights.cube(Vec3::new(x, 1.75, 1.72), Vec3::new(0.35, 0.22, 0.08), Quat::IDENTITY);
    }
    for x in [-0.9, -0.3, 0.3, 0.9] {
        lights.cube(Vec3::new(x, 3.38, 1.6), Vec3::new(0.28, 0.16, 0.1), Quat::IDENTITY);
    }
    let headlight = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.97, 0.9),
        emissive: LinearRgba::rgb(600.0, 560.0, 480.0),
        ..default()
    });
    let red_body = red.clone();
    commands
        .spawn((Snowcat, Transform::from_translation(at).with_rotation(turn), Visibility::default()))
        .with_children(|c| {
            for (p, m) in
                [(body, &red_body), (black, &dark), (steelwork, &grey), (beacon, &orange), (lights, &headlight)]
            {
                c.spawn((rt(meshes.add(p.0.build()), m.clone(), Transform::IDENTITY), NotShadowCaster));
            }
            c.spawn((
                SpotLight {
                    color: Color::srgb(1.0, 0.93, 0.8),
                    intensity: 600_000.0,
                    range: 60.0,
                    radius: 0.2,
                    shadow_maps_enabled: false,
                    inner_angle: 0.35,
                    outer_angle: 0.7,
                    ..default()
                },
                Transform::from_xyz(0.0, 3.0, 2.0).looking_to(Vec3::new(0.0, -0.35, 1.0), Vec3::Y),
            ));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::ground_height;

    fn lum(c: [f32; 3]) -> f32 {
        c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
    }

    fn all() -> &'static [Run] {
        &runs::runs().unwrap().runs
    }

    /// The runs are groomed in passes along them: the snow changes across a run, hardly along it,
    /// and it is brighter than the snow in the trees beside it.
    #[test]
    fn the_runs_are_groomed_in_corduroy_along_them() {
        let snow = [0.80, 0.82, 0.86];
        for run in all() {
            let (p, d, half) = run.at(run.length() * 0.5);
            let at = |q: Vec2| lum(paint_winter(snow, q.x, q.y));
            let across: Vec<f32> = (0..100).map(|k| at(p + d.perp() * (-10.0 + k as f32 * 0.2))).collect();
            let along: Vec<f32> = (0..100)
                .map(|k| {
                    let (q, e, _) = run.at(run.length() * 0.5 + k as f32 * 0.1);
                    at(q + e.perp() * 3.3)
                })
                .collect();
            let spread = |v: &[f32]| {
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
            };
            assert!(
                spread(&across) > 2.0 * spread(&along),
                "{}: across {:.4}, along {:.4}",
                run.name,
                spread(&across),
                spread(&along)
            );
            let mean = across.iter().sum::<f32>() / across.len() as f32;
            assert!(mean > lum(snow), "{}: groomed {mean:.3} vs snow {:.3}", run.name, lum(snow));
            let off = p + d.perp() * (half + 30.0);
            if runs::on(off.x, off.y).is_none_or(|o| o.across.abs() > o.edge + 3.0) {
                assert_eq!(paint_winter(snow, off.x, off.y), snow, "the trees beside {} untouched", run.name);
            }
        }
    }

    /// In summer a run is a strip of rough meadow: still green, paler than the forest floor.
    #[test]
    fn in_summer_the_runs_are_meadow_strips() {
        let floor = [0.03, 0.05, 0.02];
        for run in all() {
            let (p, _, _) = run.at(run.length() * 0.4);
            let on = paint_summer(floor, p.x, p.y);
            assert!(on[1] > on[2] && lum(on) > lum(floor), "{}: {on:?}", run.name);
        }
    }

    /// Two runs are floodlit: a tall pole about every fifty metres the whole way down each, just
    /// inside its edge, on the ground, clear of the trees, each throwing a pool of light on the run.
    #[test]
    fn two_runs_are_floodlit_their_whole_length() {
        let lights = floodlights();
        let lit: Vec<&Run> = all().iter().filter(|r| r.lit).collect();
        assert_eq!(lit.len(), 2);
        let length: f32 = lit.iter().map(|r| r.length()).sum();
        assert!(lights.len() as f32 >= length / (POLE_EVERY + 15.0), "{} poles along {length:.0} m", lights.len());
        let trees = terrain::trees();
        for f in &lights {
            let o = runs::on(f.foot.x, f.foot.z).expect("a pole by a run");
            let inside = o.edge - o.across.abs();
            assert!(inside > 0.0 && inside < 7.0, "a pole {inside:.1} m in from the edge");
            assert!((f.foot.y - ground_height(f.foot.x, f.foot.z)).abs() < 0.05);
            let tree = trees.iter().map(|t| t.pos.xz().distance(f.foot.xz())).fold(f32::MAX, f32::min);
            assert!(tree > 1.5, "a tree {tree:.1} m from the pole at {}", f.foot);
            assert!(f.toward.dot(f.aim - f.foot.xz()) > 0.0, "the lamps face the run");
        }
    }

    /// A floodlit run is a chain of pools: brightest in front of each pole, darker between poles
    /// and toward the far edge, never white at blue hour's exposure, and a little warm.
    #[test]
    fn the_floodlights_throw_pools_that_never_clip() {
        let glow = crate::glow::Lights::new(glow_lamps(), vec![], vec![]);
        // In the picture: groomed snow's albedo times the light, scaled as the glow is.
        let picture = |e: [f32; 3]| 0.9 * e[0] * crate::glow::GLOW * 2f32.powf(crate::camera::BLUE_HOUR_EXPOSURE);
        let lights = floodlights();
        let mut pools = 0;
        for w in lights.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if a.foot.xz().distance(b.foot.xz()) > 2.0 * POLE_EVERY {
                continue;
            }
            // Along the line the poles light, 8 m in from them.
            let at = |t: f32| a.foot.xz().lerp(b.foot.xz(), t) + a.toward.lerp(b.toward, t).normalize() * 8.0;
            let along: Vec<f32> = (0..=40).map(|i| picture(glow.at(at(i as f32 / 40.0)))).collect();
            let (lo, hi) = along.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
            assert!(hi < FLOOD_PEAK, "a pool comes out at {hi:.2}");
            assert!(hi > 0.25, "a pool too dim to see: {hi:.2}");
            assert!(hi > 1.6 * lo, "even, not pools: {lo:.2} to {hi:.2}");
            // Across the run: the far edge darker than the pole's side.
            let near = picture(glow.at(a.foot.xz() + a.toward * 4.0));
            let far = picture(glow.at(a.aim + (a.aim - a.foot.xz())));
            assert!(near > 1.5 * far, "as bright across: {near:.2} by the pole, {far:.2} at the far edge");
            let e = glow.at(a.foot.xz().lerp(a.aim, FLOOD_AIM));
            assert!(e[2] < 0.6 * e[0] && e[1] < 0.85 * e[0] && e[2] > 0.3 * e[0], "warm white: {e:?}");
            pools += 1;
        }
        assert!(pools > 20, "{pools} pools");
    }

    /// The snowcat drives up its run and back down on the snow, at its speed, facing the way it
    /// goes.
    #[test]
    fn the_snowcat_grooms_its_run() {
        let mut t = 0.0;
        while t < 900.0 {
            let (a, turn) = snowcat_at(t).unwrap();
            let (b, _) = snowcat_at(t + 1.0).unwrap();
            let moved = a.xz().distance(b.xz());
            assert!(moved < SNOWCAT_SPEED * 1.6, "{moved:.2} m in a second");
            assert!(runs::on(a.x, a.z).is_some_and(|o| o.across.abs() < o.edge - 2.0), "off the run at {a}");
            assert!((a.y - ground_height(a.x, a.z)).abs() < 0.05);
            let (_, then) = snowcat_at(t + 1.0).unwrap();
            if moved > 0.5 && (then * Vec3::Z).dot(turn * Vec3::Z) > 0.0 {
                let fwd = turn * Vec3::Z;
                assert!(
                    fwd.xz().normalize().dot((b - a).xz().normalize()) > 0.8,
                    "facing backwards at {t}: at {a}, to {b}, facing {fwd}"
                );
            }
            t += 11.3;
        }
    }
}
