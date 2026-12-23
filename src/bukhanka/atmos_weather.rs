use bevy::prelude::*;
use bevy_atmos::weather::Weather;
use bevy_atmos::{AtmosPlugin, LookSet, knobs};

/// Dynamic weather presets driven through `bevy_atmos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherPreset {
    #[default]
    Clear,
    Overcast,
    FoggyMorning,
    Rain,
    Snowfall,
}

impl WeatherPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Overcast => "Overcast",
            Self::FoggyMorning => "Foggy Morning",
            Self::Rain => "Rain",
            Self::Snowfall => "Snowfall",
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
    pub ssao_enabled: bool,
    pub fog_enabled: bool,
    pub shadows_enabled: bool,
    pub wetness: f32,
    pub dirty: bool,
    /// `time.hour` is set only to move the clock. It is released once the clock is there, because
    /// while it is set the clock cannot run.
    pub hour_held: bool,
}

impl Default for AtmosControlState {
    fn default() -> Self {
        Self {
            hour: 10.5,
            time_speed: 6.0,
            preset: WeatherPreset::Clear,
            ssao_enabled: true,
            fog_enabled: true,
            shadows_enabled: true,
            wetness: 0.0,
            dirty: true,
            hour_held: true,
        }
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
            .add_plugins(AtmosPlugin::new("bukhanka_yard", "looks"))
            .add_systems(Startup, seed_atmos_knobs)
            .add_systems(
                Update,
                (
                    sync_controls_to_atmos.before(LookSet),
                    release_clock.after(LookSet),
                    sync_rain_gloss_on_bukhanka,
                    apply_graphics_toggles,
                ),
            );
    }
}

fn seed_atmos_knobs() {
    // Disable auto water detection so oil/coolant spills aren't converted into rivers/lakes.
    knobs::set("water.auto", Some(0.0));
    knobs::set("water.guess", Some(0.0));
    knobs::set("water.replace", Some(0.0));
    // SSR off by default for stable forward performance across GPUs; SSAO & contact shadows on.
    knobs::set("ssr.enabled", Some(0.0));
    knobs::set("rain.shelter", Some(1.0));
    knobs::set("time.latitude", Some(50.0));
    knobs::set("time.hour", Some(10.5));
    knobs::set("time.speed", Some(6.0));
    knobs::set("clouds.quality", Some(2.0));
    knobs::set("sky.cover", Some(0.28));
    knobs::set("sky.brightness", Some(1.0));
    knobs::set("fog.distance", Some(240.0));
    knobs::set("shafts.strength", Some(0.85));
    knobs::set("shadows.contact", Some(1.0));
    knobs::set("shadows.distance", Some(110.0));
    knobs::set("shadows.cascades", Some(4.0));
    knobs::set("ssao.enabled", Some(1.0));
    knobs::set("ssao.direct", Some(0.65));
    knobs::set("ssao.contrast", Some(1.45));
}

pub fn apply_weather_preset(ctrl: &mut AtmosControlState, preset: WeatherPreset) {
    ctrl.preset = preset;
    if preset == WeatherPreset::FoggyMorning {
        ctrl.hour = 6.4;
    }
    ctrl.dirty = true;
}

fn sync_controls_to_atmos(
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

    match ctrl.preset {
        WeatherPreset::Clear => {
            knobs::set("sky.cover", Some(0.25));
            knobs::set("sky.darkness", Some(0.0));
            knobs::set("weather.rain", Some(0.0));
            knobs::set("weather.snow", Some(0.0));
            knobs::set("fog.distance", Some(if ctrl.fog_enabled { 260.0 } else { 0.0 }));
            knobs::set("shafts.strength", Some(if ctrl.fog_enabled { 0.85 } else { 0.0 }));
            knobs::set("sun.brightness", Some(1.15));
        }
        WeatherPreset::Overcast => {
            knobs::set("sky.cover", Some(0.82));
            knobs::set("sky.darkness", Some(0.45));
            knobs::set("weather.rain", Some(0.0));
            knobs::set("weather.snow", Some(0.0));
            knobs::set("fog.distance", Some(if ctrl.fog_enabled { 130.0 } else { 0.0 }));
            knobs::set("shafts.strength", Some(if ctrl.fog_enabled { 0.25 } else { 0.0 }));
            knobs::set("sun.brightness", Some(0.45));
        }
        WeatherPreset::FoggyMorning => {
            knobs::set("sky.cover", Some(0.55));
            knobs::set("sky.darkness", Some(0.15));
            knobs::set("weather.rain", Some(0.0));
            knobs::set("weather.snow", Some(0.0));
            knobs::set("fog.distance", Some(if ctrl.fog_enabled { 38.0 } else { 0.0 }));
            knobs::set("shafts.strength", Some(if ctrl.fog_enabled { 1.45 } else { 0.0 }));
            knobs::set("sun.brightness", Some(0.85));
        }
        WeatherPreset::Rain => {
            knobs::set("sky.cover", Some(0.95));
            knobs::set("sky.darkness", Some(0.75));
            knobs::set("weather.rain", Some(0.88));
            knobs::set("weather.snow", Some(0.0));
            knobs::set("fog.distance", Some(if ctrl.fog_enabled { 72.0 } else { 0.0 }));
            knobs::set("shafts.strength", Some(if ctrl.fog_enabled { 0.35 } else { 0.0 }));
            knobs::set("sun.brightness", Some(0.32));
        }
        WeatherPreset::Snowfall => {
            knobs::set("sky.cover", Some(0.92));
            knobs::set("sky.darkness", Some(0.55));
            knobs::set("weather.rain", Some(0.0));
            knobs::set("weather.snow", Some(0.85));
            knobs::set("fog.distance", Some(if ctrl.fog_enabled { 95.0 } else { 0.0 }));
            knobs::set("shafts.strength", Some(if ctrl.fog_enabled { 0.30 } else { 0.0 }));
            knobs::set("sun.brightness", Some(0.40));
        }
    }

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

fn sync_rain_gloss_on_bukhanka(
    weather: Res<Weather>,
    mut last_w: Local<f32>,
    reactive_q: Query<(&RainReactiveSurface, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = weather.wetness.clamp(0.0, 1.0);
    if (w - *last_w).abs() < 0.008 {
        return;
    }
    *last_w = w;

    for (orig, mat_h) in &reactive_q {
        if let Some(mut mat) = materials.get_mut(&mat_h.0) {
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
    }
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
}
