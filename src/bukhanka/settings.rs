//! What the player sets on the settings panel, and the one place that hands the picture part of it
//! to the game. The sound volumes are handed over in `audio`, the mouse is read in `player`.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy_atmos::knobs;

use super::atmos_weather::{AtmosControlState, set_contact_shadows, set_fog};
use super::environment::ShopLampLight;
use super::player::{LookCaptureState, PlayerCamera};
use super::state::PlayState;

/// Degrees the field of view may be set to.
pub const FOV_RANGE: (f32, f32) = (60.0, 100.0);
/// Mouse speed as a share of the built-in one.
pub const SENSITIVITY_RANGE: (f32, f32) = (0.2, 3.0);

/// Loudness of the whole and of each channel, 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volumes {
    pub master: f32,
    pub engine: f32,
    pub effects: f32,
    pub ambient: f32,
    pub interface: f32,
}

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct GameSettings {
    pub ssao: bool,
    pub taa: bool,
    pub fog: bool,
    pub shadows: bool,
    pub fov_deg: f32,
    pub volume: Volumes,
    pub mouse_sensitivity: f32,
    pub invert_y: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            ssao: true,
            taa: true,
            fog: true,
            shadows: true,
            fov_deg: LookCaptureState::default().base_fov_deg,
            volume: Volumes { master: 1.0, engine: 1.0, effects: 1.0, ambient: 1.0, interface: 1.0 },
            mouse_sensitivity: 1.0,
            invert_y: false,
        }
    }
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameSettings>()
            // After the atmosphere has its knobs, and again where the F9 editor may have turned them.
            .add_systems(PostStartup, read_look)
            .add_systems(OnEnter(PlayState::Overlay), read_look)
            .add_systems(Update, apply_graphics.run_if(resource_changed::<GameSettings>));
    }
}

/// The saved look and the editor have the last word on what is on: the panel shows that, and nothing
/// is written back to the game.
fn read_look(mut settings: ResMut<GameSettings>, mut atmos: ResMut<AtmosControlState>) {
    let ssao = knobs::get("ssao.enabled", 1.0) > 0.5;
    let fog = knobs::get("fog.distance", 0.0) > 0.0 || knobs::get("shafts.strength", 0.0) > 0.0;
    let quiet = settings.bypass_change_detection();
    (quiet.ssao, quiet.fog) = (ssao, fog);
    // So that choosing a weather does not turn back on what the look has off.
    (atmos.ssao_enabled, atmos.fog_enabled) = (ssao, fog);
}

/// A garage lamp whose shadows the settings have switched off.
#[derive(Component)]
struct ShadowsHeld;

/// Turns only what differs from the settings, so that a look is left alone until the player asks
/// for something else.
fn apply_graphics(
    mut commands: Commands,
    settings: Res<GameSettings>,
    mut atmos: ResMut<AtmosControlState>,
    mut capture: ResMut<LookCaptureState>,
    camera: Query<(Entity, Has<TemporalAntiAliasing>), With<PlayerCamera>>,
    mut lamps: Query<(Entity, &mut SpotLight, Has<ShadowsHeld>), With<ShopLampLight>>,
) {
    if capture.base_fov_deg != settings.fov_deg {
        capture.base_fov_deg = settings.fov_deg;
    }
    if settings.ssao != (knobs::get("ssao.enabled", 1.0) > 0.5) {
        knobs::set("ssao.enabled", Some(f32::from(u8::from(settings.ssao))));
        atmos.ssao_enabled = settings.ssao;
    }
    if settings.fog != atmos.fog_enabled {
        set_fog(&mut atmos, settings.fog);
    }
    for (camera, has_taa) in &camera {
        if settings.taa && !has_taa {
            commands.entity(camera).insert(TemporalAntiAliasing::default());
        } else if !settings.taa && has_taa {
            // The jitter and the sharper mips it brought would stay behind without it.
            commands.entity(camera).remove::<(TemporalAntiAliasing, TemporalJitter, MipBias)>();
        }
    }
    if settings.shadows != atmos.shadows_enabled {
        atmos.shadows_enabled = settings.shadows;
        set_contact_shadows(&mut atmos, settings.shadows);
        for (lamp, mut light, held) in &mut lamps {
            if !settings.shadows && light.shadow_maps_enabled {
                light.shadow_maps_enabled = false;
                commands.entity(lamp).insert(ShadowsHeld);
            } else if settings.shadows && held {
                light.shadow_maps_enabled = true;
                commands.entity(lamp).remove::<ShadowsHeld>();
            }
        }
    }
}
