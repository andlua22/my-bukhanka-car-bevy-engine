//! The sound of loose things striking: which clip, how loud, and how often.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::Path;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot};
use super::detach::DropMaterial;
use super::effects::{finalize_audio, write_wav_file};
use super::inventory::PhysicalItem;
use super::part_spec::ImpactMaterial;

/// Slower than this is a touch, not a blow.
const MIN_SPEED: f32 = 0.4;
/// Momentum that sounds at the quietest and at the loudest, N·s.
const IMPULSE_RANGE: (f32, f32) = (0.1, 100.0);
const GAIN_DB: (f32, f32) = (-24.0, -4.0);
/// Steel above this momentum rings like something big.
const HEAVY_CLANG: f32 = 6.0;
const COOLDOWN_S: f32 = 0.12;
const PER_STEP: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactClip {
    ClangLight,
    ClangHeavy,
    Thud,
    Clack,
    Glass,
    Wood,
    Fabric,
}

impl ImpactClip {
    pub const ALL: [Self; 7] =
        [Self::ClangLight, Self::ClangHeavy, Self::Thud, Self::Clack, Self::Glass, Self::Wood, Self::Fabric];

    pub fn file(self) -> &'static str {
        match self {
            Self::ClangLight => "impact_clang_light.wav",
            Self::ClangHeavy => "impact_clang_heavy.wav",
            Self::Thud => "impact_thud.wav",
            Self::Clack => "impact_clack.wav",
            Self::Glass => "impact_glass.wav",
            Self::Wood => "impact_wood.wav",
            Self::Fabric => "impact_fabric.wav",
        }
    }

    pub fn of(material: ImpactMaterial, impulse: f32) -> Self {
        match material {
            ImpactMaterial::Steel if impulse < HEAVY_CLANG => Self::ClangLight,
            ImpactMaterial::Steel => Self::ClangHeavy,
            ImpactMaterial::Rubber => Self::Thud,
            ImpactMaterial::Plastic => Self::Clack,
            ImpactMaterial::Glass => Self::Glass,
            ImpactMaterial::Wood => Self::Wood,
            ImpactMaterial::Fabric => Self::Fabric,
        }
    }
}

/// Loudness grows with the logarithm of the momentum.
pub fn gain_db(impulse: f32) -> f32 {
    let (lo, hi) = IMPULSE_RANGE;
    let t = ((impulse.max(lo) / lo).ln() / (hi / lo).ln()).min(1.0);
    GAIN_DB.0 + t * (GAIN_DB.1 - GAIN_DB.0)
}

/// A blow that is to be heard.
#[derive(Message, Debug, Clone, Copy)]
pub struct ImpactHeard {
    pub item: Entity,
    pub material: ImpactMaterial,
    pub clip: ImpactClip,
    pub impulse: f32,
    pub gain_db: f32,
}

/// How a thing was moving before this step's physics, which by the time a contact is reported has
/// already changed it.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct LastMotion {
    linear: Vec3,
    angular: Vec3,
}

/// Keeps a thing silent for a while.
#[derive(Component, Debug)]
pub struct QuietFor(pub f32);

/// Remembers how loose things and the van move, going into the step.
pub fn remember_motion(
    mut commands: Commands,
    time: Res<Time>,
    mut quiet: Query<(Entity, &mut QuietFor)>,
    mut bodies: Query<
        (Entity, &LinearVelocity, &AngularVelocity, Option<&mut LastMotion>),
        Or<(With<PhysicalItem>, With<BukhankaRoot>)>,
    >,
) {
    for (entity, mut left) in &mut quiet {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(entity).remove::<QuietFor>();
        }
    }
    for (entity, linear, angular, last) in &mut bodies {
        let now = LastMotion { linear: linear.0, angular: angular.0 };
        match last {
            Some(mut last) => *last = now,
            None => {
                commands.entity(entity).insert(now);
            }
        }
    }
}

/// Turns the step's new contacts into sounds.
#[allow(clippy::type_complexity)]
pub fn hear_impacts(
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    mut started: MessageReader<CollisionStart>,
    mut heard: MessageWriter<ImpactHeard>,
    mut cooling: Local<HashMap<Entity, f32>>,
    items: Query<(&Position, &Mass, Option<&DropMaterial>, &RigidBody, Has<Sensor>, Option<&Name>), With<PhysicalItem>>,
    motion: Query<&LastMotion>,
    quiet: Query<(), With<QuietFor>>,
    van: Query<(&Position, &Rotation, &ComputedCenterOfMass), With<BukhankaRoot>>,
) {
    let dt = time.delta_secs();
    cooling.retain(|_, left| {
        *left -= dt;
        *left > 0.0
    });
    // The velocity, before the step, of whatever `body` is where `at` is.
    let velocity = |body: Option<Entity>, at: Vec3| {
        let Some(body) = body else { return Vec3::ZERO };
        let last = motion.get(body).copied().unwrap_or_default();
        match van.get(body) {
            Ok((pos, turn, com)) if registry.root == Some(body) => {
                last.linear + last.angular.cross(at - (pos.0 + turn.0 * com.0))
            }
            _ => last.linear,
        }
    };
    let mut count = 0;
    for contact in started.read() {
        let sides = [(contact.body1, contact.body2), (contact.body2, contact.body1)];
        for (body, other) in sides {
            let Some(item) = body else { continue };
            let Ok((at, mass, material, kind, sensor, name)) = items.get(item) else { continue };
            let unheard = sensor || *kind != RigidBody::Dynamic || quiet.contains(item);
            if count == PER_STEP || unheard || cooling.contains_key(&item) {
                continue;
            }
            let speed = (velocity(body, at.0) - velocity(other, at.0)).length();
            if speed < MIN_SPEED {
                continue;
            }
            let material = material.map_or(ImpactMaterial::Steel, |m| m.0);
            let impulse = mass.0 * speed;
            let clip = ImpactClip::of(material, impulse);
            let gain = gain_db(impulse);
            info!(
                "impact: {} {material:?} clip={} impulse={impulse:.2} N·s speed={speed:.2} m/s gain={gain:.1} dB",
                name.map_or("item", Name::as_str),
                clip.file(),
            );
            heard.write(ImpactHeard { item, material, clip, impulse, gain_db: gain });
            cooling.insert(item, COOLDOWN_S);
            count += 1;
        }
    }
}

/// One struck sound: a few decaying partials and a burst of noise.
fn synthesize(clip: ImpactClip, sample_rate: f32) -> Vec<f32> {
    // Length, partials as (Hz, level, decay /s), and noise as (level, decay /s, low-pass 0..1).
    type Recipe = (f32, &'static [(f32, f32, f32)], (f32, f32, f32));
    let (seconds, partials, (noise, noise_decay, smooth)): Recipe = match clip {
        ImpactClip::ClangLight => (0.35, &[(1850.0, 1.0, 16.0), (2960.0, 0.6, 22.0), (4410.0, 0.35, 30.0)], (0.5, 120.0, 0.8)),
        ImpactClip::ClangHeavy => (0.60, &[(420.0, 1.0, 8.0), (790.0, 0.7, 10.0), (1330.0, 0.45, 15.0)], (0.7, 60.0, 0.5)),
        ImpactClip::Thud => (0.22, &[(78.0, 1.0, 22.0), (131.0, 0.5, 30.0)], (0.35, 45.0, 0.08)),
        ImpactClip::Clack => (0.14, &[(880.0, 0.7, 45.0), (1420.0, 0.5, 60.0)], (0.8, 80.0, 0.35)),
        ImpactClip::Glass => (0.45, &[(3150.0, 1.0, 12.0), (5220.0, 0.7, 16.0), (7040.0, 0.4, 22.0)], (0.3, 200.0, 1.0)),
        ImpactClip::Wood => (0.20, &[(240.0, 1.0, 28.0), (610.0, 0.5, 40.0)], (0.45, 90.0, 0.25)),
        ImpactClip::Fabric => (0.16, &[(95.0, 0.25, 35.0)], (1.0, 32.0, 0.05)),
    };
    let mut seed = 0x452A_u32.wrapping_add(clip as u32);
    let mut filtered = 0.0;
    let mut samples: Vec<f32> = (0..(seconds * sample_rate) as usize)
        .map(|i| {
            let t = i as f32 / sample_rate;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            filtered += smooth * (white - filtered);
            let ring: f32 = partials.iter().map(|&(hz, level, decay)| (TAU * hz * t).sin() * level * (-t * decay).exp()).sum();
            // A millisecond of attack, so that the clip does not click.
            (ring + filtered * noise * (-t * noise_decay).exp()) * (t / 0.001).min(1.0)
        })
        .collect();
    finalize_audio(&mut samples, 0, 0.7);
    samples
}

/// Writes the clips that are not on disk yet.
fn write_impact_clips(dir: &Path) {
    let rate = 44_100;
    for clip in ImpactClip::ALL {
        let path = dir.join(clip.file());
        if !path.exists() {
            write_wav_file(&path, rate, &synthesize(clip, rate as f32), false);
        }
    }
}

#[derive(Resource)]
struct ImpactSounds(Vec<Handle<AudioSource>>);

fn load_impact_sounds(mut commands: Commands, asset_server: Res<AssetServer>) {
    let dir = Path::new("assets/audio");
    let _ = std::fs::create_dir_all(dir);
    write_impact_clips(dir);
    let clips = ImpactClip::ALL.iter().map(|c| asset_server.load(format!("audio/{}", c.file()))).collect();
    commands.insert_resource(ImpactSounds(clips));
}

fn play_impacts(mut heard: MessageReader<ImpactHeard>, audio: Res<Audio>, sounds: Res<ImpactSounds>) {
    for impact in heard.read() {
        audio.play(sounds.0[impact.clip as usize].clone()).with_volume(impact.gain_db);
    }
}

/// Listens to the physics. Needs no sound device, so that tests can hear it.
pub fn add_impact_listening(app: &mut App) {
    app.add_message::<ImpactHeard>()
        .add_systems(FixedUpdate, remember_motion)
        // After Avian, which steps in `FixedPostUpdate` and reports what began to touch.
        .add_systems(FixedLast, hear_impacts);
}

pub struct ImpactAudioPlugin;

impl Plugin for ImpactAudioPlugin {
    fn build(&self, app: &mut App) {
        add_impact_listening(app);
        app.add_systems(Startup, load_impact_sounds).add_systems(Update, play_impacts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::detach::{LooseBody, box_inertia, loose_layers};
    use crate::bukhanka::inventory::{ItemSizeClass, SimLayer, WorkshopKind};

    fn drop_onto_floor(things: &[(f32, ImpactMaterial, f32)]) -> (Vec<ImpactHeard>, Vec<Entity>) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<BukhankaRegistry>();
        add_impact_listening(&mut app);
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(60.0, 1.0, 60.0),
            CollisionLayers::new(SimLayer::World, [SimLayer::Item]),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        let size = Vec3::splat(0.1);
        let items = things
            .iter()
            .enumerate()
            .map(|(i, &(mass_kg, material, height))| {
                let item = PhysicalItem {
                    label: "Thing".to_owned(),
                    kind: WorkshopKind::VehiclePart,
                    weight_kg: mass_kg,
                    volume_l: 1.0,
                    size: ItemSizeClass::Small,
                    stowed_in: None,
                    hung_on: None,
                };
                let body = LooseBody {
                    collider: Collider::cuboid(size.x, size.y, size.z),
                    mass_kg,
                    com: Vec3::ZERO,
                    inertia: box_inertia(mass_kg, size),
                    material,
                };
                let at = Transform::from_xyz(i as f32, 0.05 + height, 0.0);
                let mut commands = app.world_mut().commands();
                let mut entity = commands.spawn((item, at, RigidBody::Dynamic, loose_layers()));
                body.insert(&mut entity);
                entity.id()
            })
            .collect();
        app.world_mut().flush();
        let mut cursor = bevy::ecs::message::MessageCursor::<ImpactHeard>::default();
        let mut heard = Vec::new();
        for _ in 0..90 {
            app.update();
            heard.extend(cursor.read(app.world().resource::<Messages<ImpactHeard>>()).copied());
        }
        (heard, items)
    }

    #[test]
    fn a_wrench_clangs_a_tyre_thuds_and_a_can_clacks() {
        let things = [(0.3, ImpactMaterial::Steel, 1.0), (15.0, ImpactMaterial::Rubber, 1.0), (4.0, ImpactMaterial::Plastic, 1.0)];
        let (heard, items) = drop_onto_floor(&things);
        let clips = [ImpactClip::ClangLight, ImpactClip::Thud, ImpactClip::Clack];
        for (item, clip) in items.iter().zip(clips) {
            let first = heard.iter().find(|h| h.item == *item).expect("silent");
            assert_eq!(first.clip, clip);
            // A metre of fall ends at 4.4 m/s.
            let mass = first.impulse / 4.4;
            let expected = things[items.iter().position(|e| e == item).unwrap()].0;
            assert!((mass / expected - 1.0).abs() < 0.1, "{first:?}");
            assert!((GAIN_DB.0..=GAIN_DB.1).contains(&first.gain_db));
        }
    }

    #[test]
    fn a_thing_that_is_only_set_down_is_silent() {
        let (heard, _) = drop_onto_floor(&[(5.0, ImpactMaterial::Steel, 0.005)]);
        assert!(heard.is_empty(), "{heard:?}");
    }

    #[test]
    fn harder_blows_are_louder_within_bounds() {
        assert_eq!(gain_db(0.01), -24.0);
        assert_eq!(gain_db(1000.0), -4.0);
        assert!((gain_db(10.0_f32.sqrt()) + 14.0).abs() < 1e-3);
    }

    #[test]
    fn every_clip_is_heard_and_centred() {
        for clip in ImpactClip::ALL {
            let samples = synthesize(clip, 44_100.0);
            let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            let mean = samples.iter().sum::<f32>() / samples.len() as f32;
            assert!(peak > 0.4 && peak < 0.96 && mean.abs() < 0.01, "{clip:?}: {peak} {mean}");
        }
    }
}
