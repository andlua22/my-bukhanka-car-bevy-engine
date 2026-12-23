//! A leaking tyre hisses for as long as it has air to lose, from where the wheel is.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::Path;

use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::effects::{finalize_audio, write_wav_file};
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

/// Two seconds of steady air, made once and then loaded like the other clips.
fn load_hiss(mut commands: Commands, asset_server: Res<AssetServer>) {
    let path = Path::new("assets").join(LOOP_PATH);
    if !path.exists() {
        let rate = 44_100_u32;
        let (mut seed, mut low, mut mean) = (0x2206_u32, 0.0_f32, 0.0_f32);
        let mut samples: Vec<f32> = (0..rate * 2)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = (seed >> 8) as f32 / (1_u32 << 23) as f32 - 1.0;
                // A band between about 400 Hz and 4 kHz, with a slight flutter at the hole.
                low += 0.45 * (white - low);
                mean += 0.055 * (low - mean);
                (low - mean) * (0.92 + 0.08 * (i as f32 / rate as f32 * TAU * 11.0 + PI).sin())
            })
            .collect();
        finalize_audio(&mut samples, rate as usize / 10, 0.45);
        write_wav_file(&path, rate, &samples, false);
    }
    commands.insert_resource(HissClip(asset_server.load(LOOP_PATH)));
}

#[derive(Resource)]
struct HissClip(Handle<AudioSource>);

/// One voice for each wheel that leaks, stopped when it stops.
#[allow(clippy::too_many_arguments)]
fn play_hisses(
    clip: Res<HissClip>,
    audio: Res<Audio>,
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
