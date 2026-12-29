//! Procedural 3D model of the HEEWING T1-S Ranger, with moving control surfaces and props.

use crate::foam::{GRAIN_MEAN, foam_normal, foam_texture, world_uv};
use crate::mesh_util::{PanelSpec, airfoil_panel, cuboid, loft};
use crate::prop::{Prop, blades};
use crate::smallparts::SmallParts;
use crate::{Look, Pose, Scene, whoop};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::solari::prelude::RaytracingMesh3d;
use simulation_aircraft::t1s_ranger::geom::*;

/// A plane in the view: 0 is yours, and 1 to 3 are the computer pilots' in a game.
#[derive(Component)]
pub struct PlaneRoot(pub usize);

/// What moves a control surface. The sim's V-tail has two ruddervators; the model's tail is a
/// stabiliser and a fin, so the elevator follows what the two have in common and the rudder
/// what they differ by.
#[derive(Clone, Copy)]
pub enum Drive {
    Surface(usize),
    Elevator,
    Rudder,
}

#[derive(Component)]
pub struct ControlSurfaceVis {
    pub plane: usize,
    pub drive: Drive,
    pub axis: Vec3,
}

/// A wing motor's tilt arm: the plane and the motor.
#[derive(Component)]
pub struct TiltVis(pub usize, pub usize);

/// The VTOL's rear rotor and its mast, which a plane without one doesn't show.
#[derive(Component)]
pub struct RearRotor(pub usize);

/// One look of a plane. Only the one that the pose calls for is shown.
#[derive(Component)]
pub struct Variant(pub usize, pub Look);

/// A propeller: the plane and the motor.
#[derive(Component)]
pub struct PropVis(pub usize, pub usize);

/// The blur of a prop at speed: the plane, the motor, its material, and how solid it looks at most.
#[derive(Component)]
pub struct PropDisc(pub usize, pub usize, pub Handle<StandardMaterial>, pub f32);

/// How many planes the view can show: yours and three computer pilots', or the six drones of a game
/// of Towers.
pub const PLANES: usize = 10;

/// The prop drawn on every motor (the Ranger's is 3.8 inch, the VTOL's 5).
const ROTOR_RADIUS: f32 = 0.056;
/// Where the wing motors' tilt arms hinge, just behind the wing's leading edge.
const TILT_PIVOT_Z: f32 = -0.02;
/// The VTOL's rear rotor, where its mixer puts it, on a mast over the boom.
const REAR_ROTOR_Z: f32 = 0.24;
const REAR_ROTOR_Y: f32 = 0.066;

// The tail: a stabiliser across the boom's end with a swept fin on it.
const STAB_HALF_SPAN: f32 = 0.17;
const STAB_ROOT_X: f32 = 0.010;
const STAB_ROOT_CHORD: f32 = 0.095;
const STAB_TIP_CHORD: f32 = 0.062;
const STAB_LE_Z: f32 = 0.335;
const STAB_SWEEP: f32 = 0.03;
const STAB_Y: f32 = 0.028;
const ELEVATOR_CHORD_FRAC: f32 = 0.35;
const FIN_HEIGHT: f32 = 0.17;
const FIN_BASE_Y: f32 = 0.028;
const FIN_LE_Z: f32 = 0.31;
const FIN_SWEEP: f32 = 0.07;
const FIN_ROOT_CHORD: f32 = 0.12;
const FIN_TIP_CHORD: f32 = 0.07;
const RUDDER_CHORD_FRAC: f32 = 0.35;

/// Where a plane that isn't in play waits, out of sight under the ground.
const PARKED: Vec3 = Vec3::new(0.0, -500.0, 0.0);

pub struct Mats {
    /// The painted charcoal shell of the wings and tail, top and bottom.
    foam_top: Handle<StandardMaterial>,
    foam_bottom: Handle<StandardMaterial>,
    /// The control surfaces: a shade lighter, so their outlines read at a distance.
    surface: Handle<StandardMaterial>,
    accent: Handle<StandardMaterial>,
    /// The accent colour on the foam itself (wing and tail tips): the same grain, painted.
    accent_foam: Handle<StandardMaterial>,
    fuselage: Handle<StandardMaterial>,
    carbon: Handle<StandardMaterial>,
    black: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    /// White plastic (the gimbal) and camera glass.
    white: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    prop: Handle<StandardMaterial>,
}

/// Spawns a mesh that is both rasterized (G-buffer) and present in the ray tracing scene.
pub fn rt(mesh: Handle<Mesh>, mat: Handle<StandardMaterial>, t: Transform) -> impl Bundle {
    (Mesh3d(mesh.clone()), RaytracingMesh3d(mesh), MeshMaterial3d(mat), t)
}

/// A town-wide merged mesh (in world coordinates) spawned as tiles (`mesh_util::tiles`), each
/// with `extra`: the camera and the sun's cascades draw only the tiles they see.
pub fn spawn_tiled(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mesh: Mesh,
    mat: &Handle<StandardMaterial>,
    extra: impl Bundle + Clone,
) {
    for tile in crate::mesh_util::tiles(mesh, crate::mesh_util::TOWN_TILE) {
        commands.spawn((rt(meshes.add(tile), mat.clone(), Transform::IDENTITY), extra.clone()));
    }
}

/// Spawns plane `plane`, with its markings (wing tips, nose stripe, ailerons, ruddervators) in
/// `accent`.
pub fn spawn_plane(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    plane: usize,
    accent: Color,
) {
    let mat = |m: &mut Assets<StandardMaterial>, c: Color, rough: f32, metal: f32| {
        m.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: rough,
            metallic: metal,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    };
    // The foam: grey EPP, matte, with the grain of its beads (see `foam`). The tints say how dark
    // each part is painted or moulded; the texture carries the speckle.
    let (grain, grain_normal) = (images.add(foam_texture()), images.add(foam_normal()));
    // `albedo` is how bright the part is; the grain texture averages `GRAIN_MEAN`, so the colour
    // is that divided by it.
    let foam = |m: &mut Assets<StandardMaterial>, albedo: [f32; 3], rough: f32| {
        let [r, g, b] = albedo.map(|a| a / GRAIN_MEAN);
        m.add(StandardMaterial {
            base_color: Color::linear_rgb(r, g, b),
            base_color_texture: Some(grain.clone()),
            normal_map_texture: Some(grain_normal.clone()),
            perceptual_roughness: rough,
            reflectance: 0.3,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    };
    let accent_linear = accent.to_linear();
    let m = Mats {
        // Grey EPP: the wing and tail shells darker below than above, the control surfaces a
        // shade lighter so their outlines read at a distance.
        foam_top: foam(materials, [0.18, 0.18, 0.19], 0.88),
        foam_bottom: foam(materials, [0.15, 0.15, 0.158], 0.9),
        surface: foam(materials, [0.22, 0.22, 0.23], 0.86),
        accent: mat(materials, accent, 0.45, 0.0),
        accent_foam: foam(
            materials,
            [accent_linear.red * 0.8, accent_linear.green * 0.8, accent_linear.blue * 0.8],
            0.8,
        ),
        fuselage: foam(materials, [0.17, 0.17, 0.18], 0.86),
        carbon: mat(materials, Color::srgb(0.04, 0.042, 0.048), 0.3, 0.2),
        black: mat(materials, Color::srgb(0.02, 0.02, 0.024), 0.5, 0.0),
        metal: mat(materials, Color::srgb(0.30, 0.30, 0.33), 0.28, 1.0),
        white: mat(materials, Color::srgb(0.78, 0.78, 0.80), 0.42, 0.0),
        glass: mat(materials, Color::linear_rgb(0.004, 0.018, 0.014), 0.04, 0.0),
        prop: mat(materials, Color::srgb(0.08, 0.08, 0.09), 0.45, 0.0),
    };

    let root = commands.spawn((PlaneRoot(plane), Transform::from_translation(PARKED), Visibility::default())).id();
    let mut children: Vec<Entity> = Vec::new();
    let add = |children: &mut Vec<Entity>,
               commands: &mut Commands,
               b: (Handle<Mesh>, Handle<StandardMaterial>, Transform)| {
        children.push(commands.spawn(rt(b.0, b.1, b.2)).id());
    };

    // Fuselage: the pod, from the manufacturer's drawing (see `pod`), with its hatches, vents and slot.
    let pod = meshes.add(world_uv(crate::pod::mesh()));
    add(&mut children, commands, (pod, m.fuselage.clone(), Transform::IDENTITY));
    // The markings on it are raster only: they stand a millimetre off the surface, which the
    // ray tracer would shadow itself with.
    let details = crate::pod::details();
    let dark = details.dark;
    for (i, mesh) in details.meshes.into_iter().enumerate() {
        let (mesh, material) = if i < dark { (mesh, m.black.clone()) } else { (world_uv(mesh), m.fuselage.clone()) };
        children.push(commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), Transform::IDENTITY)).id());
    }
    // Carbon tail boom, with the accent collar where it meets the pod.
    let boom = meshes.add(loft(&[(0.14, 0.0095, 0.0095, 0.024), (TAIL_END_Z, 0.0075, 0.0075, 0.028)], 0.0, 16, true));
    add(&mut children, commands, (boom, m.carbon.clone(), Transform::IDENTITY));
    let collar = meshes.add(loft(&[(0.148, 0.0125, 0.0125, 0.0245), (0.172, 0.0125, 0.0125, 0.0255)], 0.0, 20, true));
    add(&mut children, commands, (collar, m.accent.clone(), Transform::IDENTITY));
    // The carry handle on the back.
    let post = meshes.add(cuboid(Vec3::new(0.005, 0.016, 0.006)));
    let bar = meshes.add(cuboid(Vec3::new(0.05, 0.004, 0.007)));
    let top = crate::pod::surface_y(-0.075, true);
    for x in [-0.023, 0.023] {
        add(&mut children, commands, (post.clone(), m.carbon.clone(), Transform::from_xyz(x, top + 0.005, -0.075)));
    }
    add(&mut children, commands, (bar, m.carbon.clone(), Transform::from_xyz(0.0, top + 0.015, -0.075)));
    // The camera in the nose, in its recess; and the gimbal under the belly (see `optics`).
    let nose = crate::optics::nose_camera();
    let kind_material = |k: crate::optics::Kind| match k {
        crate::optics::Kind::Black => m.black.clone(),
        crate::optics::Kind::White => m.white.clone(),
        crate::optics::Kind::Glass => m.glass.clone(),
        crate::optics::Kind::Metal => m.metal.clone(),
    };
    add(&mut children, commands, (meshes.add(nose.bulkhead), m.black.clone(), Transform::IDENTITY));
    for part in nose.parts.into_iter().chain(crate::optics::gimbal()) {
        add(&mut children, commands, (meshes.add(part.mesh), kind_material(part.kind), part.at));
    }
    // Wings: inner panel (full chord), outer panel (ahead of aileron) and aileron.
    for side in [-1.0f32, 1.0] {
        let up = Vec3::new(-side * WING_DIHEDRAL.sin(), WING_DIHEDRAL.cos(), 0.0);
        let out = Vec3::new(side * WING_DIHEDRAL.cos(), WING_DIHEDRAL.sin(), 0.0);
        let le = |s: f32| Vec3::new(0.0, WING_Y, wing_le_z(s)) + out * s;
        let pieces = [
            (0.0, AILERON_START, 0.0, 1.0, false),
            (AILERON_START, WING_HALF_SPAN, 0.0, 1.0 - AILERON_CHORD_FRAC, false),
        ];
        for (s0, s1, x0, x1, _) in pieces {
            let (top, bot) = airfoil_panel(&PanelSpec {
                root_le: le(s0),
                tip_le: le(s1),
                root_chord: wing_chord(s0),
                tip_chord: wing_chord(s1),
                up,
                x0,
                x1,
                thickness: 0.11,
                camber: 0.03,
                origin: Vec3::ZERO,
            });
            add(&mut children, commands, (meshes.add(world_uv(top)), m.foam_top.clone(), Transform::IDENTITY));
            add(&mut children, commands, (meshes.add(world_uv(bot)), m.foam_bottom.clone(), Transform::IDENTITY));
        }
        // Wingtip accent, top and bottom (a plane seen from the field is mostly underside).
        let (tip_top, tip_bot) = airfoil_panel(&PanelSpec {
            root_le: le(WING_HALF_SPAN - 0.08) + up * 0.003,
            tip_le: le(WING_HALF_SPAN) + up * 0.003,
            root_chord: wing_chord(WING_HALF_SPAN - 0.08),
            tip_chord: wing_chord(WING_HALF_SPAN),
            up,
            x0: 0.0,
            x1: 1.0 - AILERON_CHORD_FRAC - 0.01,
            thickness: 0.11,
            camber: 0.03,
            origin: Vec3::ZERO,
        });
        add(&mut children, commands, (meshes.add(world_uv(tip_top)), m.accent_foam.clone(), Transform::IDENTITY));
        add(
            &mut children,
            commands,
            (meshes.add(world_uv(tip_bot)), m.accent_foam.clone(), Transform::from_translation(-up * 0.0060)),
        );

        // Aileron, hinged at its leading edge.
        let hx = 1.0 - AILERON_CHORD_FRAC;
        let hinge_root = le(AILERON_START) + Vec3::Z * hx * wing_chord(AILERON_START) + up * 0.004;
        let hinge_tip = le(WING_HALF_SPAN) + Vec3::Z * hx * wing_chord(WING_HALF_SPAN) + up * 0.003;
        let (top, bot) = airfoil_panel(&PanelSpec {
            root_le: le(AILERON_START + 0.003),
            tip_le: le(WING_HALF_SPAN - 0.003),
            root_chord: wing_chord(AILERON_START),
            tip_chord: wing_chord(WING_HALF_SPAN),
            up,
            x0: hx + 0.005,
            x1: 1.0,
            thickness: 0.11,
            camber: 0.03,
            origin: hinge_root,
        });
        let mut axis = (hinge_tip - hinge_root).normalize();
        if axis.x < 0.0 {
            axis = -axis;
        }
        let pivot = commands
            .spawn((
                ControlSurfaceVis { plane, drive: Drive::Surface(if side < 0.0 { 1 } else { 3 }), axis },
                Transform::from_translation(hinge_root),
                Visibility::default(),
            ))
            .id();
        let t = commands.spawn(rt(meshes.add(world_uv(top)), m.surface.clone(), Transform::IDENTITY)).id();
        let b = commands.spawn(rt(meshes.add(world_uv(bot)), m.surface.clone(), Transform::IDENTITY)).id();
        commands.entity(pivot).add_children(&[t, b]);
        children.push(pivot);

        // The wing motor on its tilt arm: the servo stays in the wing, and the arm, motor and
        // prop turn on it, forward for flight and up for a hover.
        let mx = side * MOTOR_X;
        let my = MOTOR_Y + MOTOR_X * WING_DIHEDRAL.sin();
        let hinge = Vec3::new(mx, my, TILT_PIVOT_Z);
        let reach = MOTOR_Z - TILT_PIVOT_Z;
        let servo = meshes.add(cuboid(Vec3::new(0.012, 0.018, 0.028)));
        add(
            &mut children,
            commands,
            (servo, m.black.clone(), Transform::from_xyz(mx + side * 0.011, my - 0.006, TILT_PIVOT_Z + 0.004)),
        );
        let tilt_pivot = commands
            .spawn((
                TiltVis(plane, if side < 0.0 { 0 } else { 1 }),
                Transform::from_translation(hinge),
                Visibility::default(),
            ))
            .id();
        let mut on_arm: Vec<Entity> = Vec::new();
        let arm = meshes.add(cuboid(Vec3::new(0.010, 0.008, -reach)));
        on_arm.push(commands.spawn(rt(arm, m.carbon.clone(), Transform::from_xyz(0.0, 0.0, 0.5 * reach))).id());
        let nacelle = meshes.add(loft(
            &[
                (reach + 0.022, 0.011, 0.011, 0.0),
                (reach + 0.04, 0.016, 0.017, 0.0),
                (reach + 0.075, 0.016, 0.017, 0.0),
                (reach + 0.1, 0.008, 0.008, 0.0),
            ],
            0.0,
            16,
            false,
        ));
        on_arm.push(commands.spawn(rt(nacelle, m.black.clone(), Transform::IDENTITY)).id());
        let bell = meshes.add(loft(
            &[(reach + 0.004, 0.0115, 0.0115, 0.0), (reach + 0.024, 0.0115, 0.0115, 0.0)],
            0.0,
            20,
            true,
        ));
        on_arm.push(commands.spawn(rt(bell, m.metal.clone(), Transform::IDENTITY)).id());
        let motor_index = if side < 0.0 { 0 } else { 1 };
        on_arm.extend(spawn_rotor(
            commands,
            meshes,
            materials,
            &m,
            plane,
            motor_index,
            Vec3::new(0.0, 0.0, reach),
            Look::T1s,
        ));
        commands.entity(tilt_pivot).add_children(&on_arm);
        children.push(tilt_pivot);
    }

    // Tail: the horizontal stabiliser with its elevators, and the fin with its rudder.
    for side in [-1.0f32, 1.0] {
        let le = |s: f32| Vec3::new(side * (STAB_ROOT_X + s), STAB_Y, STAB_LE_Z + STAB_SWEEP * s / STAB_HALF_SPAN);
        let chord = |s: f32| STAB_ROOT_CHORD + (STAB_TIP_CHORD - STAB_ROOT_CHORD) * s / STAB_HALF_SPAN;
        let hx = 1.0 - ELEVATOR_CHORD_FRAC;
        let panel = |s0: f32, s1: f32, x0: f32, x1: f32, lift: f32, origin: Vec3| {
            airfoil_panel(&PanelSpec {
                root_le: le(s0) + Vec3::Y * lift,
                tip_le: le(s1) + Vec3::Y * lift,
                root_chord: chord(s0),
                tip_chord: chord(s1),
                up: Vec3::Y,
                x0,
                x1,
                thickness: 0.08,
                camber: 0.0,
                origin,
            })
        };
        let (top, bot) = panel(0.0, STAB_HALF_SPAN, 0.0, hx, 0.0, Vec3::ZERO);
        add(&mut children, commands, (meshes.add(world_uv(top)), m.foam_top.clone(), Transform::IDENTITY));
        add(&mut children, commands, (meshes.add(world_uv(bot)), m.foam_bottom.clone(), Transform::IDENTITY));
        let (cap_top, cap_bot) = panel(STAB_HALF_SPAN - 0.04, STAB_HALF_SPAN, 0.0, hx - 0.01, 0.0025, Vec3::ZERO);
        add(&mut children, commands, (meshes.add(world_uv(cap_top)), m.accent_foam.clone(), Transform::IDENTITY));
        add(
            &mut children,
            commands,
            (meshes.add(world_uv(cap_bot)), m.accent_foam.clone(), Transform::from_xyz(0.0, -0.005, 0.0)),
        );
        let hinge_root = le(0.004) + Vec3::Z * hx * chord(0.004);
        let hinge_tip = le(STAB_HALF_SPAN) + Vec3::Z * hx * chord(STAB_HALF_SPAN);
        let (top, bot) = airfoil_panel(&PanelSpec {
            root_le: le(0.006),
            tip_le: le(STAB_HALF_SPAN - 0.002),
            root_chord: chord(0.006),
            tip_chord: chord(STAB_HALF_SPAN),
            up: Vec3::Y,
            x0: hx + 0.006,
            x1: 1.0,
            thickness: 0.08,
            camber: 0.0,
            origin: hinge_root,
        });
        let mut axis = (hinge_tip - hinge_root).normalize();
        if axis.x < 0.0 {
            axis = -axis;
        }
        let pivot = commands
            .spawn((
                ControlSurfaceVis { plane, drive: Drive::Elevator, axis },
                Transform::from_translation(hinge_root),
                Visibility::default(),
            ))
            .id();
        let t = commands.spawn(rt(meshes.add(world_uv(top)), m.surface.clone(), Transform::IDENTITY)).id();
        let b = commands.spawn(rt(meshes.add(world_uv(bot)), m.surface.clone(), Transform::IDENTITY)).id();
        commands.entity(pivot).add_children(&[t, b]);
        children.push(pivot);
    }

    // The fin: swept, on the boom, with the rudder hinged at the back.
    {
        let le = |h: f32| Vec3::new(0.0, FIN_BASE_Y + h, FIN_LE_Z + FIN_SWEEP * h / FIN_HEIGHT);
        let chord = |h: f32| FIN_ROOT_CHORD + (FIN_TIP_CHORD - FIN_ROOT_CHORD) * h / FIN_HEIGHT;
        let hx = 1.0 - RUDDER_CHORD_FRAC;
        let panel = |h0: f32, h1: f32, x0: f32, x1: f32, side: f32, origin: Vec3| {
            airfoil_panel(&PanelSpec {
                root_le: le(h0) + Vec3::X * side,
                tip_le: le(h1) + Vec3::X * side,
                root_chord: chord(h0),
                tip_chord: chord(h1),
                up: Vec3::X,
                x0,
                x1,
                thickness: 0.07,
                camber: 0.0,
                origin,
            })
        };
        let (top, bot) = panel(0.0, FIN_HEIGHT, 0.0, hx, 0.0, Vec3::ZERO);
        add(&mut children, commands, (meshes.add(world_uv(top)), m.foam_top.clone(), Transform::IDENTITY));
        add(&mut children, commands, (meshes.add(world_uv(bot)), m.foam_top.clone(), Transform::IDENTITY));
        let (cap_a, cap_b) = panel(FIN_HEIGHT - 0.04, FIN_HEIGHT, 0.0, hx - 0.01, 0.0025, Vec3::ZERO);
        add(&mut children, commands, (meshes.add(world_uv(cap_a)), m.accent_foam.clone(), Transform::IDENTITY));
        add(
            &mut children,
            commands,
            (meshes.add(world_uv(cap_b)), m.accent_foam.clone(), Transform::from_xyz(-0.005, 0.0, 0.0)),
        );
        let hinge_root = le(0.004) + Vec3::Z * hx * chord(0.004);
        let hinge_tip = le(FIN_HEIGHT) + Vec3::Z * hx * chord(FIN_HEIGHT);
        let (a, b) = panel(0.006, FIN_HEIGHT - 0.002, hx + 0.006, 1.0, 0.0, hinge_root);
        let pivot = commands
            .spawn((
                ControlSurfaceVis { plane, drive: Drive::Rudder, axis: (hinge_tip - hinge_root).normalize() },
                Transform::from_translation(hinge_root),
                Visibility::default(),
            ))
            .id();
        let ta = commands.spawn(rt(meshes.add(world_uv(a)), m.surface.clone(), Transform::IDENTITY)).id();
        let tb = commands.spawn(rt(meshes.add(world_uv(b)), m.surface.clone(), Transform::IDENTITY)).id();
        commands.entity(pivot).add_children(&[ta, tb]);
        children.push(pivot);
    }

    // The VTOL's rear rotor, on a mast over the boom: only shown for a plane that has one.
    {
        let rotor = commands
            .spawn((
                RearRotor(plane),
                Transform::from_xyz(0.0, REAR_ROTOR_Y, REAR_ROTOR_Z)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                Visibility::default(),
            ))
            .id();
        let mut parts: Vec<Entity> = Vec::new();
        let bell = meshes.add(loft(&[(0.004, 0.0115, 0.0115, 0.0), (0.026, 0.0115, 0.0115, 0.0)], 0.0, 20, true));
        parts.push(commands.spawn(rt(bell, m.metal.clone(), Transform::IDENTITY)).id());
        let mast = meshes.add(cuboid(Vec3::new(0.009, 0.009, REAR_ROTOR_Y - 0.026)));
        parts.push(
            commands
                .spawn(rt(mast, m.carbon.clone(), Transform::from_xyz(0.0, 0.0, 0.5 * (REAR_ROTOR_Y - 0.026) + 0.026)))
                .id(),
        );
        parts.extend(spawn_rotor(commands, meshes, materials, &m, plane, 2, Vec3::ZERO, Look::T1s));
        commands.entity(rotor).add_children(&parts);
        children.push(rotor);
    }

    // The T1-S is one variant of the plane, hidden for a quadcopter, which has its own.
    let wing = commands.spawn((Variant(plane, Look::T1s), Transform::IDENTITY, Visibility::default())).id();
    commands.entity(wing).add_children(&children);
    let quad = spawn_quad(commands, meshes, materials, &m, plane);
    commands.entity(root).add_children(&[wing, quad]);
    // Only you fly the whoop.
    if plane == 0 {
        let whoop = spawn_whoop(commands, meshes, materials, images, &m, plane);
        commands.entity(root).add_child(whoop);
    }
}

/// The BETAFPV Air65 II (see `whoop`).
fn spawn_whoop(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    m: &Mats,
    plane: usize,
) -> Entity {
    use simulation_aircraft::air65::{LAYOUT, MOTOR_Y};
    let mut look = |colour: Color, rough: f32, metallic: f32| {
        materials.add(StandardMaterial { base_color: colour, perceptual_roughness: rough, metallic, ..default() })
    };
    let (frame, black, board) = (
        look(Color::srgb(0.37, 0.355, 0.34), 0.5, 0.0),
        look(Color::srgb(0.045, 0.045, 0.05), 0.55, 0.0),
        look(Color::srgb(0.03, 0.035, 0.035), 0.4, 0.0),
    );
    let (edge, pad, chip) = (
        look(Color::srgb(0.42, 0.41, 0.10), 0.5, 0.0),
        look(Color::srgb(0.90, 0.78, 0.50), 0.35, 1.0),
        look(Color::srgb(0.17, 0.17, 0.18), 0.35, 0.0),
    );
    let (silver, copper) =
        (look(Color::srgb(0.86, 0.86, 0.87), 0.25, 1.0), look(Color::srgb(0.90, 0.56, 0.38), 0.3, 1.0));
    let (blue, red) = (look(Color::srgb(0.10, 0.30, 0.85), 0.45, 0.0), look(Color::srgb(0.70, 0.08, 0.08), 0.45, 0.0));
    let label = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(whoop::label())),
        perceptual_roughness: 0.35,
        ..default()
    });
    let smoke = materials.add(clear(Color::srgba(0.22, 0.22, 0.24, 0.6)));
    let made_of = |k: whoop::Kind| match k {
        whoop::Kind::Frame => &frame,
        whoop::Kind::Black => &black,
        whoop::Kind::Board => &board,
        whoop::Kind::BoardEdge => &edge,
        whoop::Kind::Pad => &pad,
        whoop::Kind::Chip => &chip,
        whoop::Kind::Silver => &silver,
        whoop::Kind::Copper => &copper,
        whoop::Kind::White => &m.white,
        whoop::Kind::Blue => &blue,
        whoop::Kind::Red => &red,
        whoop::Kind::Label => &label,
        whoop::Kind::Glass => &m.glass,
        whoop::Kind::Smoke => &smoke,
    };
    let root = commands.spawn((Variant(plane, Look::Whoop), Transform::IDENTITY, Visibility::default())).id();
    let mut parts: Vec<Entity> = Vec::new();
    for (kind, mesh) in whoop::body() {
        parts.push(commands.spawn(rt(meshes.add(mesh), made_of(kind).clone(), Transform::IDENTITY)).id());
    }
    let turning: Vec<_> = whoop::rotor().into_iter().map(|(k, mesh)| (k, meshes.add(mesh))).collect();
    for (i, &(x, z, ..)) in LAYOUT.iter().enumerate() {
        // The rotor's axis (local Z) points down.
        let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let motor =
            commands.spawn((Transform::from_xyz(x, MOTOR_Y, z).with_rotation(upright), Visibility::default())).id();
        let rotor = spawn_rotor(commands, meshes, materials, m, plane, i, Vec3::ZERO, Look::Whoop);
        // The bell, the shaft and the hub turn with the blades.
        for (kind, mesh) in &turning {
            let part = (Mesh3d(mesh.clone()), MeshMaterial3d(made_of(*kind).clone()), Transform::IDENTITY);
            let part = if *kind == whoop::Kind::Smoke {
                commands.spawn((part, NotShadowCaster)).id()
            } else {
                commands.spawn((part, RaytracingMesh3d(mesh.clone()))).id()
            };
            commands.entity(rotor[0]).add_child(part);
        }
        commands.entity(motor).add_children(&rotor);
        parts.push(motor);
    }
    commands.entity(root).add_children(&parts);
    root
}

/// Clear plastic. The ray tracer has no transparency, so what is made of it is raster only.
fn clear(colour: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: colour,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.15,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// The DeepSpace Seeker 3: a deadcat quad, from `simulation_aircraft::seeker3`'s layout.
fn spawn_quad(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    m: &Mats,
    plane: usize,
) -> Entity {
    use simulation_aircraft::seeker3::{LAYOUT, MOTOR_Y};
    let root = commands.spawn((Variant(plane, Look::Seeker3), Transform::IDENTITY, Visibility::default())).id();
    let mut parts: Vec<Entity> = Vec::new();
    fn add(
        parts: &mut Vec<Entity>,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mesh: Mesh,
        mat: &Handle<StandardMaterial>,
        t: Transform,
    ) {
        parts.push(commands.spawn(rt(meshes.add(mesh), mat.clone(), t)).id());
    }
    // Two carbon plates with the stack between them, and the pack strapped on top.
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.042, 0.003, 0.100)),
        &m.carbon,
        Transform::from_xyz(0.0, -0.010, 0.0),
    );
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.042, 0.003, 0.100)),
        &m.carbon,
        Transform::from_xyz(0.0, 0.014, 0.0),
    );
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.030, 0.020, 0.036)),
        &m.black,
        Transform::from_xyz(0.0, 0.002, 0.006),
    );
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.032, 0.020, 0.074)),
        &m.black,
        Transform::from_xyz(0.0, 0.026, 0.008),
    );
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.034, 0.004, 0.010)),
        &m.accent,
        Transform::from_xyz(0.0, 0.026, 0.008),
    );
    // The camera on the nose (-Z), tilted up, with its glass.
    let tilt = seeker3_camera();
    add(&mut parts, commands, meshes, cuboid(Vec3::new(0.026, 0.026, 0.024)), &m.black, tilt);
    add(
        &mut parts,
        commands,
        meshes,
        cuboid(Vec3::new(0.016, 0.016, 0.002)),
        &m.glass,
        tilt * Transform::from_xyz(0.0, 0.0, -0.0125),
    );
    // An arm to each motor, the motor standing on it, and the prop on top of that.
    let bell = SmallParts::one(|b| {
        let (foot, top) = ((SEEKER3_ARM_Y + 0.002 - MOTOR_Y) * 1000.0, (SEEKER3_BELL_TOP - MOTOR_Y) * 1000.0);
        let turned = [(0.0, foot), (9.0, foot), (9.5, foot + 1.0), (9.5, top - 1.5), (8.0, top), (0.0, top)];
        b.turned(Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)), 28, &turned);
    });
    let bell = meshes.add(bell);
    for (i, &(x, z, ..)) in LAYOUT.iter().enumerate() {
        let len = (x * x + z * z).sqrt();
        add(&mut parts, commands, meshes, cuboid(Vec3::new(len, 0.004, 0.012)), &m.carbon, seeker3_arm(x, z));
        // Rotated so that the rotor's axis (local Z) points down, about the prop's centre.
        let motor = commands
            .spawn((
                Transform::from_xyz(x, MOTOR_Y, z).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                Visibility::default(),
            ))
            .id();
        let mut on_motor = vec![commands.spawn(rt(bell.clone(), m.metal.clone(), Transform::IDENTITY)).id()];
        on_motor.extend(spawn_rotor(commands, meshes, materials, m, plane, i, Vec3::ZERO, Look::Seeker3));
        commands.entity(motor).add_children(&on_motor);
        parts.push(motor);
    }
    commands.entity(root).add_children(&parts);
    root
}

/// The Seeker 3's camera, looking along its -Z.
fn seeker3_camera() -> Transform {
    Transform::from_xyz(0.0, 0.004, -0.058).with_rotation(Quat::from_rotation_x(0.35))
}

/// The Seeker 3's arm to the motor at (x, z), lying along its X.
fn seeker3_arm(x: f32, z: f32) -> Transform {
    Transform::from_xyz(0.5 * x, SEEKER3_ARM_Y, 0.5 * z).with_rotation(Quat::from_rotation_y((-z).atan2(x)))
}

/// The Seeker 3's arms are level with its bottom plate, with the motors standing on them and the
/// props on top of those (m).
const SEEKER3_ARM_Y: f32 = -0.0085;
const SEEKER3_BELL_TOP: f32 = simulation_aircraft::seeker3::MOTOR_Y - 0.0035;

/// The Seeker 3's 3 inch tri-blades, with 3 inches of pitch.
const SEEKER3_PROP: Prop =
    Prop { radius: simulation_aircraft::seeker3::PROP_RADIUS, hub: 0.006, pitch: 0.076, chord: 0.0135, blades: 3 };
/// The prop drawn on every motor of the T1-S.
const T1S_PROP: Prop = Prop { radius: ROTOR_RADIUS, hub: 0.0095, pitch: 0.09, chord: 0.013, blades: 2 };

/// Which way the prop of `motor` turns about its axis (+Z, away from where it pushes): 1 or -1.
fn turn(look: Look, motor: usize) -> f32 {
    // A quad's axis points down, so counter-clockwise from above is backwards about it.
    let back = match look {
        Look::Whoop => simulation_aircraft::air65::LAYOUT.get(motor).is_some_and(|l| l.3),
        Look::Seeker3 => simulation_aircraft::seeker3::LAYOUT.get(motor).is_some_and(|l| l.3),
        Look::T1s => motor == 1,
    };
    if back { -1.0 } else { 1.0 }
}

/// A propeller spinning on `at`, to be a child of the motor: what turns (first), and the blurred
/// disc. The whoop's hub is a part of its motor (`whoop::rotor`); the others get a spinner here.
fn spawn_rotor(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    m: &Mats,
    plane: usize,
    motor: usize,
    at: Vec3,
    look: Look,
) -> Vec<Entity> {
    let prop = match look {
        Look::Whoop => whoop::PROP,
        Look::Seeker3 => SEEKER3_PROP,
        Look::T1s => T1S_PROP,
    };
    let pivot = commands.spawn((PropVis(plane, motor), Transform::from_translation(at), Visibility::default())).id();
    let blade = meshes.add(blades(&prop, turn(look, motor)));
    let stations: &[(f32, f32, f32, f32)] = match look {
        Look::Whoop => &[],
        // A flat hub.
        Look::Seeker3 => &[(-0.0045, 0.002, 0.002, 0.0), (-0.0042, 0.0052, 0.0052, 0.0), (0.0035, 0.0062, 0.0062, 0.0)],
        Look::T1s => &[(-0.016, 0.001, 0.001, 0.0), (-0.009, 0.0075, 0.0075, 0.0), (0.0, 0.0105, 0.0105, 0.0)],
    };
    if stations.is_empty() {
        // The whoop's blades are clear.
        let plastic = materials.add(clear(Color::srgba(0.80, 0.82, 0.85, 0.42)));
        let blade = commands.spawn((Mesh3d(blade), MeshMaterial3d(plastic), Transform::IDENTITY, NotShadowCaster)).id();
        commands.entity(pivot).add_child(blade);
    } else {
        let ahead = if look == Look::T1s { -0.002 } else { 0.0 };
        let blade = commands.spawn(rt(blade, m.prop.clone(), Transform::from_xyz(0.0, 0.0, ahead))).id();
        let hub = meshes.add(loft(stations, 0.0, 18, look == Look::Seeker3));
        let hub = commands.spawn(rt(hub, m.accent.clone(), Transform::IDENTITY)).id();
        commands.entity(pivot).add_children(&[blade, hub]);
    }
    // Blurred prop disc (raster only, translucent).
    let (colour, solid) = match look {
        Look::Whoop => (Color::srgba(0.62, 0.64, 0.67, 0.0), 0.16),
        _ => (Color::srgba(0.12, 0.12, 0.13, 0.0), 0.4),
    };
    let disc_mat = materials.add(StandardMaterial { perceptual_roughness: 0.6, ..clear(colour) });
    let disc = commands
        .spawn((
            PropDisc(plane, motor, disc_mat.clone(), solid),
            Mesh3d(meshes.add(Circle::new(prop.radius).mesh().build())),
            MeshMaterial3d(disc_mat),
            Transform::from_translation(at + Vec3::new(0.0, 0.0, -0.003)),
        ))
        .id();
    vec![pivot, disc]
}

pub fn sync_plane(
    scene: Res<Scene>,
    mut roots: Query<(&PlaneRoot, &mut Transform)>,
    mut surfaces: Query<(&ControlSurfaceVis, &mut Transform), Without<PlaneRoot>>,
    mut tilts: Query<(&TiltVis, &mut Transform), (Without<PlaneRoot>, Without<ControlSurfaceVis>)>,
    mut rears: Query<(&RearRotor, &mut Transform), (Without<PlaneRoot>, Without<ControlSurfaceVis>, Without<TiltVis>)>,
    mut props: Query<
        (&PropVis, &mut Transform),
        (Without<PlaneRoot>, Without<ControlSurfaceVis>, Without<TiltVis>, Without<RearRotor>),
    >,
    mut variants: Query<
        (&Variant, &mut Transform),
        (Without<PlaneRoot>, Without<ControlSurfaceVis>, Without<TiltVis>, Without<RearRotor>, Without<PropVis>),
    >,
    discs: Query<&PropDisc>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
    mut angles: Local<[[f32; 4]; PLANES]>,
) {
    // Plane 0 is yours; the others are other aircraft (the computer pilots', in a game).
    let state = |plane: usize| scene.vehicles.get(plane).and_then(Option::as_ref);
    for (root, mut t) in &mut roots {
        match state(root.0) {
            Some(s) => {
                t.translation = s.pos;
                t.rotation = s.rot;
            }
            None => t.translation = PARKED,
        }
    }
    for (v, mut t) in &mut variants {
        let look = state(v.0).map_or(Look::T1s, Pose::look);
        t.scale = Vec3::splat(if look == v.1 { 1.0 } else { 1e-4 });
    }
    for (cs, mut t) in &mut surfaces {
        // Surfaces are modelled "trailing edge down = positive"; rotating about an axis
        // pointing roughly +X by a positive angle moves the trailing edge (+Z) down.
        let Some(s) = state(cs.plane) else { continue };
        let d = |i: usize| s.deflection.get(i).copied().unwrap_or(0.0);
        let angle = match cs.drive {
            Drive::Surface(i) => d(i),
            // The V-tail's two panels (4 left, 5 right) both trail down for the elevator, and
            // one down and one up for the rudder (right panel down is yaw right, trailing edge to the
            // left, which is a turn about +Y by a negative angle).
            Drive::Elevator => 0.5 * (d(4) + d(5)),
            Drive::Rudder => -0.5 * (d(5) - d(4)),
        };
        t.rotation = Quat::from_axis_angle(cs.axis, angle);
    }
    for (tv, mut t) in &mut tilts {
        let Some(s) = state(tv.0) else { continue };
        // Tilt is how far the motor has turned from pointing forward, nose-up about +X.
        t.rotation = Quat::from_rotation_x(s.tilt.get(tv.1).copied().unwrap_or(0.0));
    }
    for (r, mut t) in &mut rears {
        // A plane without a third motor has no rear rotor: shrink it to nothing.
        let has = state(r.0).is_some_and(|s| s.spool.len() >= 3);
        t.scale = Vec3::splat(if has { 1.0 } else { 1e-4 });
    }
    for (p, mut t) in &mut props {
        let Some(s) = state(p.0) else { continue };
        // Real rpm would alias at display rate; show a slowed-down spin and let the
        // translucent disc carry the "fast" look.
        let dir = turn(s.look(), p.1);
        let a = &mut angles[p.0][p.1];
        *a = (*a + dir * s.spool.get(p.1).copied().unwrap_or(0.0).sqrt() * 21.0 * time.delta_secs())
            % std::f32::consts::TAU;
        t.rotation = Quat::from_rotation_z(*a);
    }
    for d in &discs {
        let Some(s) = state(d.0) else { continue };
        if let Some(mut m) = materials.get_mut(&d.2) {
            let a = (s.spool.get(d.1).copied().unwrap_or(0.0) * 1.375).clamp(0.0, 1.0) * d.3;
            m.base_color.set_alpha(if s.crashed { 0.0 } else { a });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulation_aircraft::{air65, seeker3};

    /// A quad's motor points up, so its axis (+Z, away from the thrust) points down: a prop that
    /// turns counter-clockwise from above turns backwards about it.
    #[test]
    fn the_quads_props_turn_the_way_their_layouts_say() {
        for (look, layout) in [(Look::Whoop, air65::LAYOUT), (Look::Seeker3, seeker3::LAYOUT)] {
            for (i, &(_, _, _, ccw)) in layout.iter().enumerate() {
                let above = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) * (Vec3::Z * turn(look, i));
                assert_eq!(above.y > 0.0, ccw, "{look:?}'s motor {i}");
            }
        }
    }

    #[test]
    fn the_seeker_3s_camera_looks_up() {
        let look = seeker3_camera().rotation * Vec3::NEG_Z;
        assert!(look.y > 0.2 && look.z < -0.8, "it looks along {look}");
    }

    #[test]
    fn the_seeker_3s_arms_reach_its_motors() {
        for (x, z, ..) in seeker3::LAYOUT {
            let half = 0.5 * Vec2::new(x, z).length();
            let arm = seeker3_arm(x, z);
            let end = [half, -half].map(|h| (arm * Vec3::new(h, 0.0, 0.0)).with_y(0.0).distance(Vec3::new(x, 0.0, z)));
            assert!(end[0].min(end[1]) < 0.001, "the arm to ({x}, {z}) misses it by {end:?}");
        }
    }

    #[test]
    fn the_seeker_3s_props_turn_on_top_of_its_motors() {
        // The blades' lowest point (+Z is down), out where the bell is under them and beyond.
        let low = crate::prop::tests::points(&blades(&SEEKER3_PROP, 1.0)).iter().map(|p| p.z).fold(0.0, f32::max);
        let clear = seeker3::MOTOR_Y - low - SEEKER3_BELL_TOP;
        assert!(clear > 0.0, "the blades cut {clear} m into the motor");
    }
}
