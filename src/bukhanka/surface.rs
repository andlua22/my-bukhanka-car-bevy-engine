//! Ground surfaces: what the tires are actually rolling on.
//!
//! Before this module grip was a hand-tuned `1.0 - mud * 0.58` fudge, so the van behaved the same
//! on the garage slab, the dirt track and a snow drift. Every surface now contributes its own
//! friction coefficient and rolling resistance, and winter actually means something.

use bevy::prelude::*;
use bevy_atmos::weather::Weather;

use super::atmos_weather::{AtmosControlState, WeatherPreset};
use super::environment::MudPatchZones;
use super::i18n::LocKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// Dry concrete / asphalt (garage slab, apron).
    Asphalt,
    /// Rain-soaked asphalt.
    WetAsphalt,
    /// Packed dirt track with wheel ruts.
    Dirt,
    /// Winter grass / field.
    Grass,
    /// Soft mud patch.
    Mud,
    /// Snow compressed by traffic.
    PackedSnow,
    /// Fresh, deep snow.
    DeepSnow,
    /// Black ice.
    Ice,
}

impl Surface {
    /// Peak friction coefficient between a road tire and this surface.
    pub fn mu(self) -> f32 {
        match self {
            Self::Asphalt => 1.05,
            Self::WetAsphalt => 0.78,
            Self::Dirt => 0.72,
            Self::Grass => 0.60,
            Self::Mud => 0.42,
            Self::PackedSnow => 0.34,
            Self::DeepSnow => 0.26,
            Self::Ice => 0.11,
        }
    }

    /// Rolling resistance multiplier (how much the surface drags the wheel down).
    pub fn rolling_resistance(self) -> f32 {
        match self {
            Self::Asphalt => 1.0,
            Self::WetAsphalt => 1.1,
            Self::Dirt => 1.35,
            Self::Grass => 1.6,
            Self::Mud => 2.4,
            Self::PackedSnow => 1.5,
            Self::DeepSnow => 2.6,
            Self::Ice => 1.05,
        }
    }

    /// What this surface behaves like once it is soaked. Snow, ice and mud are what they are.
    pub fn churned(self, wetness: f32) -> Self {
        if wetness > 0.5 { self.soaked() } else { self }
    }

    pub fn soaked(self) -> Self {
        match self {
            Self::Asphalt => Self::WetAsphalt,
            Self::Dirt => Self::Mud,
            other => other,
        }
    }

    /// Grip at `wetness` 0..1, falling steadily from dry to soaked.
    pub fn mu_at(self, wetness: f32) -> f32 {
        let soaked = match self {
            // Wet grass has no kind of its own.
            Self::Grass => 0.45,
            other => other.soaked().mu(),
        };
        let dry = if self == Self::WetAsphalt { Self::Asphalt.mu() } else { self.mu() };
        dry.lerp(soaked, wetness.clamp(0.0, 1.0))
    }

    /// Rolling resistance at `wetness` 0..1.
    pub fn rolling_resistance_at(self, wetness: f32) -> f32 {
        let soaked = match self {
            Self::Grass => 1.9,
            other => other.soaked().rolling_resistance(),
        };
        let dry = if self == Self::WetAsphalt { Self::Asphalt.rolling_resistance() } else { self.rolling_resistance() };
        dry.lerp(soaked, wetness.clamp(0.0, 1.0))
    }

    pub fn key(self) -> LocKey {
        match self {
            Self::Asphalt => LocKey::TyreSurfaceAsphalt,
            Self::WetAsphalt => LocKey::TyreSurfaceWetAsphalt,
            Self::Dirt => LocKey::TyreSurfaceDirt,
            Self::Grass => LocKey::TyreSurfaceGrass,
            Self::Mud => LocKey::TyreSurfaceMud,
            Self::PackedSnow => LocKey::TyreSurfacePackedSnow,
            Self::DeepSnow => LocKey::TyreSurfaceDeepSnow,
            Self::Ice => LocKey::TyreSurfaceIce,
        }
    }

    pub fn is_slippery(self) -> bool {
        matches!(self, Self::PackedSnow | Self::DeepSnow | Self::Ice)
    }
}

/// Live environment for the tire model: how wet and how snow-covered the yard currently is.
#[derive(Resource, Debug, Clone)]
pub struct SurfaceState {
    pub wetness: f32,
    /// Snow depth on open ground, metres.
    pub snow_depth: f32,
    /// Ambient air temperature, °C (winter yard, heated garage is not modelled separately).
    pub air_temp_c: f32,
}

impl Default for SurfaceState {
    fn default() -> Self {
        Self {
            wetness: 0.0,
            snow_depth: 0.0,
            air_temp_c: preset_air_temp(WeatherPreset::Clear),
        }
    }
}

pub struct SurfacePlugin;

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SurfaceState>()
            .add_systems(Update, accumulate_snow_from_weather);
    }
}

/// The season is the weather preset's: only snowfall brings freezing air.
pub fn preset_air_temp(preset: WeatherPreset) -> f32 {
    match preset {
        WeatherPreset::Clear => 12.0,
        WeatherPreset::Overcast => 9.0,
        WeatherPreset::FoggyMorning => 5.0,
        WeatherPreset::Rain => 8.0,
        WeatherPreset::Snowfall => -6.0,
    }
}

/// Snow cover in metres after `dt` seconds. It builds while snow falls and melts above freezing,
/// faster in rain.
pub fn snow_step(depth: f32, snow: f32, rain: f32, air_temp_c: f32, dt: f32) -> f32 {
    if snow > 0.05 {
        (depth + snow * dt * 0.004).min(0.40)
    } else if air_temp_c > 0.0 {
        let melt = if rain > 0.3 { 0.0025 } else { 0.0015 * air_temp_c / 12.0 };
        (depth - melt * dt).max(0.0)
    } else {
        depth
    }
}

fn accumulate_snow_from_weather(
    time: Res<Time>,
    weather: Res<Weather>,
    controls: Res<AtmosControlState>,
    mut state: ResMut<SurfaceState>,
) {
    let dt = time.delta_secs().min(0.1);
    state.wetness = weather.wetness.clamp(0.0, 1.0);
    state.air_temp_c = preset_air_temp(controls.preset);
    state.snow_depth = snow_step(state.snow_depth, weather.snow, weather.rain, state.air_temp_c, dt);
}

/// Black-ice patches on the curves and the entry of the main straight: (x, z, radius).
const ICE_PATCHES: &[(f32, f32, f32)] = &[
    (-9.0, 24.0, 3.2),
    (7.5, 37.0, 2.8),
    (-3.0, 52.0, 3.4),
];

/// Road centre line, identical to `environment::terrain_height_at`.
pub fn road_center_x(z: f32) -> f32 {
    ((z - 12.0).max(0.0) * 0.055).sin() * 6.5
}

/// What is under the wheel at this world position.
pub fn sample(x: f32, z: f32, state: &SurfaceState, mud: &MudPatchZones) -> Surface {
    // Heated garage slab and apron stay dry asphalt no matter the weather outside.
    let indoors = x.abs() < 6.4 && z > -6.6 && z < 12.2;
    if indoors {
        return if state.wetness > 0.7 {
            Surface::WetAsphalt
        } else {
            Surface::Asphalt
        };
    }

    for &(ix, iz, r) in ICE_PATCHES {
        if Vec2::new(x - ix, z - iz).length() < r {
            return Surface::Ice;
        }
    }

    let in_mud = mud
        .zones
        .iter()
        .any(|&(center, radius)| Vec2::new(x - center.x, z - center.y).length() < radius);

    let on_road = (x - road_center_x(z)).abs() < 2.4;

    // Ten centimetres buries the mud; anything thinner it churns through.
    if state.snow_depth >= 0.10 {
        Surface::DeepSnow
    } else if in_mud {
        Surface::Mud
    } else if state.snow_depth > 0.035 {
        Surface::PackedSnow
    } else if on_road {
        Surface::Dirt
    } else {
        Surface::Grass
    }
}
