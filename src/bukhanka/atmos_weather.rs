use std::collections::BTreeMap;

use bevy::light::VolumetricFog;
use bevy::prelude::*;
use bevy_atmos::weather::Weather;
use bevy_atmos::{AtmosCamera, AtmosPlugin, LookSet, knobs};

use super::engine_sim::EngineSimState;
use super::environment::on_garage_pad;
use super::i18n::LocKey;

/// The player camera's volumetric settings.
pub fn camera_volumetrics() -> VolumetricFog {
    VolumetricFog {
        ambient_color: Color::srgb(0.76, 0.82, 0.90),
        ambient_intensity: 0.05,
        jitter: 0.5,
        // Each step looks up the shadow maps of the sun and the lamps for every pixel: 28 steps cost
        // some 5 ms more in the garage, for a picture that cannot be told from this one.
        step_count: 16,
    }
}

/// Dynamic weather presets driven through `bevy_atmos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum WeatherPreset {
    #[default]
    Clear,
    Overcast,
    FoggyMorning,
    Rain,
    Snowfall,
}

impl WeatherPreset {
    pub fn key(self) -> LocKey {
        match self {
            Self::Clear => LocKey::WeatherClear,
            Self::Overcast => LocKey::WeatherOvercast,
            Self::FoggyMorning => LocKey::WeatherFoggyMorning,
            Self::Rain => LocKey::WeatherRain,
            Self::Snowfall => LocKey::WeatherSnowfall,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Clear => Self::Overcast,
            Self::Overcast => Self::FoggyMorning,
            Self::FoggyMorning => Self::Rain,
            Self::Rain => Self::Snowfall,
            Self::Snowfall => Self::Clear,
        }
    }
}

/// Live graphics, time-of-day, and weather control state shared with the pause menu.
#[derive(Resource, Clone, Debug)]
pub struct AtmosControlState {
    pub hour: f32,
    pub time_speed: f32,
    pub preset: WeatherPreset,
    /// Whether `preset` was chosen: otherwise the sky is the look's own, whatever it says.
    pub weather_chosen: bool,
    pub ssao_enabled: bool,
    pub fog_enabled: bool,
    pub shadows_enabled: bool,
    pub wetness: f32,
    pub dirty: bool,
    /// `time.hour` is set only to move the clock. It is released once the clock is there, because
    /// while it is set the clock cannot run.
    pub hour_held: bool,
    /// Haze distance and shaft strength from before the fog was switched off.
    pub fog_before: Option<(f32, f32)>,
    /// The contact shadow knob from before shadows were switched off.
    pub contact_before: Option<f32>,
}

impl Default for AtmosControlState {
    fn default() -> Self {
        Self {
            hour: 10.5,
            time_speed: 6.0,
            preset: WeatherPreset::Clear,
            weather_chosen: false,
            ssao_enabled: true,
            fog_enabled: true,
            shadows_enabled: true,
            wetness: 0.0,
            // Nothing to apply at startup: the look file and the seeds already describe it.
            dirty: false,
            hour_held: true,
            fog_before: None,
            contact_before: None,
        }
    }
}

/// How wet the van's paint is, 0..1. The weather's own wetness is that of the open ground, which
/// would soak a van standing under the garage roof.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct VanWetness(pub f32);

/// A minute of rain soaks the paint; it takes three to dry. Nothing falls on the garage pad.
pub fn van_wetness_step(wet: f32, rain: f32, position: Vec3, dt: f32) -> f32 {
    let rained_on = rain > 0.05 && !on_garage_pad(position.x, position.z);
    let rate = if rained_on { 1.0 / 60.0 } else { -1.0 / 180.0 };
    (wet + rate * dt).clamp(0.0, 1.0)
}

fn soak_the_van(
    time: Res<Time>,
    weather: Res<Weather>,
    sim: Res<EngineSimState>,
    mut van: ResMut<VanWetness>,
) {
    let next = van_wetness_step(van.0, weather.rain, sim.veh_pos, time.delta_secs());
    if next != van.0 {
        van.0 = next;
    }
}

/// Stores original dry roughness/color on Bukhanka exterior materials so rain wets them smoothly.
#[derive(Component, Clone, Copy)]
pub struct RainReactiveSurface {
    pub base_roughness: f32,
    pub base_clearcoat: f32,
    pub base_clearcoat_rough: f32,
    pub base_color: LinearRgba,
}

/// Wraps local `bevy_atmos` (ported to Bevy 0.20.1) for sky, sun/moon, clouds, fog, rain & wet gloss.
pub struct AtmosWeatherPlugin;

impl Plugin for AtmosWeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AtmosControlState>()
            .init_resource::<VanWetness>()
            .add_plugins(AtmosPlugin::new("bukhanka_yard", "looks"))
            .add_systems(Startup, seed_atmos_knobs)
            .add_systems(
                Update,
                (
                    sync_controls_to_atmos.before(LookSet),
                    release_clock.after(LookSet),
                    apply_fog_toggle.after(LookSet),
                    (soak_the_van, sync_rain_gloss_on_bukhanka).chain(),
                    apply_graphics_toggles,
                ),
            );
    }
}

/// The game's own look, for every knob that neither a saved look nor the editor has set.
const LOOK_DEFAULTS: &[(&str, f32)] = &[
    // Disable auto water detection so oil/coolant spills aren't converted into rivers/lakes.
    ("water.auto", 0.0),
    ("water.guess", 0.0),
    ("water.replace", 0.0),
    // SSR off by default for stable forward performance across GPUs; SSAO & contact shadows on.
    ("ssr.enabled", 0.0),
    ("rain.shelter", 1.0),
    ("time.latitude", 50.0),
    ("time.hour", 10.5),
    ("time.speed", 6.0),
    ("clouds.quality", 2.0),
    ("sky.cover", 0.28),
    ("sky.brightness", 1.0),
    ("fog.distance", 240.0),
    ("shafts.strength", 0.85),
    // Atmos replaces the camera's VolumetricFog when its step count differs from this.
    ("shafts.steps", 16.0),
    ("shadows.contact", 1.0),
    ("shadows.distance", 110.0),
    ("shadows.cascades", 4.0),
    ("ssao.enabled", 1.0),
    ("ssao.direct", 0.65),
    ("ssao.contrast", 1.45),
];

fn seed_atmos_knobs() {
    seed_knobs(LOOK_DEFAULTS);
}

fn seed_knobs(defaults: &[(&str, f32)]) {
    for &(name, value) in defaults {
        if !knobs::is_set(name) {
            knobs::set(name, Some(value));
        }
    }
}

pub fn apply_weather_preset(ctrl: &mut AtmosControlState, preset: WeatherPreset) {
    (ctrl.preset, ctrl.weather_chosen) = (preset, true);
    // The new weather brings its own fog.
    ctrl.fog_before = None;
    if preset == WeatherPreset::FoggyMorning {
        ctrl.hour = 6.4;
    }
    ctrl.dirty = true;
}

/// Moves the clock. The rest of the look stays as it is, which a weather preset would not leave it.
pub fn set_hour(ctrl: &mut AtmosControlState, hour: f32) {
    ctrl.hour = hour;
    ctrl.hour_held = true;
    knobs::set("time.hour", Some(hour));
    knobs::set("time.speed", Some(ctrl.time_speed));
}

/// What a weather turns, the fog and the clock apart.
const WEATHER_KNOBS: [&str; 5] = ["sky.cover", "sky.darkness", "weather.rain", "weather.snow", "sun.brightness"];

/// Gives up the chosen weather and hour: the sky, the haze and the clock go to what `saved`, the
/// look's file, says, and where it says nothing to the game's own, as the next start would have
/// them. `fog` is the player's own switch, which stays.
pub fn restore_look(ctrl: &mut AtmosControlState, saved: &BTreeMap<String, f32>, fog: Option<bool>) {
    let of = |name: &str| {
        saved.get(name).copied().or_else(|| LOOK_DEFAULTS.iter().find(|(n, _)| *n == name).map(|d| d.1))
    };
    for name in WEATHER_KNOBS {
        knobs::set(name, of(name));
    }
    (ctrl.preset, ctrl.dirty, ctrl.weather_chosen) = (WeatherPreset::default(), false, false);

    let haze = (of("fog.distance").unwrap_or(0.0), of("shafts.strength").unwrap_or(0.0));
    let hazy = haze.0 > 0.0 || haze.1 > 0.0;
    ctrl.fog_enabled = fog.unwrap_or(hazy);
    // Switched off, the look's haze is kept for when the fog comes back.
    ctrl.fog_before = (!ctrl.fog_enabled && hazy).then_some(haze);
    let (distance, shafts) = match (ctrl.fog_enabled, hazy) {
        (false, _) => (0.0, 0.0),
        (true, true) => haze,
        (true, false) => fog_of(ctrl.preset),
    };
    knobs::set("fog.distance", Some(distance));
    knobs::set("shafts.strength", Some(shafts));

    ctrl.time_speed = of("time.speed").unwrap_or(ctrl.time_speed);
    set_hour(ctrl, of("time.hour").unwrap_or(ctrl.hour));
}

/// How far the haze lets the eye see, and how strong the shafts of light are, in each weather.
fn fog_of(preset: WeatherPreset) -> (f32, f32) {
    match preset {
        WeatherPreset::Clear => (260.0, 0.85),
        WeatherPreset::Overcast => (130.0, 0.25),
        WeatherPreset::FoggyMorning => (38.0, 1.45),
        WeatherPreset::Rain => (72.0, 0.35),
        WeatherPreset::Snowfall => (95.0, 0.30),
    }
}

/// Fog is the haze and the shafts together. Switching it back on gives what there was before.
pub fn set_fog(ctrl: &mut AtmosControlState, on: bool) {
    ctrl.fog_enabled = on;
    let (distance, shafts) = if on {
        ctrl.fog_before.take().unwrap_or(fog_of(ctrl.preset))
    } else {
        let now = (knobs::get("fog.distance", 0.0), knobs::get("shafts.strength", 0.0));
        ctrl.fog_before = (now.0 > 0.0 || now.1 > 0.0).then_some(now);
        (0.0, 0.0)
    };
    knobs::set("fog.distance", Some(distance));
    knobs::set("shafts.strength", Some(shafts));
}

/// The atmosphere puts contact shadows back on whenever a knob of its shadows changes, so the knob
/// has to say no as well.
pub fn set_contact_shadows(ctrl: &mut AtmosControlState, on: bool) {
    let knob = if on {
        ctrl.contact_before.take().unwrap_or(1.0)
    } else {
        // Off already, as a look saved without shadows has it, is nothing to give back.
        ctrl.contact_before = Some(knobs::get("shadows.contact", 1.0)).filter(|&v| v >= 0.5);
        0.0
    };
    knobs::set("shadows.contact", Some(knob));
}

pub(crate) fn sync_controls_to_atmos(
    mut ctrl: ResMut<AtmosControlState>,
    weather: Res<Weather>,
    tod: Res<bevy_atmos::time::TimeOfDay>,
) {
    ctrl.wetness = weather.wetness;
    if !ctrl.dirty {
        // Keep clock readout synced when time advances naturally.
        if ctrl.time_speed > 0.0 {
            ctrl.hour = tod.hours;
        }
        return;
    }
    ctrl.dirty = false;

    knobs::set("time.hour", Some(ctrl.hour.rem_euclid(24.0)));
    knobs::set("time.speed", Some(ctrl.time_speed));
    ctrl.hour_held = true;

    let (cover, darkness, rain, snow, sun) = match ctrl.preset {
        WeatherPreset::Clear => (0.25, 0.0, 0.0, 0.0, 1.15),
        WeatherPreset::Overcast => (0.82, 0.45, 0.0, 0.0, 0.45),
        WeatherPreset::FoggyMorning => (0.55, 0.15, 0.0, 0.0, 0.85),
        WeatherPreset::Rain => (0.95, 0.75, 0.88, 0.0, 0.32),
        WeatherPreset::Snowfall => (0.92, 0.55, 0.0, 0.85, 0.40),
    };
    knobs::set("sky.cover", Some(cover));
    knobs::set("sky.darkness", Some(darkness));
    knobs::set("weather.rain", Some(rain));
    knobs::set("weather.snow", Some(snow));
    knobs::set("sun.brightness", Some(sun));
    let (distance, shafts) = if ctrl.fog_enabled { fog_of(ctrl.preset) } else { (0.0, 0.0) };
    knobs::set("fog.distance", Some(distance));
    knobs::set("shafts.strength", Some(shafts));

    knobs::set("ssao.enabled", Some(if ctrl.ssao_enabled { 1.0 } else { 0.0 }));
}

/// Lets the clock run again after a jump. A stopped clock keeps the knob: without it the sun would
/// fall back to the level's own hour.
fn release_clock(mut ctrl: ResMut<AtmosControlState>, tod: Res<bevy_atmos::time::TimeOfDay>) {
    if !ctrl.hour_held || ctrl.time_speed == 0.0 {
        return;
    }
    if knobs::is_set("time.hour") {
        let target = knobs::get("time.hour", 0.0).rem_euclid(24.0);
        if (tod.hours - target).abs() > 1e-3 {
            return;
        }
        knobs::set("time.hour", None);
    }
    ctrl.hour_held = false;
}

/// A `fog.distance` of 0 only tells atmos to leave the fog alone, so switching the fog off has to
/// take `DistanceFog` off the camera. When the sun shafts come back atmos puts its own volumetric
/// settings on the camera, without the ambient light and jitter the game chose.
fn apply_fog_toggle(
    mut commands: Commands,
    ctrl: Res<AtmosControlState>,
    mut cameras: Query<(Entity, Has<DistanceFog>, Option<&mut VolumetricFog>), With<AtmosCamera>>,
) {
    for (camera, has_fog, volumetric) in &mut cameras {
        if !ctrl.fog_enabled && has_fog {
            commands.entity(camera).remove::<DistanceFog>();
        }
        let ours = camera_volumetrics();
        if let Some(mut fog) = volumetric
            && fog.jitter != ours.jitter
        {
            *fog = VolumetricFog { step_count: fog.step_count, ..ours };
        }
    }
}

fn sync_rain_gloss_on_bukhanka(
    van: Res<VanWetness>,
    mut last_w: Local<f32>,
    added: Query<(), Added<RainReactiveSurface>>,
    reactive_q: Query<(&RainReactiveSurface, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    // The body's paint, which wears the mud layer.
    painted_q: Query<(&RainReactiveSurface, &MeshMaterial3d<super::mud::PaintMaterial>)>,
    mut paints: Option<ResMut<Assets<super::mud::PaintMaterial>>>,
) {
    let w = van.0;
    // Small steps are not worth re-uploading materials, except to finish dry or fully wet, and a
    // surface that has just appeared needs the current value.
    let settled = (w == 0.0 || w == 1.0) && w != *last_w;
    if added.is_empty() && !settled && (w - *last_w).abs() < 0.008 {
        return;
    }
    *last_w = w;

    for (orig, mat_h) in &reactive_q {
        if let Some(mut mat) = materials.get_mut(&mat_h.0) {
            wet_paint(&mut mat, orig, w);
        }
    }
    if let Some(paints) = paints.as_mut() {
        for (orig, mat_h) in &painted_q {
            if let Some(mut paint) = paints.get_mut(&mat_h.0) {
                wet_paint(&mut paint.base, orig, w);
            }
        }
    }
}

/// The dry surface `orig` at wetness `w`: darker, glossier.
fn wet_paint(mat: &mut StandardMaterial, orig: &RainReactiveSurface, w: f32) {
    mat.perceptual_roughness = orig.base_roughness.lerp(0.11, w * 0.85);
    mat.clearcoat = orig.base_clearcoat.lerp(0.92, w);
    mat.clearcoat_perceptual_roughness = orig.base_clearcoat_rough.lerp(0.06, w);
    let darken = 1.0 - 0.22 * w;
    mat.base_color = Color::linear_rgba(
        orig.base_color.red * darken,
        orig.base_color.green * darken,
        orig.base_color.blue * darken,
        orig.base_color.alpha,
    );
}

fn apply_graphics_toggles(
    ctrl: Res<AtmosControlState>,
    mut suns: Query<&mut DirectionalLight, With<bevy_atmos::AtmosSun>>,
) {
    if !ctrl.is_changed() {
        return;
    }
    for mut sun in &mut suns {
        sun.shadow_maps_enabled = ctrl.shadows_enabled;
        sun.contact_shadows_enabled = ctrl.shadows_enabled;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_atmos::time::TimeOfDay;

    /// Knobs are global: this is the only test that touches `time.hour`.
    #[test]
    fn the_hour_is_held_only_until_the_clock_gets_there() {
        let mut app = App::new();
        app.init_resource::<AtmosControlState>()
            .init_resource::<TimeOfDay>()
            .add_systems(Update, release_clock);
        knobs::set("time.hour", Some(17.75));
        app.world_mut().resource_mut::<TimeOfDay>().hours = 10.5;
        app.update();
        assert!(knobs::is_set("time.hour"), "released before the clock moved");
        app.world_mut().resource_mut::<TimeOfDay>().hours = 17.75;
        app.update();
        assert!(!knobs::is_set("time.hour"), "a held hour freezes the clock");

        let mut ctrl = app.world_mut().resource_mut::<AtmosControlState>();
        (ctrl.time_speed, ctrl.hour_held) = (0.0, true);
        knobs::set("time.hour", Some(17.75));
        app.update();
        assert!(knobs::is_set("time.hour"), "a stopped clock keeps its hour");
        knobs::set("time.hour", None);
    }

    #[test]
    fn the_van_soaks_outdoors_and_stays_dry_on_the_garage_pad() {
        let inside = Vec3::new(0.0, 0.0, 8.0);
        let outside = Vec3::new(0.0, 0.0, 20.0);
        let after = |mut wet: f32, rain: f32, at: Vec3, seconds: u32| {
            for _ in 0..seconds * 10 {
                wet = van_wetness_step(wet, rain, at, 0.1);
            }
            wet
        };
        assert!((after(0.0, 0.88, outside, 30) - 0.5).abs() < 0.01);
        assert_eq!(after(0.0, 0.88, outside, 61), 1.0);
        assert_eq!(after(0.0, 0.88, inside, 120), 0.0);
        assert!((after(1.0, 0.88, inside, 90) - 0.5).abs() < 0.01, "it dries under the roof");
        assert!((after(1.0, 0.0, outside, 90) - 0.5).abs() < 0.01, "it dries when the rain stops");
    }

    #[test]
    fn a_surface_added_while_the_van_is_wet_is_wet() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .insert_resource(VanWetness(1.0))
            .add_systems(Update, sync_rain_gloss_on_bukhanka);
        app.update();
        let material = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
            perceptual_roughness: 0.5,
            ..default()
        });
        app.world_mut().spawn((
            MeshMaterial3d(material.clone()),
            RainReactiveSurface {
                base_roughness: 0.5,
                base_clearcoat: 0.4,
                base_clearcoat_rough: 0.2,
                base_color: LinearRgba::WHITE,
            },
        ));
        app.update();
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        assert!(materials.get(&material).unwrap().perceptual_roughness < 0.2);
    }

    #[test]
    fn atmos_is_told_the_cameras_step_count() {
        let steps = camera_volumetrics().step_count as f32;
        assert!(LOOK_DEFAULTS.contains(&("shafts.steps", steps)));
    }

    #[test]
    fn fog_off_takes_the_fog_off_the_camera() {
        let mut app = App::new();
        app.init_resource::<AtmosControlState>().add_systems(Update, apply_fog_toggle);
        let camera = app.world_mut().spawn((AtmosCamera, DistanceFog::default())).id();
        app.update();
        assert!(app.world().get::<DistanceFog>(camera).is_some());
        app.world_mut().resource_mut::<AtmosControlState>().fog_enabled = false;
        app.update();
        assert!(app.world().get::<DistanceFog>(camera).is_none());
    }

    /// Knobs are global: this is the only test that touches `shadows.contact`.
    #[test]
    fn contact_shadows_saved_off_come_back_on() {
        let mut ctrl = AtmosControlState::default();
        // A look saved while the shadows were off, then loaded with them still off.
        knobs::set("shadows.contact", Some(0.0));
        set_contact_shadows(&mut ctrl, false);
        set_contact_shadows(&mut ctrl, true);
        assert_eq!(knobs::get("shadows.contact", 0.0), 1.0);
        // What was on is given back as it was.
        knobs::set("shadows.contact", Some(0.75));
        set_contact_shadows(&mut ctrl, false);
        assert_eq!(knobs::get("shadows.contact", 1.0), 0.0);
        set_contact_shadows(&mut ctrl, true);
        assert_eq!(knobs::get("shadows.contact", 0.0), 0.75);
        knobs::set("shadows.contact", None);
    }

    #[test]
    fn seeds_leave_a_saved_look_alone() {
        knobs::set("test.saved", Some(9.0));
        seed_knobs(&[("test.saved", 1.0), ("test.unset", 2.0)]);
        assert_eq!(knobs::get("test.saved", 0.0), 9.0);
        assert_eq!(knobs::get("test.unset", 0.0), 2.0);
        assert!(!AtmosControlState::default().dirty, "a preset would overwrite the look at startup");
    }
}
