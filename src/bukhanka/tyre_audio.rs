//! A leaking tyre hisses for as long as it has air to lose, from where the wheel is.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::audio::SfxChan;
use super::player::PlayerCamera;
use super::tire_physics::TireState;
use super::wheels::tyre_of;

const LOOP_PATH: &str = "audio/tyre_leak.wav";
/// Level of a tyre at full pressure with the ear a metre from it, dB.
const FULL_DB: f32 = -14.0;
/// Below this a voice is as good as silent.
const SILENT_DB: f32 = -60.0;

/// Volume in dB and panning (-1 left, 1 right) of a tyre at `pressure_bar` leaking `to_wheel` from
/// the ear, whose right-hand side is `right`.
pub fn hiss_mix(pressure_bar: f32, to_wheel: Vec3, right: Vec3) -> (f32, f32) {
    // The jet's power goes with the pressure behind it, and fades with the square of the distance.
    let pressure = 10.0 * (pressure_bar / 2.2).clamp(1e-3, 1.0).log10();
    let distance = -20.0 * to_wheel.length().max(1.0).log10();
    let pan = to_wheel.normalize_or_zero().dot(right) * 0.8;
    ((FULL_DB + pressure + distance).max(SILENT_DB), pan)
}

fn load_hiss(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(HissClip(asset_server.load(LOOP_PATH)));
}

#[derive(Resource)]
struct HissClip(Handle<AudioSource>);

/// One voice for each wheel that leaks, stopped when it stops.
#[allow(clippy::too_many_arguments)]
fn play_hisses(
    clip: Res<HissClip>,
    audio: Res<AudioChannel<SfxChan>>,
    mut instances: ResMut<Assets<AudioInstance>>,
    registry: Res<BukhankaRegistry>,
    wheels: Query<(Entity, &TireState, &DetachablePart, &GlobalTransform)>,
    parts: Query<&DetachablePart>,
    ear: Query<&GlobalTransform, With<PlayerCamera>>,
    mut voices: Local<HashMap<Entity, Handle<AudioInstance>>>,
) {
    let Ok(ear) = ear.single() else { return };
    let tween = AudioTween::linear(std::time::Duration::from_millis(80));
    let mut leaking = Vec::new();
    for (wheel, tyre, rim, at) in &wheels {
        // A rim that has lost its tyre has nothing to leak from.
        let tyred = registry
            .parts_by_name
            .get(&tyre_of(&rim.name))
            .and_then(|&e| parts.get(e).ok())
            .is_none_or(|p| p.installed);
        if !(tyred && tyre.punctured && tyre.pressure_bar > 0.01) {
            continue;
        }
        leaking.push(wheel);
        let (db, pan) = hiss_mix(tyre.pressure_bar, at.translation() - ear.translation(), ear.right().as_vec3());
        let voice = voices
            .entry(wheel)
            .or_insert_with(|| audio.play(clip.0.clone()).looped().with_volume(SILENT_DB).handle());
        if let Some(mut instance) = instances.get_mut(voice.id()) {
            instance.set_decibels(db, tween.clone());
            instance.set_panning(pan, tween.clone());
        }
    }
    voices.retain(|wheel, voice| {
        let keep = leaking.contains(wheel);
        if !keep && let Some(mut instance) = instances.get_mut(voice.id()) {
            instance.stop(tween.clone());
        }
        keep
    });
}

pub struct TyreAudioPlugin;

impl Plugin for TyreAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_hiss)
            .add_systems(Update, play_hisses.run_if(resource_exists::<HissClip>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leak_is_quieter_far_off_and_nearly_flat_and_sits_on_its_side() {
        let (near, pan) = hiss_mix(2.2, Vec3::X, Vec3::X);
        assert!((near - FULL_DB).abs() < 0.01 && (pan - 0.8).abs() < 1e-5, "{near} {pan}");
        let (far, left) = hiss_mix(2.2, Vec3::X * -4.0, Vec3::X);
        assert!((near - far - 12.04).abs() < 0.01 && left < -0.7, "{far} {left}");
        let (soft, _) = hiss_mix(0.22, Vec3::X, Vec3::X);
        assert!((near - soft - 10.0).abs() < 0.01, "{soft}");
        assert_eq!(hiss_mix(0.0, Vec3::X * 500.0, Vec3::X).0, SILENT_DB);
    }
}
