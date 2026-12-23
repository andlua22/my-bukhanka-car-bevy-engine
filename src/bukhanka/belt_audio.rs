//! A slack, glazed V-belt squeals on its pulleys while the engine turns.

use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::assets::BukhankaRegistry;
use super::audio::{ENGINE_NEAR_M, EngineChan, engine_at, spatial_mix};
use super::engine_sim::EngineSimState;
use super::player::PlayerCamera;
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

fn load_squeal(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SquealClip(asset_server.load(LOOP_PATH)));
}

fn play_squeal(
    clip: Res<SquealClip>,
    audio: Res<AudioChannel<EngineChan>>,
    sim: Res<EngineSimState>,
    mut instances: ResMut<Assets<AudioInstance>>,
    registry: Res<BukhankaRegistry>,
    places: Query<&GlobalTransform>,
    ear: Query<&GlobalTransform, With<PlayerCamera>>,
    mut voice: Local<Option<Handle<AudioInstance>>>,
) {
    let tween = AudioTween::linear(std::time::Duration::from_millis(80));
    match squeal_db(sim.belt_condition).filter(|_| sim.running) {
        Some(db) => {
            let voice = voice.get_or_insert_with(|| audio.play(clip.0.clone()).looped().with_volume(-60.0).handle());
            let root = registry.root.and_then(|r| places.get(r).ok()).copied().unwrap_or_default();
            let ear = ear.single().copied().unwrap_or_default();
            let pulleys = root.transform_point(engine_at(&registry));
            let (far_db, pan) = spatial_mix(pulleys - ear.translation(), ear.right().as_vec3(), ENGINE_NEAR_M);
            if let Some(mut instance) = instances.get_mut(voice.id()) {
                instance.set_decibels(db + far_db, tween.clone());
                instance.set_panning(pan, tween);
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
