//! A slack, glazed V-belt squeals on its pulleys while the engine turns.

use std::f32::consts::TAU;
use std::path::Path;

use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::effects::{finalize_audio, write_wav_file};
use super::engine_sim::EngineSimState;
use super::wear::{BELT_BROKEN, BELT_SLIPS};

const LOOP_PATH: &str = "audio/belt_squeal.wav";
/// Level of a belt about to break, dB.
const FULL_DB: f32 = -16.0;

/// Volume of the squeal, dB, for a belt in this condition. None for one that grips or is gone.
pub fn squeal_db(belt: f32) -> Option<f32> {
    (BELT_BROKEN..BELT_SLIPS)
        .contains(&belt)
        .then(|| FULL_DB - 12.0 * (belt - BELT_BROKEN) / (BELT_SLIPS - BELT_BROKEN))
}

#[derive(Resource)]
struct SquealClip(Handle<AudioSource>);

/// A second of squeal, made once and then loaded like the other clips.
fn load_squeal(mut commands: Commands, asset_server: Res<AssetServer>) {
    let path = Path::new("assets").join(LOOP_PATH);
    if !path.exists() {
        let rate = 44_100_u32;
        let mut samples: Vec<f32> = (0..rate)
            .map(|i| {
                let t = i as f32 / rate as f32;
                // Whole cycles over the second, so that the loop has no step in it.
                let warble = (t * TAU * 7.0).sin() * 3.0;
                let phase = t * TAU * 1250.0 + warble;
                phase.sin() * 0.7 + (phase * 2.0).sin() * 0.3
            })
            .collect();
        // No cross-fade: it would set the end of the loop against itself half a cycle out.
        finalize_audio(&mut samples, 0, 0.4);
        write_wav_file(&path, rate, &samples, false);
    }
    commands.insert_resource(SquealClip(asset_server.load(LOOP_PATH)));
}

fn play_squeal(
    clip: Res<SquealClip>,
    audio: Res<Audio>,
    sim: Res<EngineSimState>,
    mut instances: ResMut<Assets<AudioInstance>>,
    mut voice: Local<Option<Handle<AudioInstance>>>,
) {
    let tween = AudioTween::linear(std::time::Duration::from_millis(80));
    match squeal_db(sim.belt_condition).filter(|_| sim.running) {
        Some(db) => {
            let voice = voice.get_or_insert_with(|| audio.play(clip.0.clone()).looped().with_volume(-60.0).handle());
            if let Some(mut instance) = instances.get_mut(voice.id()) {
                instance.set_decibels(db, tween);
            }
        }
        None => {
            if let Some(voice) = voice.take()
                && let Some(mut instance) = instances.get_mut(voice.id())
            {
                instance.stop(tween);
            }
        }
    }
}

pub struct BeltAudioPlugin;

impl Plugin for BeltAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_squeal)
            .add_systems(Update, play_squeal.run_if(resource_exists::<SquealClip>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_slipping_belt_squeals_and_a_worse_one_louder() {
        assert_eq!(squeal_db(1.0), None);
        assert_eq!(squeal_db(0.30), None);
        assert_eq!(squeal_db(0.01), None);
        assert!(squeal_db(0.06).unwrap() > squeal_db(0.28).unwrap());
    }
}
