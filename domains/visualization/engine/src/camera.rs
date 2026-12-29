//! Cameras: line-of-sight (pilot on the field), chase, and FPV (nose camera).

use crate::terrain;
use crate::{Look, RenderSettings, Scene, ViewInput};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::{CameraMainTextureUsages, Exposure};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::auto_exposure::{AutoExposure, AutoExposureCompensationCurve};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::{ChromaticAberration, LensDistortion, Vignette};
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::solari::prelude::SolariLighting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CamMode {
    LineOfSight,
    Chase,
    Fpv,
}

impl CamMode {
    pub fn label(self) -> &'static str {
        match self {
            CamMode::LineOfSight => "LINE OF SIGHT",
            CamMode::Chase => "CHASE",
            CamMode::Fpv => "FPV",
        }
    }
}

/// The field of view (degrees) a zoom knob (0 to 1) picks for the line-of-sight camera: from the
/// widest, 55, to the narrowest, 14, which are the limits of the automatic zoom too.
pub fn knob_fov(k: f32) -> f32 {
    55.0 + k.clamp(0.0, 1.0) * (14.0 - 55.0)
}

/// The view a knob (0 to 1) picks, in thirds.
pub fn knob_view(k: f32) -> CamMode {
    if k < 1.0 / 3.0 {
        CamMode::LineOfSight
    } else if k < 2.0 / 3.0 {
        CamMode::Chase
    } else {
        CamMode::Fpv
    }
}

/// The view the radio's view knob picks now, if somebody turned it to another third. Where it
/// stands when the radio is plugged in picks nothing.
fn knob_turned(last: &mut Option<CamMode>, knob: Option<f32>) -> Option<CamMode> {
    let now = knob.map(knob_view);
    let before = std::mem::replace(last, now);
    now.filter(|v| before.is_some_and(|b| b != *v))
}

#[derive(Resource)]
pub struct CamState {
    pub mode: CamMode,
    pub auto_zoom: bool,
    /// Where the radio's view knob was last: it only changes the view when it moves to another
    /// third, so C still works (see `knob_turned`).
    knob_view: Option<CamMode>,
    chase_pos: Vec3,
    fov: f32,
}

impl Default for CamState {
    fn default() -> Self {
        CamState { mode: CamMode::LineOfSight, auto_zoom: true, knob_view: None, chase_pos: Vec3::ZERO, fov: 50.0 }
    }
}

#[derive(Component)]
pub struct MainCamera;

/// The 3D view renders into an offscreen image at `scale` x window resolution, which is
/// shown full-screen behind the HUD. Ray tracing cost scales with pixel count, so this is
/// the main performance knob. With `auto` (the default) the scale follows the frame time to hold
/// [`TARGET_FPS`]; F5 / F6 switch to manual, F7 back to auto. A rasterized view starts at full
/// size and gives up at most [`STRETCHED_MIN_SCALE`] of it.
#[derive(Resource)]
pub struct RenderScale {
    pub scale: f32,
    pub auto: bool,
    pub image: Handle<Image>,
    /// While loading: render a tiny frame so the GPU is free (deactivating the camera
    /// trips Bevy's atmosphere probe, which needs a live view).
    pub suspended: bool,
    /// The camera draws a part of the picture and the rest is rebuilt over time (see `upscale`),
    /// rather than the picture being smaller and stretched. SIM001_UPSCALE=0 turns it off.
    pub upscale: bool,
    /// Nobody looks at the main camera (an app shows the other cameras' pictures): it draws a
    /// tiny picture of the sky. It cannot be turned off, for the same reason as `suspended`.
    pub parked: bool,
}

#[derive(Component)]
struct SceneView;

/// Draw the window's UI (the scene and the HUD over it) into an image of this size instead of
/// the window: for pictures of the whole view that do not need the window on screen (macOS does
/// not draw a window that is covered or on another Space). Insert it before the engine starts.
#[derive(Resource, Clone, Copy)]
pub struct UiOffscreen(pub UVec2);

/// The image that the UI is drawn into with [`UiOffscreen`].
#[derive(Resource, Clone)]
pub struct UiImage(pub Handle<Image>);

pub fn spawn_camera(
    commands: &mut Commands,
    settings: &RenderSettings,
    images: &mut Assets<Image>,
    offscreen: Option<UiOffscreen>,
) {
    use bevy::camera::RenderTarget;
    use bevy::image::ImageSampler;
    use bevy::render::render_resource::TextureFormat;

    let mut target = Image::new_target_texture(1920, 1080, TextureFormat::Bgra8UnormSrgb, None);
    target.sampler = ImageSampler::linear();
    let image = images.add(target);
    let upscale = settings.raytracing && std::env::var("SIM001_UPSCALE").map_or(true, |v| v != "0");
    commands.insert_resource(RenderScale {
        scale: if settings.raytracing { 0.0 } else { 1.0 },
        auto: true,
        image: image.clone(),
        suspended: true,
        upscale,
        parked: false,
    });

    // Window camera: draws the upscaled scene image and the HUD at full resolution.
    let mut ui_camera = commands.spawn((Camera2d, Camera { order: 1, ..default() }, bevy::ui::IsDefaultUiCamera));
    if let Some(UiOffscreen(size)) = offscreen {
        let mut target = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
        target.sampler = ImageSampler::linear();
        let target = images.add(target);
        ui_camera.insert(RenderTarget::Image(target.clone().into()));
        commands.insert_resource(UiImage(target));
    }
    commands.spawn((
        SceneView,
        ImageNode::new(image.clone()),
        Node { position_type: PositionType::Absolute, width: percent(100.0), height: percent(100.0), ..default() },
        GlobalZIndex(i32::MIN),
    ));

    let p = terrain::pilot_pos();
    let mut cam = commands.spawn((
        MainCamera,
        // It draws to an image, so Bevy has to be told whose view the lamps' shadows are for.
        bevy::camera::ShadowLodOrigin,
        Camera3d::default(),
        RenderTarget::Image(image.into()),
        Projection::Perspective(PerspectiveProjection { fov: 50f32.to_radians(), near: 0.05, ..default() }),
        Transform::from_xyz(p.x, 1.7, p.z).looking_at(Vec3::new(0.0, 5.0, -60.0), Vec3::Y),
        scene_look(),
    ));
    if settings.raytracing {
        add_raytracing(&mut cam);
    }
    if upscale {
        // The ray tracer draws a smaller picture (see `RenderScale`) and the full-size one is
        // rebuilt over time, which takes the place of the temporal anti-aliasing.
        cam.remove::<TemporalAntiAliasing>().insert(crate::upscale::TemporalUpscale::default());
    }
}

/// Bevy's auto exposure brings the scene's average to 1.0; a camera brings it to mid grey.
pub const METERING: Handle<AutoExposureCompensationCurve> =
    bevy::asset::uuid_handle!("6f1d2c3e-7a0b-4b8e-9a51-3c0e2d9b7a14");

/// About 2.5 stops down, at every brightness: the average lands on 18% grey.
pub fn metering_curve() -> AutoExposureCompensationCurve {
    let down = -1.5f32;
    AutoExposureCompensationCurve::from_curve(bevy::curve::cubic_splines::LinearSpline::new([
        Vec2::new(-8.0, down),
        Vec2::new(8.0, down),
    ]))
    .expect("a flat line is a curve")
}

/// A camera's standard picture: a little more colour and midtone contrast than the sensor saw.
///
/// In winter it is blue hour, as in an aerial photo of a ski town at dusk: the picture is held
/// down ([`BLUE_HOUR_EXPOSURE`] stops) and a little more saturated, and with the sky's blue fill
/// ([`ambient`]) the snow in the mountain's shadow goes a deep blue and the town's lights glow
/// gold against it. (A cooler white balance would tint the lights too.)
pub fn picture_profile(winter: bool) -> bevy::render::view::ColorGrading {
    let mut g = bevy::render::view::ColorGrading::default();
    g.global.post_saturation = 1.08;
    g.midtones.contrast = 1.03;
    if winter {
        g.global.exposure = BLUE_HOUR_EXPOSURE;
        g.global.post_saturation = 1.15;
    }
    g
}

/// Blue hour's picture: this many stops down from the metered grey. The town's lights are set
/// up to match (`facade`, `glow`); emissive is darkened with the rest.
pub const BLUE_HOUR_EXPOSURE: f32 = -2.4;

/// The light of the sky: by day the atmosphere's (its environment map), and no more; at blue hour
/// a deep blue fill on top, the light of the sky after the sun has left the valley.
pub fn ambient(winter: bool) -> bevy::light::AmbientLight {
    bevy::light::AmbientLight {
        color: BLUE_HOUR_FILL_COLOUR,
        brightness: if winter { BLUE_HOUR_FILL } else { 0.0 },
        affects_lightmapped_meshes: true,
    }
}

/// The blue hour's fill: a cool blue leaning a little to cyan (hue about 215°), with almost no
/// red, so the snow comes out blue and not violet.
pub const BLUE_HOUR_FILL_COLOUR: Color = Color::srgb(0.03, 0.45, 1.0);
/// How bright the blue hour's fill is (cd/m², before the camera's exposure).
pub const BLUE_HOUR_FILL: f32 = 30_000.0;

/// Aerial perspective: far ridges fade into a pale blue haze by day, a deeper blue at blue hour.
pub fn fog(winter: bool) -> DistanceFog {
    let (color, sun, extinction, inscatter) = if winter {
        (
            Color::srgb(0.40, 0.50, 0.70),
            Color::srgba(1.0, 0.80, 0.70, 0.12),
            Color::srgb(0.30, 0.38, 0.56),
            Color::srgb(0.48, 0.58, 0.80),
        )
    } else {
        (
            Color::srgb(0.62, 0.72, 0.85),
            Color::srgba(1.0, 0.95, 0.85, 0.3),
            Color::srgb(0.40, 0.48, 0.60),
            Color::srgb(0.75, 0.83, 0.95),
        )
    };
    DistanceFog {
        color,
        directional_light_color: sun,
        directional_light_exponent: 20.0,
        falloff: FogFalloff::from_visibility_colors(crate::haze::VISIBILITY, extinction, inscatter),
    }
}

/// Sky, exposure, grading and anti-aliasing shared by every camera that renders the scene
/// (the main view and the aircraft's sensor camera), so they look the same.
pub fn scene_look() -> impl Bundle {
    (
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        // Sets the pre-exposure; auto exposure then meters the picture and follows the light.
        Exposure { ev100: 14.0 },
        AutoExposure {
            range: -6.0..=6.0,
            speed_brighten: 1.5,
            speed_darken: 1.5,
            compensation_curve: METERING,
            ..default()
        },
        // A filmic curve, and a camera's standard picture profile on top: highlights roll off to
        // white as on a sensor, and a touch of saturation and midtone contrast, as a camera adds.
        Tonemapping::AgX,
        picture_profile(crate::environment::winter()),
        // The winter sun's shadows reach kilometres: filtered with one hardware sample, every
        // pixel of the valley's floor reads them (they are a mountain's, soft enough).
        if crate::field::long_shadows() {
            bevy::light::ShadowFilteringMethod::Hardware2x2
        } else {
            bevy::light::ShadowFilteringMethod::default()
        },
        // Aerial perspective: far ridges fade into a pale blue haze. Solari does not apply it:
        // ray-traced cameras get `haze::Haze` instead (see `add_raytracing`).
        fog(crate::environment::winter()),
        ambient(crate::environment::winter()),
        crate::clouds::Clouds::default(),
        // A clean lens: a little glow round the sun and bright clouds, not a veil over the shadows.
        Bloom { intensity: 0.06, ..Bloom::NATURAL },
        Msaa::Off,
        TemporalAntiAliasing::default(),
    )
}

/// Lighter ray tracing for the 720p sensor feed: one light sample and one bounce.
pub fn feed_solari_settings() -> SolariLighting {
    SolariLighting { primary_di_samples: 1, secondary_di_samples: 1, max_bounces: 1, ..solari_settings() }
}

/// Solari needs storage access to the main texture and MSAA off.
pub fn add_raytracing(cam: &mut EntityCommands) {
    cam.insert((
        solari_settings(),
        CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
        crate::haze::Haze::default(),
    ));
}

/// A camera placed by hand, for pictures of the scenery: heights are above the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub eye: Vec3,
    pub target: Vec3,
    /// Vertical field of view, degrees.
    pub fov: f32,
}

impl View {
    /// `x,agl,z,tx,tagl,tz[,fov]`: the eye and the point it looks at, each a height above the
    /// ground, and the field of view (default 60 degrees).
    pub fn parse(s: &str) -> Option<View> {
        let n: Vec<f32> = s.split(',').map(|s| s.trim().parse().ok()).collect::<Option<_>>()?;
        (n.len() >= 6).then(|| View {
            eye: Vec3::new(n[0], n[1], n[2]),
            target: Vec3::new(n[3], n[4], n[5]),
            fov: n.get(6).copied().unwrap_or(60.0),
        })
    }

    pub fn transform(&self) -> Transform {
        let gy = |p: Vec3| Vec3::new(p.x, terrain::ground_height(p.x, p.z) + p.y, p.z);
        Transform::from_translation(gy(self.eye)).looking_at(gy(self.target), Vec3::Y)
    }
}

/// When set, the main camera stays at this view.
#[derive(Resource, Default, Clone, Copy)]
pub struct PinnedView(pub Option<View>);

pub fn camera_plugin(app: &mut App) {
    app.init_resource::<PinnedView>()
        .init_resource::<ParkedFrom>()
        .init_resource::<CamState>()
        .add_systems(Update, (update_render_scale, fit_lens));
}

/// Frame rate the automatic render scale aims for.
pub const TARGET_FPS: f32 = 60.0;
const MIN_SCALE: f32 = 0.35;
/// The least scale of a picture that the screen stretches (no temporal upscaling: the raster
/// view). Below it the view gets soft faster than it gets quicker, and a frame that is slow for
/// other reasons than its pixels (the CPU) does not lose more than this.
pub const STRETCHED_MIN_SCALE: f32 = 0.75;

/// Dynamic-resolution state: frame times are averaged over short windows, the scale drops at
/// once when a window misses the target and creeps back up after a while at the target.
#[derive(Default)]
struct AutoScale {
    sum: f32,
    frames: u32,
    /// Windows to ignore after a resize (reallocating the ray-tracing buffers hitches).
    settle: u32,
    /// Seconds spent holding the target since the last change.
    holding: f32,
    /// Scale a probe upwards started from; if the probe misses, go back and wait longer.
    probe_from: Option<f32>,
    hold_off: f32,
}

/// Keeps the offscreen scene image at `scale` x the window's physical size.
fn update_render_scale(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut upscale: Query<&mut crate::upscale::TemporalUpscale, With<MainCamera>>,
    mut rs: ResMut<RenderScale>,
    mut images: ResMut<Assets<Image>>,
    mut auto: Local<AutoScale>,
) {
    let Ok(window) = windows.single() else { return };
    let phys = UVec2::new(window.physical_width(), window.physical_height());
    if phys.x == 0 || phys.y == 0 {
        return;
    }
    if rs.scale <= 0.0 {
        // Starting point for ray tracing: about 1600 pixels across.
        rs.scale = (1600.0 / phys.x as f32).clamp(MIN_SCALE, 1.0);
        // SIM001_SCALE pins it (for timing experiments; above 1 it supersamples, to load the GPU
        // past the display's 60 Hz).
        if let Some(pinned) = std::env::var("SIM001_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
            rs.scale = pinned.clamp(0.1, 2.0);
            rs.auto = false;
        }
    }
    if keys.just_pressed(KeyCode::F5) {
        rs.auto = false;
        rs.scale = (rs.scale - 0.1).max(0.3);
    }
    if keys.just_pressed(KeyCode::F6) {
        rs.auto = false;
        rs.scale = (rs.scale + 0.1).min(1.0);
    }
    if keys.just_pressed(KeyCode::F7) {
        rs.auto = true;
        *auto = AutoScale::default();
    }
    if rs.auto
        && !rs.suspended
        && let Some(scale) = auto_scale(&mut auto, rs.scale, floor(rs.upscale), time.delta_secs())
    {
        rs.scale = scale;
    }
    // With temporal upscaling the picture is always the window's size and the camera draws a
    // part of it; without, the picture itself is smaller and the screen stretches it.
    let want = scene_size(rs.suspended, rs.parked, rs.upscale, rs.scale, phys);
    for mut u in &mut upscale {
        u.scale = rs.scale;
    }
    let handle = rs.image.clone();
    // Only take a mutable borrow when resizing: `get_mut` flags the asset as modified.
    if images.get(&handle).is_some_and(|img| img.size() != want) {
        if let Some(mut img) = images.get_mut(&handle) {
            img.resize(bevy::render::render_resource::Extent3d {
                width: want.x,
                height: want.y,
                depth_or_array_layers: 1,
            });
        }
        auto.settle = 2;
    }
}

/// The size of the main camera's picture. While loading or parked it is tiny; with temporal
/// upscaling it is always the window's size and the camera draws a part of it; without, the
/// picture itself is smaller and the screen stretches it.
fn scene_size(suspended: bool, parked: bool, upscale: bool, scale: f32, phys: UVec2) -> UVec2 {
    if suspended || parked {
        UVec2::new(64, 36)
    } else if upscale {
        phys
    } else {
        (phys.as_vec2() * scale).round().as_uvec2().max(UVec2::splat(64))
    }
}

/// The least scale the automatic render scale goes to: a picture that is upscaled over time can
/// go lower than one the screen stretches.
fn floor(upscale: bool) -> f32 {
    if upscale { MIN_SCALE } else { STRETCHED_MIN_SCALE }
}

/// How far above where it stood a parked camera is (m): no tree is near enough to fall in its
/// shadow cascades.
const PARKED_ABOVE: f32 = 10_000.0;

/// Where the parked main camera stood before it was parked, if it is.
#[derive(Resource, Default)]
pub struct ParkedFrom(pub Option<Vec3>);

/// Takes a camera far up into the sky, looking up: nothing to draw, nor to cast a shadow into its
/// view. Returns where it stood.
fn park(t: &mut Transform) -> Vec3 {
    let from = t.translation;
    t.translation = from + Vec3::Y * PARKED_ABOVE;
    t.look_at(t.translation + Vec3::Y, Vec3::Z);
    from
}

/// Before [`update_camera`]: a parked main camera is back where it stood, for the camera to move
/// on from there.
pub fn unpark_main_camera(from: Res<ParkedFrom>, mut cam: Query<&mut Transform, With<MainCamera>>) {
    if let Some(at) = from.0 {
        for mut t in &mut cam {
            t.translation = at;
        }
    }
}

/// After [`update_camera`]: a parked main camera is far up, looking up; [`ParkedFrom`] says where
/// it stood.
pub fn park_main_camera(
    rs: Res<RenderScale>,
    mut from: ResMut<ParkedFrom>,
    mut cam: Query<&mut Transform, With<MainCamera>>,
) {
    from.0 = None;
    if rs.parked {
        for mut t in &mut cam {
            from.0 = Some(park(&mut t));
        }
    }
}

/// One step of the dynamic-resolution controller; returns a new scale when it changes.
/// Ray-tracing cost goes with pixel count, i.e. with scale squared.
fn auto_scale(a: &mut AutoScale, scale: f32, min: f32, dt: f32) -> Option<f32> {
    const WINDOW: f32 = 0.5;
    let target = 1.0 / TARGET_FPS;
    a.sum += dt;
    a.frames += 1;
    a.hold_off = (a.hold_off - dt).max(0.0);
    if a.sum < WINDOW {
        return None;
    }
    let mean = a.sum / a.frames as f32;
    (a.sum, a.frames) = (0.0, 0);
    if a.settle > 0 {
        a.settle -= 1;
        return None;
    }
    if mean > target * 1.1 {
        a.holding = 0.0;
        if let Some(from) = a.probe_from.take() {
            // The last step up was too much: go back and leave it there for a while.
            a.hold_off = 30.0;
            return Some(from);
        }
        let next = (scale * (target / mean).sqrt() * 0.97).clamp(min, 1.0).max(scale * 0.75);
        return (next < scale - 0.005).then_some(next);
    }
    a.probe_from = None;
    // Well under the target (a faster display, or load went away): step up straight away.
    if mean < target * 0.8 {
        let next = (scale * (target / mean).sqrt() * 0.95).min(scale * 1.15).min(1.0);
        return (next > scale + 0.005).then_some(next);
    }
    // At the target (vsync hides any headroom): probe upwards now and then.
    a.holding += WINDOW;
    if a.holding >= 4.0 && a.hold_off <= 0.0 && scale < 1.0 {
        a.holding = 0.0;
        a.probe_from = Some(scale);
        return Some((scale * 1.06).min(1.0));
    }
    None
}
pub fn update_camera(
    time: Res<Time>,
    mut input: ResMut<ViewInput>,
    scene: Res<Scene>,
    mut cs: ResMut<CamState>,
    pinned: Res<PinnedView>,
    mut cam: Query<(&mut Transform, &mut Projection), With<MainCamera>>,
) {
    if std::mem::take(&mut input.cycle) {
        cs.mode = match cs.mode {
            CamMode::LineOfSight => CamMode::Chase,
            CamMode::Chase => CamMode::Fpv,
            CamMode::Fpv => CamMode::LineOfSight,
        };
    }
    if std::mem::take(&mut input.toggle_auto_zoom) {
        cs.auto_zoom = !cs.auto_zoom;
    }
    if let Some(v) = knob_turned(&mut cs.knob_view, input.view_knob) {
        cs.mode = v;
    }
    let (pos, rot) = scene.vehicles[0].as_ref().map_or((Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY), |p| (p.pos, p.rot));
    // The whoop is a tenth of the planes' size, and the Seeker 3 a fifth: the cameras sit closer.
    let kind = scene.vehicles[0].as_ref().map_or(Look::T1s, |p| p.look());
    let dt = time.delta_secs().min(0.1);
    let Ok((mut t, mut proj)) = cam.single_mut() else { return };

    let target_fov = match cs.mode {
        CamMode::LineOfSight => {
            let eye = terrain::pilot_stand().pos + Vec3::Y * 1.7;
            t.translation = eye;
            let look = pos - eye;
            if look.length() > 0.5 {
                t.look_at(pos, Vec3::Y);
            } else {
                t.look_at(eye + Vec3::NEG_Z, Vec3::Y);
            }
            if let Some(k) = input.zoom_knob {
                knob_fov(k)
            } else if cs.auto_zoom {
                let span: f32 = match kind {
                    Look::Whoop => 1.0,
                    Look::Seeker3 => 1.6,
                    Look::T1s => 5.0,
                };
                // Keep the plane at a comfortable apparent size, like your eyes "zooming" in.
                (2.0 * (span / look.length().max(1.0)).atan()).to_degrees().clamp(14.0, 55.0)
            } else {
                55.0
            }
        }
        CamMode::Chase => {
            let fwd = rot * Vec3::NEG_Z;
            let flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
            let (behind, above, clear, over) = match kind {
                Look::Whoop => (0.7, 0.25, 0.1, 0.05),
                Look::Seeker3 => (1.2, 0.4, 0.15, 0.08),
                Look::T1s => (3.2, 0.9, 0.3, 0.2),
            };
            let desired = pos - flat * behind + Vec3::Y * above;
            if cs.chase_pos == Vec3::ZERO || cs.chase_pos.distance(desired) > 50.0 {
                cs.chase_pos = desired;
            }
            let k = 1.0 - (-dt * 5.0).exp();
            cs.chase_pos = cs.chase_pos.lerp(desired, k);
            let ground = terrain::ground_height(cs.chase_pos.x, cs.chase_pos.z) + clear;
            cs.chase_pos.y = cs.chase_pos.y.max(ground);
            // Indoors it stays on this side of the walls.
            cs.chase_pos = crate::clubhouse::in_sight(pos, cs.chase_pos);
            t.translation = cs.chase_pos;
            t.look_at(pos + Vec3::Y * over, Vec3::Y);
            60.0
        }
        CamMode::Fpv => {
            // Nose camera, tilted up 20°, as on a typical FPV setup.
            let nose = match kind {
                Look::Whoop => Vec3::new(0.0, 0.012, -0.022),
                Look::Seeker3 => Vec3::new(0.0, 0.006, -0.074),
                Look::T1s => Vec3::new(0.0, 0.016, -0.27),
            };
            t.translation = pos + rot * nose;
            t.rotation = rot * Quat::from_rotation_x(20f32.to_radians());
            // ~120° diagonal on 16:9 is roughly 75° vertical.
            75.0
        }
    };
    // A pinned view (SIM001_VIEW, or a capture) wins over the pilot's.
    let mut target_fov = target_fov;
    if let Some(v) = pinned.0.or_else(|| std::env::var("SIM001_VIEW").ok().and_then(|v| View::parse(&v))) {
        *t = v.transform();
        target_fov = v.fov;
        cs.fov = target_fov;
    }
    cs.fov += (target_fov - cs.fov) * (1.0 - (-dt * 4.0).exp());
    if let Projection::Perspective(p) = &mut *proj {
        p.fov = cs.fov.to_radians();
        p.near = if cs.mode == CamMode::Fpv { 0.01 } else { 0.05 };
    }
}

/// The FPV camera's lens and sensor: a small wide-angle lens, and a small sensor whose shutter is
/// open for part of each frame (what moves fast smears) and whose picture has a grain.
#[derive(Bundle, Clone)]
pub struct Lens {
    pub bend: LensDistortion,
    pub corners: Vignette,
    pub fringe: ChromaticAberration,
    pub sensor: crate::sensor::Sensor,
}

/// The lens of the view `mode`: the nose camera has one, the others are clean.
pub fn lens(mode: CamMode) -> Option<Lens> {
    (mode == CamMode::Fpv).then(|| Lens {
        // A small wide-angle FPV lens: straight lines bow outwards, and the stretched edges are
        // cropped off.
        bend: LensDistortion { intensity: 0.22, scale: 1.08, ..default() },
        corners: Vignette { intensity: 0.45, radius: 0.85, smoothness: 3.0, ..default() },
        fringe: ChromaticAberration { intensity: 0.012, ..default() },
        sensor: crate::sensor::Sensor::fpv(),
    })
}

/// The main camera wears the lens of the pilot's view (none for a view pinned for a picture).
fn fit_lens(
    mut commands: Commands,
    cs: Res<CamState>,
    pinned: Res<PinnedView>,
    cam: Query<(Entity, Has<LensDistortion>), With<MainCamera>>,
) {
    let want = if pinned.0.is_some() { None } else { lens(cs.mode) };
    for (e, has) in &cam {
        match (&want, has) {
            (Some(l), false) => {
                commands.entity(e).insert(l.clone());
            }
            (None, true) => {
                commands.entity(e).remove::<Lens>();
            }
            _ => {}
        }
    }
}

/// ReSTIR shares light samples between pixels and frames. It costs about 40% more per frame and
/// removes the speckle on shaded surfaces, which is worth more than the pixels it costs when the
/// resolution is made up by the upscaler. SIM001_RESTIR=0 turns it off.
fn restir_enabled(setting: Option<&str>) -> bool {
    setting != Some("0")
}

/// Solari tuned for an outdoor scene lit by one sun plus the sky. The defaults (8 direct-light
/// samples, 3 bounces, 15 cm cache cells) target interiors with many lights. Each value can be
/// overridden with an env var (SIM001_DI, SIM001_DI2, SIM001_BOUNCES, SIM001_CELL) for experiments.
fn solari_settings() -> SolariLighting {
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok());
    let defaults = SolariLighting::default();
    SolariLighting {
        restir: restir_enabled(std::env::var("SIM001_RESTIR").ok().as_deref()),
        primary_di_samples: env("SIM001_DI").map(|v| v as u32).unwrap_or(2),
        secondary_di_samples: env("SIM001_DI2").map(|v| v as u32).unwrap_or(1),
        max_bounces: env("SIM001_BOUNCES").map(|v| v as u32).unwrap_or(2),
        world_cache_position_base_cell_size: env("SIM001_CELL").unwrap_or(0.4),
        world_cache_max_temporal_samples: env("SIM001_WC_TEMPORAL")
            .unwrap_or(defaults.world_cache_max_temporal_samples),
        world_cache_direct_light_sample_count: env("SIM001_WC_DI")
            .map(|v| v as u32)
            .unwrap_or(defaults.world_cache_direct_light_sample_count),
        world_cache_cell_updates_soft_target: env("SIM001_WC_UPDATES")
            .map(|v| v as u32)
            .unwrap_or(defaults.world_cache_cell_updates_soft_target),
        world_cache_max_gi_ray_distance: 120.0,
        ..defaults
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of frames at `ms` each, through the controller; the scale it gives, if any.
    fn half_second_at(a: &mut AutoScale, scale: f32, min: f32, ms: f32) -> Option<f32> {
        let mut out = None;
        for _ in 0..(500.0 / ms).ceil() as usize {
            out = auto_scale(a, out.unwrap_or(scale), min, ms / 1000.0).or(out);
        }
        out
    }

    #[test]
    fn a_slow_raster_view_gives_up_pixels_but_not_below_its_floor() {
        let mut a = AutoScale::default();
        // 20 ms a frame at full size (the field from the pilot box on an M1 Max): it gets smaller.
        let s = half_second_at(&mut a, 1.0, floor(false), 20.0).expect("it scales down");
        assert!((STRETCHED_MIN_SCALE..1.0).contains(&s), "{s}");
        // However slow (a frame held up by the CPU), it stops at the floor.
        let mut scale = s;
        for _ in 0..20 {
            scale = half_second_at(&mut a, scale, floor(false), 40.0).unwrap_or(scale);
        }
        assert_eq!(scale, STRETCHED_MIN_SCALE);
    }

    #[test]
    fn an_upscaled_view_can_go_lower_than_a_stretched_one() {
        assert!(floor(true) < floor(false));
        assert_eq!(floor(true), MIN_SCALE);
    }

    #[test]
    fn a_parked_camera_draws_a_tiny_picture() {
        let phys = UVec2::new(2560, 1440);
        assert_eq!(scene_size(false, true, false, 1.0, phys), UVec2::new(64, 36));
        assert_eq!(scene_size(false, false, false, 1.0, phys), phys);
        assert_eq!(scene_size(true, false, false, 1.0, phys), UVec2::new(64, 36), "loading");
    }

    #[test]
    fn a_parked_camera_looks_straight_up_from_far_above_where_it_was() {
        let mut t = Transform::from_xyz(10.0, 1.7, -5.0).looking_at(Vec3::new(0.0, 5.0, -60.0), Vec3::Y);
        let from = park(&mut t);
        assert!(t.forward().y > 0.999, "{:?}", t.forward());
        assert_eq!(from, Vec3::new(10.0, 1.7, -5.0), "where it was, for the grass");
        // So high that no tree falls in its shadow cascades.
        assert!(t.translation.y > from.y + 5000.0, "{}", t.translation);
        assert_eq!(t.translation.xz(), from.xz());
    }

    /// The ray tracer's samples are few, and without ReSTIR (which shares them between pixels and
    /// frames) the shade of a wall or a wing is binary noise: each pixel sees the bright sky or
    /// does not. It is on unless asked off.
    #[test]
    fn the_ray_tracer_shares_its_samples_unless_asked_not_to() {
        assert!(restir_enabled(None));
        assert!(restir_enabled(Some("1")));
        assert!(!restir_enabled(Some("0")));
        assert!(restir_enabled(Some("on")), "anything but 0 leaves it on");
    }
    use bevy::render::view::ColorGrading;

    /// The view should look like a camera's picture, not a painting: a filmic curve that rolls
    /// highlights off towards white, and an exposure that follows the light. A camera's standard
    /// picture profile (an action camera's, a phone's) adds a little saturation and contrast to
    /// what the sensor saw, so the view does too, but only a little: more reads as a cartoon.
    #[test]
    fn the_scene_looks_like_a_photo() {
        let mut world = World::new();
        let e = world.spawn(scene_look()).id();
        assert_eq!(world.get::<Tonemapping>(e), Some(&Tonemapping::AgX));
        let g = world.get::<ColorGrading>(e).expect("a colour grading");
        let saturation = g.global.post_saturation;
        assert!(saturation > 1.0 && saturation <= 1.12, "saturation {saturation}");
        let contrast = g.midtones.contrast;
        assert!(contrast > 1.0 && contrast <= 1.06, "contrast {contrast}");
        for s in [&g.shadows, &g.highlights] {
            assert_eq!((s.contrast, s.saturation), (1.0, 1.0), "only the midtones are graded");
        }
        assert!(world.get::<AutoExposure>(e).is_some(), "the exposure follows the light");
    }

    /// The nose camera is an FPV camera: a wide lens that bows straight lines outwards (barrel
    /// distortion), darkens the corners and fringes edges with a little colour, as the pictures
    /// in a pilot's goggles do. The other views are a person's eyes and a good camera: none of it.
    #[test]
    fn the_nose_camera_has_an_fpv_lens() {
        let Lens { bend, corners, fringe, .. } = lens(CamMode::Fpv).expect("the nose camera has a lens");
        assert!(bend.intensity > 0.1 && bend.intensity < 0.5, "barrel distortion {}", bend.intensity);
        assert!(bend.scale > 1.0, "the bowed edges are cropped, not stretched");
        assert!(corners.intensity > 0.0 && corners.intensity <= 0.6, "vignette {}", corners.intensity);
        assert!(fringe.intensity > 0.0 && fringe.intensity <= 0.03, "colour fringes {}", fringe.intensity);
        assert!(lens(CamMode::LineOfSight).is_none());
        assert!(lens(CamMode::Chase).is_none());
    }

    /// The nose camera's shutter is open for part of each frame: what moves fast across the
    /// picture smears along its path, as in a real FPV video, but a still scene stays sharp.
    #[test]
    fn the_nose_camera_smears_what_moves_fast() {
        let s = lens(CamMode::Fpv).expect("the nose camera has a lens").sensor;
        assert!(
            (1.0 / 250.0..=1.0 / 60.0).contains(&s.exposure),
            "the shutter is open for 1/{:.0} s",
            1.0 / s.exposure
        );
        assert!(s.samples >= 2, "{} samples each way: a smear, not a few ghosts", s.samples);
    }

    /// A clean lens glows a little round the sun and bright clouds, but it doesn't lay a veil
    /// over the whole picture: shadows stay dark.
    #[test]
    fn the_lens_glows_but_does_not_veil_the_picture() {
        let mut world = World::new();
        let e = world.spawn(scene_look()).id();
        let bloom = world.get::<Bloom>(e).expect("a glow");
        assert!(bloom.intensity > 0.0 && bloom.intensity <= 0.08, "bloom {}", bloom.intensity);
    }

    /// The summer valley keeps its daylight picture: its grading and its pale haze as they were.
    #[test]
    fn summer_keeps_its_daylight_picture() {
        let g = picture_profile(false);
        assert_eq!((g.global.exposure, g.global.temperature), (0.0, 0.0));
        assert_eq!((g.global.post_saturation, g.midtones.contrast), (1.08, 1.03));
        let f = fog(false);
        assert_eq!(f.color, Color::srgb(0.62, 0.72, 0.85));
        assert_eq!(f.directional_light_color, Color::srgba(1.0, 0.95, 0.85, 0.3));
        let mut world = World::new();
        let e = world.spawn(scene_look()).id();
        assert_eq!(
            world.get::<bevy::render::view::ColorGrading>(e).unwrap().global.exposure,
            0.0,
            "the tests are summer"
        );
    }

    /// Winter is blue hour: the picture held down, a deep blue fill from the sky (none in
    /// summer), the haze a deeper blue, with blue well over red in it.
    #[test]
    fn winter_is_blue_hour() {
        let g = picture_profile(true);
        assert!((-3.0..=-1.5).contains(&g.global.exposure), "{} stops", g.global.exposure);
        let (day, dusk) = (ambient(false), ambient(true));
        assert_eq!(day.brightness, 0.0, "the summer sky's light is the atmosphere's alone");
        let fill = dusk.color.to_linear();
        assert!(dusk.brightness > 0.0 && fill.blue > 4.0 * fill.green && fill.green > fill.red, "{fill:?}");
        let (day, dusk) = (fog(false).color.to_linear(), fog(true).color.to_linear());
        assert!(dusk.blue > 1.6 * dusk.red, "the haze {dusk:?} is not blue");
        assert!(dusk.blue < day.blue && dusk.red < 0.7 * day.red, "the haze {dusk:?} is not deeper than {day:?}");
    }

    /// The hue (degrees) of a linear colour, as it shows in the picture.
    pub(crate) fn hue(linear: Vec3) -> f32 {
        let c = Color::linear_rgb(linear.x, linear.y, linear.z);
        bevy::color::Hsla::from(c).hue
    }

    /// Snow in the mountain's shadow at blue hour is a cool blue leaning a little to cyan (hue
    /// about 205° to 230°), not violet: white snow under the blue fill, after the picture's
    /// saturation, which pulls each channel away from the grey of its luminance.
    #[test]
    fn shaded_snow_at_blue_hour_is_blue_not_violet() {
        let fill = BLUE_HOUR_FILL_COLOUR.to_linear();
        let snow = Vec3::new(fill.red, fill.green, fill.blue) * 0.9;
        let lum = snow.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let s = picture_profile(true).global.post_saturation;
        let seen = (Vec3::splat(lum) + (snow - Vec3::splat(lum)) * s).max(Vec3::ZERO);
        let h = hue(seen);
        assert!((205.0..=230.0).contains(&h), "the shaded snow's hue is {h:.0} deg");
        assert!(s <= 1.2, "saturation {s} pushes the blue toward violet");
    }

    /// P1 zooms the line-of-sight camera: all the way down is the widest view, all the way up the
    /// narrowest, the same range the automatic zoom works in.
    #[test]
    fn the_zoom_knob_runs_from_wide_to_narrow() {
        assert_eq!(knob_fov(0.0), 55.0);
        assert_eq!(knob_fov(1.0), 14.0);
        assert!(knob_fov(0.5) < 55.0 && knob_fov(0.5) > 14.0);
        assert_eq!(knob_fov(-3.0), 55.0, "out of range is clamped");
    }

    /// P2 picks the view in thirds: line of sight, chase, then the nose camera.
    #[test]
    fn a_view_parses_with_and_without_its_field_of_view() {
        let v = View::parse("1,2,3,4,5,6").unwrap();
        assert_eq!((v.eye, v.target, v.fov), (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0), 60.0));
        assert_eq!(View::parse("1,2,3,4,5,6,30").unwrap().fov, 30.0);
        assert_eq!(View::parse("1,2,3"), None);
        assert_eq!(View::parse("a,b,c,d,e,f"), None);
    }

    /// The sim starts in the pilot's view, wherever P2 was left; only turning it changes the view.
    #[test]
    fn a_view_knob_that_nobody_turned_leaves_the_view() {
        let mut last = None;
        assert_eq!(knob_turned(&mut last, Some(1.0)), None, "plugged in, all the way up");
        assert_eq!(knob_turned(&mut last, Some(0.9)), None, "the same third");
        assert_eq!(knob_turned(&mut last, Some(0.5)), Some(CamMode::Chase));
        assert_eq!(knob_turned(&mut last, Some(0.5)), None, "so that C still works");
        assert_eq!(knob_turned(&mut last, None), None, "unplugged");
        assert_eq!(knob_turned(&mut last, Some(1.0)), None, "plugged in again");
        assert_eq!(knob_turned(&mut last, Some(0.0)), Some(CamMode::LineOfSight));
    }

    #[test]
    fn the_view_knob_picks_a_view_in_thirds() {
        assert_eq!(knob_view(0.0), CamMode::LineOfSight);
        assert_eq!(knob_view(0.32), CamMode::LineOfSight);
        assert_eq!(knob_view(0.5), CamMode::Chase);
        assert_eq!(knob_view(0.68), CamMode::Fpv);
        assert_eq!(knob_view(1.0), CamMode::Fpv);
    }
}
