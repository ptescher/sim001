//! The battlefield and the minimap: what the app draws of the team's map, on the 3D view's picture
//! of the valley (or on the plain map of it), and on the minimap.

use crate::ground::Ground;
use glam::{Vec2, Vec3};
use gpui::{App, Bounds, ContentMask, Corners, Pixels, RenderImage, Window, px};
use recreation_towers::map::{LANE_HALF_WIDTH, Map};
use recreation_towers::{Kind, Order, Outcome, Phase, Rules, Team, TeamView};
use std::sync::Arc;
use std::time::Instant;
use teleoperation_battlefield::draw::*;
use teleoperation_battlefield::theme::*;
use teleoperation_battlefield::{Flat, Lens, paint, warp};
use teleoperation_shared::battlefield::Eye;

/// A box being dragged: where the button went down, where the mouse is now (screen pixels), and
/// whether Shift was held.
pub type Drag = ((f32, f32), (f32, f32), bool);

/// How high the top of a tower's mast is drawn (m).
const MAST: f32 = 40.0;
/// The side of a cell of the fog (m).
const FOG_CELL: f32 = 15.0;
/// How dark the fog is over the picture.
const FOG_DARK: f32 = 0.62;
/// How long the mark of a right-click lasts (s).
pub const PING: f32 = 0.7;

pub fn team_name(t: Team) -> &'static str {
    match t {
        Team::Blue => "BLUE",
        Team::Red => "RED",
    }
}

/// The colour of team `t`.
pub fn team_colour(t: Team) -> u32 {
    match t {
        Team::Blue => BLUE,
        Team::Red => RED,
    }
}

fn tint(t: Team) -> u32 {
    team_colour(t)
}

/// What the battlefield shows besides the team's map.
pub struct Scene<'a> {
    /// The newest picture of the 3D view, and the camera it is from.
    pub picture: Option<(Arc<RenderImage>, Eye)>,
    pub selected: &'a [usize],
    pub drag: Option<Drag>,
    /// Where the last right-click ordered the drones to, and when.
    pub ping: Option<(Vec2, Instant)>,
    /// The routes of the drones that have one.
    pub routes: &'a std::collections::HashMap<usize, Vec<Vec2>>,
    /// CIRCLE while it is dragged: its centre and its distance.
    pub circle: Option<(Vec2, f32)>,
}

/// The battlefield: the picture of the valley (or the plain map), the fog, the towers, the drones
/// and the orders, through `lens`.
#[allow(clippy::too_many_arguments)]
pub fn paint_battlefield(
    b: Bounds<Pixels>,
    lens: Lens,
    v: &TeamView,
    rules: &Rules,
    valley: &Map,
    scene: &Scene,
    window: &mut Window,
    cx: &mut App,
) {
    let (x, y, w, h) = rect(b);
    window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
        match &scene.picture {
            // The valley's map is flat at height 0.
            Some((img, from)) => warp::paint(window, img, *from, lens, 0.0),
            None => {
                fill_rect(window, x, y, w, h, c(FOG));
                paint_plain_valley(window, lens, rules, valley);
            }
        }
        paint_fog(window, lens, v, rules);
        if let Some(ring) = lens.ring(Vec2::ZERO, rules.field_radius) {
            dashed(window, &ring, 1.0, 8.0, ca(WHITE, 0.35));
        }
        for team in Team::BOTH {
            let base = rules.base(team);
            let pad = [(-25.0, -25.0), (-25.0, 25.0), (25.0, 25.0), (25.0, -25.0)]
                .map(|(n, e)| lens.ground(base + Vec2::new(n, e)));
            if let Some(pts) = pad.into_iter().collect::<Option<Vec<_>>>() {
                fill_poly(window, &pts, ca(tint(team), 0.35));
                let mut closed = pts.clone();
                closed.push(pts[0]);
                polyline(window, &closed, 1.5, ca(tint(team), 0.9));
            }
            if let Some((bx, by)) = lens.ground(base) {
                paint::label(window, cx, &format!("{} BASE", team_name(team)), bx, by + 18.0, ca(tint(team), 0.95));
            }
        }
        paint_tower_grounds(window, lens, v, rules);
        paint_orders(window, lens, v, rules, scene.selected);
        paint_routes(window, cx, lens, v, scene.routes);
        if let Some((centre, r)) = scene.circle {
            paint::circle_preview(window, cx, lens, centre, r, &|_| 0.0);
        }
        paint_drones(window, cx, lens, v, scene.selected);
        paint_towers(window, cx, lens, v);
        if let Some((at, when)) = scene.ping {
            let t = when.elapsed().as_secs_f32() / PING;
            if t < 1.0
                && let Some(ring) = lens.ring(at, 8.0 + 22.0 * t)
            {
                polyline(window, &ring, 2.0, ca(GREEN, 1.0 - t));
            }
        }
        if let Some(((x0, y0), (x1, y1), _)) = scene.drag {
            let (bx, by, bw, bh) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
            fill_rect(window, bx, by, bw, bh, ca(GREEN, 0.08));
            stroke_rect(window, bx, by, bw, bh, 1.0, ca(GREEN, 0.9));
        }
        if let Some(outcome) = v.outcome {
            let banner = match outcome {
                Outcome::Won(t) => format!("{} WINS", team_name(t)),
                Outcome::Draw => "DRAW".into(),
            };
            fill_rect(window, x + w * 0.5 - 160.0, y + h * 0.4 - 34.0, 320.0, 68.0, ca(0x000000, 0.8));
            text(window, cx, &banner, x + w * 0.5, y + h * 0.4, 30.0, c(AMBER), Align::Center);
        }
    });
}

/// The plain map of the valley in perspective: the ground, the lake, the lanes and the clearings.
fn paint_plain_valley(window: &mut Window, lens: Lens, rules: &Rules, valley: &Map) {
    if let Some(ring) = lens.ring(Vec2::ZERO, rules.field_radius * 1.15) {
        fill_poly(window, &ring, c(FIELD));
    }
    for lake in &valley.lakes {
        if let Some(shore) = lake.outline(72).into_iter().map(|p| lens.ground(p)).collect::<Option<Vec<_>>>() {
            fill_poly(window, &shore, ca(LAKE, 0.9));
        }
    }
    for lane in &valley.lanes {
        for seg in lane.points.windows(2) {
            let (a, z) = (seg[0], seg[1]);
            let n = (z - a).perp().normalize_or_zero() * LANE_HALF_WIDTH;
            if let Some(q) =
                [a + n, z + n, z - n, a - n].map(|p| lens.ground(p)).into_iter().collect::<Option<Vec<_>>>()
            {
                fill_poly(window, &q, ca(LANE, 0.85));
            }
        }
    }
    for cl in &valley.clearings {
        if let Some(ring) = lens.ring(cl.at, cl.radius) {
            fill_poly(window, &ring, ca(LANE, 0.85));
        }
    }
}

/// Where the team sees: round its base, its drones and the towers it holds.
fn eyes(v: &TeamView, rules: &Rules) -> Vec<(Vec2, f32)> {
    let mut eyes: Vec<(Vec2, f32)> = vec![(rules.base(v.team), rules.base_vision)];
    eyes.extend(v.drones.iter().filter(|d| d.phase != Phase::Down).map(|d| (d.at, rules.drone_vision)));
    eyes.extend(v.towers.iter().filter(|t| t.holder == Some(v.team)).map(|t| (t.at, rules.vision(t.kind))));
    eyes
}

/// The steps from clear ground to full fog.
const FOG_STEPS: u8 = 8;

/// How dark layer `k` (1 to [`FOG_STEPS`]) of the fog is, so that the first `k` of them, one over
/// the other, are `k` steps dark.
fn fog_layer(k: u8) -> f32 {
    let dark = |k: u8| FOG_DARK * k as f32 / FOG_STEPS as f32;
    1.0 - (1.0 - dark(k)) / (1.0 - dark(k - 1))
}

/// The cells of a grid `n` by `n` that `is` picks, by row and column, as few rectangles: the first
/// row and the one after the last, then the same of the columns.
fn rectangles(n: usize, is: impl Fn(usize, usize) -> bool) -> Vec<[usize; 4]> {
    let mut done = vec![];
    // Those that reach down to the row before.
    let mut open: Vec<[usize; 4]> = vec![];
    for i in 0..n {
        let mut row = vec![];
        let mut j = 0;
        while j < n {
            let from = j;
            while j < n && is(i, j) {
                j += 1;
            }
            if j > from {
                row.push([i, i + 1, from, j]);
            }
            j += 1;
        }
        for above in open {
            match row.iter_mut().find(|r| r[2..] == above[2..]) {
                Some(r) => r[0] = above[0],
                None => done.push(above),
            }
        }
        open = row;
    }
    done.extend(open);
    done
}

/// The rectangle of ground from `a` to `b` (south-west and north-east) on screen. One that is partly
/// behind the camera is cut in two, and its parts again while they are longer than `least`.
fn ground_rect(lens: Lens, a: Vec2, b: Vec2, least: f32, out: &mut Vec<Vec<(f32, f32)>>) {
    let corners = [a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)].map(|p| lens.ground(p));
    if let Some(q) = corners.into_iter().collect::<Option<Vec<_>>>() {
        out.push(q);
        return;
    }
    let size = b - a;
    if corners.iter().all(Option::is_none) && size.max_element() <= least * 8.0 || size.max_element() <= least {
        return;
    }
    let half = if size.x > size.y { Vec2::new(size.x * 0.5, 0.0) } else { Vec2::new(0.0, size.y * 0.5) };
    let rest = size - half;
    let far = if size.x > size.y { Vec2::new(rest.x, size.y) } else { Vec2::new(size.x, rest.y) };
    ground_rect(lens, a, a + far, least, out);
    ground_rect(lens, a + half, b, least, out);
}

/// The fog: the ground that the team does not see is dark, with a soft edge. It is drawn in layers,
/// each a single shape of all the cells at least that dark: where two shapes only meet, both cover
/// part of the pixels between them, and the ground shows through as a line.
fn paint_fog(window: &mut Window, lens: Lens, v: &TeamView, rules: &Rules) {
    let eyes = eyes(v, rules);
    let extent = rules.field_radius * 1.6;
    let n = (2.0 * extent / FOG_CELL).ceil() as usize;
    let at = |i: usize, j: usize| Vec2::new(i as f32, j as f32) * FOG_CELL - extent;
    let level = |p: Vec2| -> u8 {
        let d = eyes.iter().map(|(at, r)| p.distance(*at) - r).fold(f32::MAX, f32::min);
        let t = ((d + 20.0) / 40.0).clamp(0.0, 1.0);
        (t * FOG_STEPS as f32).round() as u8
    };
    let levels: Vec<u8> = (0..n * n).map(|c| level(at(c / n, c % n) + FOG_CELL * 0.5)).collect();
    for k in 1..=FOG_STEPS {
        let mut shapes = vec![];
        for [i0, i1, j0, j1] in rectangles(n, |i, j| levels[i * n + j] >= k) {
            ground_rect(lens, at(i0, j0), at(i1, j1), FOG_CELL, &mut shapes);
        }
        fill_polys(window, shapes.iter().map(Vec::as_slice), ca(FOG, fog_layer(k)));
    }
}

/// The towers the map draws: those the team has found. In the Alpine Valley a team finds them by
/// scouting; one not found yet comes with no name and no place.
pub fn found(v: &TeamView) -> impl Iterator<Item = &recreation_towers::TowerView> {
    v.towers.iter().filter(|t| t.found)
}

/// A tower's name on its chip along the top: a question mark until the team finds it.
pub fn chip_name(t: &recreation_towers::TowerView) -> String {
    if t.found { t.name.to_uppercase() } else { "?".into() }
}

/// On the ground at each tower: the radio shadow of an enemy tower, and the circle to hold.
fn paint_tower_grounds(window: &mut Window, lens: Lens, v: &TeamView, rules: &Rules) {
    let flash = (v.time * 3.0) as i64 % 2 == 0;
    for t in found(v) {
        let colour = t.holder.map_or(GREY, tint);
        let alpha = if t.seen { 1.0 } else { 0.55 };
        if t.holder == Some(v.team.other())
            && let Some(ring) = lens.ring(t.at, rules.shadow(t.kind))
        {
            fill_poly(window, &ring, ca(tint(v.team.other()), 0.08 * alpha));
            dashed(window, &ring, 1.0, 5.0, ca(tint(v.team.other()), 0.6 * alpha));
        }
        if let Some(ring) = lens.ring(t.at, rules.circle_radius) {
            if t.contested && flash {
                polyline(window, &ring, 3.0, c(AMBER));
            } else {
                fill_poly(window, &ring, ca(colour, 0.12 * alpha));
                polyline(window, &ring, 1.5, ca(colour, 0.75 * alpha));
            }
        }
    }
}

/// The towers: a mast with a light at the top, the control bar and the name over it.
fn paint_towers(window: &mut Window, cx: &mut App, lens: Lens, v: &TeamView) {
    for t in found(v) {
        let (Some(foot), Some(top)) = (lens.ground(t.at), lens.at(t.at.extend(MAST))) else { continue };
        let colour = t.holder.map_or(GREY, tint);
        let alpha = if t.seen { 1.0 } else { 0.55 };
        polyline(window, &[foot, top], 3.0, ca(0x000000, 0.6 * alpha));
        polyline(window, &[foot, top], 1.5, ca(WHITE, 0.85 * alpha));
        fill_circle(window, top.0, top.1, 9.0, ca(colour, 0.35 * alpha));
        fill_circle(window, top.0, top.1, 5.0, ca(colour, alpha));
        circle(window, top.0, top.1, 5.0, 1.0, ca(WHITE, 0.8 * alpha));
        // The control bar: right of the middle towards Blue, left towards Red.
        let (bw, by) = (48.0, top.1 - 20.0);
        fill_rect(window, top.0 - bw * 0.5 - 1.0, by - 1.0, bw + 2.0, 7.0, ca(0x000000, 0.8));
        let filled = t.control.clamp(-1.0, 1.0) * bw * 0.5;
        let (from, bar) = if filled >= 0.0 { (top.0, BLUE) } else { (top.0 + filled, RED) };
        fill_rect(window, from, by, filled.abs(), 5.0, ca(bar, alpha));
        fill_rect(window, top.0 - 0.5, by - 1.0, 1.0, 7.0, c(WHITE));
        let kind = match t.kind {
            Kind::Fort => "FORT",
            Kind::Spire => "SPIRE x2",
            Kind::Depot => "DEPOT",
            Kind::Outpost => "OUTPOST",
        };
        let name = format!("{} {kind}", t.name.to_uppercase());
        let name = if t.seen { name } else { format!("{name} ({:.0} s)", t.age) };
        paint::label(window, cx, &name, top.0, by - 12.0, ca(WHITE, alpha));
    }
}

/// The orders: a dashed line on the ground from each drone to where it is sent.
fn paint_orders(window: &mut Window, lens: Lens, v: &TeamView, rules: &Rules, selected: &[usize]) {
    let colour = tint(v.team);
    for d in v.drones.iter().filter(|d| d.phase != Phase::Down) {
        let to = match d.order {
            Some(Order::Take(t)) => v.towers.get(t).map(|t| t.at),
            Some(Order::Goto(p)) => Some(p),
            Some(Order::Circle(p, r)) => {
                let alpha = if selected.contains(&d.k) { 0.9 } else { 0.4 };
                paint::ground_ring(window, lens, p, r, &|_| 0.0, 1.5, true, ca(colour, alpha));
                Some(p)
            }
            Some(Order::Home | Order::Land) => Some(rules.base(v.team)),
            _ => None,
        };
        let Some(to) = to else { continue };
        if let (Some(a), Some(z)) = (lens.ground(d.at), lens.ground(to)) {
            let alpha = if selected.contains(&d.k) { 0.9 } else { 0.35 };
            dashed(window, &[a, z], 1.5, 6.0, ca(colour, alpha));
            if selected.contains(&d.k) {
                fill_circle(window, z.0, z.1, 3.0, ca(colour, alpha));
            }
        }
    }
}

fn paint_drones(window: &mut Window, cx: &mut App, lens: Lens, v: &TeamView, selected: &[usize]) {
    let own = tint(v.team);
    for d in &v.drones {
        let dim = d.phase == Phase::Down || !d.linked;
        let colour = if d.phase == Phase::Down { ca(GREY, 0.6) } else { ca(own, if dim { 0.5 } else { 1.0 }) };
        let picked = selected.contains(&d.k);
        if let Some((ax, ay)) = paint::vehicle(window, lens, d.at, d.alt, d.vel, colour, !dim, picked) {
            let name = format!("{}{}", &team_name(v.team)[..1], d.k + 1);
            text(window, cx, &name, ax + 14.0, ay - 10.0, 10.0, colour, Align::Left);
        }
    }
    let enemy = tint(v.team.other());
    for e in &v.enemies {
        let name = format!("{}{}", &team_name(v.team.other())[..1], e.k + 1);
        let (colour, name) = if e.seen { (c(enemy), name) } else { (ca(enemy, 0.5), format!("{name} {:.0} s", e.age)) };
        if let Some((ax, ay)) = paint::vehicle(window, lens, e.at, e.alt, e.vel, colour, e.seen, false) {
            text(window, cx, &name, ax + 14.0, ay - 10.0, 10.0, colour, Align::Left);
        }
    }
}

/// The routes: a dashed line from each drone through the points it has still to fly to, numbered.
fn paint_routes(
    window: &mut Window,
    cx: &mut App,
    lens: Lens,
    v: &TeamView,
    routes: &std::collections::HashMap<usize, Vec<Vec2>>,
) {
    for (k, route) in routes {
        let Some(d) = v.drones.get(*k) else { continue };
        let points: Vec<(Vec2, f32, String)> =
            route.iter().enumerate().map(|(i, p)| (*p, d.alt.max(30.0), format!("{}", i + 1))).collect();
        let from = Some(glam::Vec3::new(d.at.x, d.at.y, d.alt));
        paint::route(window, cx, lens, from, &points, &|_| 0.0, ca(tint(v.team), 0.9), true, None);
    }
}

/// Where each drone of the team is on the battlefield (its number, and the screen point).
pub fn drones_on_screen(lens: Lens, v: &TeamView) -> Vec<(usize, (f32, f32))> {
    v.drones.iter().filter_map(|d| Some((d.k, lens.at(Vec3::new(d.at.x, d.at.y, d.alt))?))).collect()
}

/// The minimap: the whole field, north up, with the area that the battlefield shows and the way
/// the camera looks.
pub fn paint_minimap(
    window: &mut Window,
    b: Bounds<Pixels>,
    v: &TeamView,
    rules: &Rules,
    ground: Option<&Ground>,
    lens: Lens,
) {
    let (mx, my, mw, mh) = rect(b);
    let flat = Flat::new(b, rules.field_radius);
    window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
        fill_rect(window, mx, my, mw, mh, c(FOG));
        if let Some(g) = ground {
            let half = g.size_m * 0.5;
            let (left, top) = flat.to_screen(g.centre + Vec2::new(half, -half));
            let side = g.size_m * flat.scale;
            let at = Bounds { origin: pt(left, top), size: gpui::size(px(side), px(side)) };
            let _ = window.paint_image(at, at, Corners::default(), g.image.clone(), 0, false);
            fill_rect(window, mx, my, mw, mh, ca(FOG, 0.55));
        }
        for (at, range) in eyes(v, rules) {
            let (sx, sy) = flat.to_screen(at);
            fill_circle(window, sx, sy, range * flat.scale, ca(SIGHT, 0.10));
        }
        let (cx0, cy0) = flat.to_screen(Vec2::ZERO);
        circle(window, cx0, cy0, rules.field_radius * flat.scale, 1.0, ca(GREY, 0.6));
        for t in found(v) {
            let (x, y) = flat.to_screen(t.at);
            fill_rect(window, x - 3.0, y - 3.0, 6.0, 6.0, c(t.holder.map_or(GREY, tint)));
            if t.contested {
                stroke_rect(window, x - 4.5, y - 4.5, 9.0, 9.0, 1.0, c(AMBER));
            }
        }
        for e in v.enemies.iter().filter(|e| e.seen) {
            let (x, y) = flat.to_screen(e.at);
            fill_circle(window, x, y, 2.5, c(tint(v.team.other())));
        }
        for d in v.drones.iter().filter(|d| d.phase != Phase::Down) {
            let (x, y) = flat.to_screen(d.at);
            fill_circle(window, x, y, 2.5, c(tint(v.team)));
        }
        paint::minimap_view(window, b, flat, lens, rules.field_radius * 3.0);
    });
}

#[cfg(test)]
mod found_tests {
    use super::*;

    #[test]
    fn the_map_draws_only_the_towers_the_team_has_found() {
        let g = recreation_towers::Game::new(Rules::default());
        let mut v = g.view(Team::Blue);
        let all = v.towers.len();
        assert_eq!(found(&v).count(), all, "in the valley of Towers every tower is known");
        // In the Alpine Valley a tower not found yet comes with no name and no place.
        v.towers[1].found = false;
        assert_eq!(found(&v).count(), all - 1);
        assert!(found(&v).all(|t| t.found));
        assert_eq!(chip_name(&v.towers[1]), "?");
        assert_eq!(chip_name(&v.towers[0]), v.towers[0].name.to_uppercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rectangles_cover_each_cell_picked_once_and_no_other() {
        // A round hole in a square: as the fog round a drone.
        let is = |i: usize, j: usize| (i as f32 - 9.0).hypot(j as f32 - 11.0) > 5.0;
        let mut covered = vec![0; 30 * 30];
        let all = rectangles(30, is);
        for &[i0, i1, j0, j1] in &all {
            for i in i0..i1 {
                for j in j0..j1 {
                    covered[i * 30 + j] += 1;
                }
            }
        }
        assert!((0..900).all(|c| covered[c] == is(c / 30, c % 30) as i32));
        assert!(all.len() < 25, "{} rectangles", all.len());
    }

    #[test]
    fn the_layers_of_the_fog_add_up_to_its_darkness() {
        let clear: f32 = (1..=FOG_STEPS).map(|k| 1.0 - fog_layer(k)).product();
        assert!((1.0 - clear - FOG_DARK).abs() < 1e-5, "{clear}");
    }
}
