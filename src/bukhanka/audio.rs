//! The van's sound: four channels, what the cab and the garage do to it, and the loops of the
//! engine, gears and tyres. Each voice gets its own distance gain and pan, from the player's eye.
//! The clips are made by `examples/synth_audio.rs` and only loaded here.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart, HingeKind, HingePart};
use super::atmos_weather::{AtmosControlState, WeatherPreset};
use super::body_layout::inside_van;
use super::engine_sim::EngineSimState;
use super::inventory::{HandsState, MechanicSfx};
use super::player::{FirstPersonPlayer, PlayerCamera};
use super::settings::{GameSettings, Volumes};
use super::surface::Surface;

/// Engine, starter, gears, tyres and belt: low-passed by the cab, with reverb.
#[derive(Resource)]
pub struct EngineChan;
/// Tools, doors and things that fall, with reverb.
#[derive(Resource)]
pub struct SfxChan;
#[derive(Resource)]
pub struct AmbientChan;
#[derive(Resource)]
pub struct UiChan;

#[derive(Resource)]
struct FxHandles {
    low_pass: FilterHandle,
    engine_reverb: ReverbHandle,
    sfx_reverb: ReverbHandle,
    /// The player's volume on the engine, effects, ambient and interface tracks. The channels' own
    /// volume would not do: every sound that sets its loudness overwrites it.
    volumes: [VolumeControlHandle; 4],
}

/// Decibels for a loudness of 0..1.
pub fn gain_db(gain: f32) -> f32 {
    if gain <= 0.001 { SILENT_DB } else { 20.0 * gain.log10() }
}

/// What the settings make of the four tracks, in the order of `FxHandles::volumes`.
fn track_db(v: Volumes) -> [f32; 4] {
    [v.engine, v.effects, v.ambient, v.interface].map(|own| gain_db(v.master * own))
}

fn apply_volumes(settings: Res<GameSettings>, mut fx: ResMut<FxHandles>, mut sent: Local<Option<[f32; 4]>>) {
    let want = track_db(settings.volume);
    // Nothing is sent while all is as built, and nothing twice.
    if want == sent.unwrap_or([0.0; 4]) {
        return;
    }
    for (handle, db) in fx.volumes.iter_mut().zip(want) {
        handle.set_volume(db, AudioTween::linear(Duration::from_millis(50)));
    }
    info!("audio: track volumes {want:?} dB");
    *sent = Some(want);
}

/// Low-pass of the engine heard outdoors, from a shut cab, and with a door or the cover open, Hz.
pub const CUTOFF_OPEN_HZ: f64 = 18_000.0;
pub const CUTOFF_CAB_HZ: f64 = 900.0;
pub const CUTOFF_CAB_OPEN_HZ: f64 = 4_000.0;
const REVERB_GARAGE: f32 = 0.30;
const REVERB_PIT: f32 = 0.45;
const ACOUSTIC_TWEEN_S: f32 = 0.25;

/// What the place does to the sound.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Acoustics {
    pub cutoff_hz: f64,
    pub reverb_mix: f32,
}

impl Default for Acoustics {
    fn default() -> Self {
        Self { cutoff_hz: CUTOFF_OPEN_HZ, reverb_mix: 0.0 }
    }
}

/// `eye` is in the world: the pit and the garage are where the ears are.
pub fn acoustics(in_cab: bool, cab_open: bool, eye: Vec3) -> Acoustics {
    let cutoff_hz = match (in_cab, cab_open) {
        (false, _) => CUTOFF_OPEN_HZ,
        (true, true) => CUTOFF_CAB_OPEN_HZ,
        (true, false) => CUTOFF_CAB_HZ,
    };
    let reverb_mix = if eye.x.abs() < 0.62 && (-4.01..2.96).contains(&eye.z) && eye.y < 0.45 {
        REVERB_PIT
    } else if eye.x.abs() < 4.85 && (-5.05..4.70).contains(&eye.z) && eye.y < 4.45 {
        REVERB_GARAGE
    } else {
        0.0
    };
    Acoustics { cutoff_hz, reverb_mix }
}

/// Engine speed each of the three layers was recorded at.
pub const LAYER_RPM: [f32; 3] = [840.0, 1680.0, 3200.0];

/// Amplitude and playback rate of each layer. Neighbours cross over at equal power.
pub fn engine_layers(rpm: f32) -> [(f32, f64); 3] {
    let mut amp = [0.0_f32; 3];
    if rpm <= LAYER_RPM[0] {
        amp[0] = 1.0;
    } else if rpm >= LAYER_RPM[2] {
        amp[2] = 1.0;
    } else {
        let low = usize::from(rpm >= LAYER_RPM[1]);
        let along = (rpm / LAYER_RPM[low]).ln() / (LAYER_RPM[low + 1] / LAYER_RPM[low]).ln();
        (amp[low + 1], amp[low]) = (along * FRAC_PI_2).sin_cos();
    }
    std::array::from_fn(|i| (amp[i], f64::from((rpm / LAYER_RPM[i]).clamp(0.5, 2.0))))
}

/// A missing cylinder is heard as a dip in the first half of each beat.
pub fn misfire_gain(missing: u8, beat: f32) -> f32 {
    if beat < 0.5 { 1.0 - 0.15 * f32::from(missing.min(4)) } else { 1.0 }
}

const SILENT_DB: f32 = -60.0;

/// Level and rate of the straight-cut gears at this road speed.
pub fn whine(speed: f32) -> (f32, f64) {
    let speed = speed.abs();
    if speed < 0.5 {
        return (SILENT_DB, 0.35);
    }
    (-24.0 + 12.0 * ((speed - 0.5) / 15.0).min(1.0), f64::from((speed / 10.0).clamp(0.35, 2.5)))
}

/// The tyre loops, in the order `roll` names them.
const ROLL_CLIPS: [&str; 4] = ["roll_asphalt.wav", "roll_dirt.wav", "roll_mud.wav", "roll_snow.wav"];

/// Which tyre loop this ground takes, how loud and how fast.
pub fn roll(speed: f32, surface: Surface) -> (usize, f32, f64) {
    let (which, trim) = match surface {
        Surface::Asphalt | Surface::WetAsphalt => (0, 0.0),
        Surface::Ice => (0, -6.0),
        Surface::Dirt | Surface::Grass => (1, 0.0),
        Surface::Mud => (2, 0.0),
        Surface::PackedSnow | Surface::DeepSnow => (3, 0.0),
    };
    let speed = speed.abs();
    let db = if speed < 0.5 { SILENT_DB } else { -26.0 + 16.0 * (speed / 20.0).min(1.0) + trim };
    (which, db, f64::from((0.7 + speed / 30.0).min(1.4)))
}

/// Distance gain in dB, and pan (-1 left, 1 right), of a source `to_source` away from the ear whose
/// right-hand side is `right`. Full level within `ref_m`.
pub fn spatial_mix(to_source: Vec3, right: Vec3, ref_m: f32) -> (f32, f32) {
    let db = -20.0 * (to_source.length() / ref_m).max(1.0).log10();
    (db, to_source.normalize_or_zero().dot(right) * 0.8)
}

/// The engine is at full level within this of the ear.
pub const ENGINE_NEAR_M: f32 = 2.0;

/// Where the engine's sound comes from, in the van's own frame.
pub fn engine_at(registry: &BukhankaRegistry) -> Vec3 {
    registry.part_centers.get("Part_UMZ417_Block").copied().unwrap_or(Vec3::new(0.0, 0.9, 1.2))
}

/// Every clip but the impacts', for the game to load and the tests to check.
pub const CLIPS: [&str; 21] = [
    "umz417_idle.wav",
    "umz417_load.wav",
    "umz417_high.wav",
    "starter.wav",
    "rain.wav",
    "gear_whine.wav",
    "roll_asphalt.wav",
    "roll_dirt.wav",
    "roll_mud.wav",
    "roll_snow.wav",
    "belt_squeal.wav",
    "tyre_leak.wav",
    "ratchet.wav",
    "metal_drop.wav",
    "door_slam.wav",
    "pour_glug.wav",
    "switch_click.wav",
    "error_buzz.wav",
    "gear_grind.wav",
    "air_hiss.wav",
    "tire_thump.wav",
];

#[derive(Resource)]
struct Clips(std::collections::HashMap<&'static str, Handle<AudioSource>>);

impl Clips {
    fn get(&self, name: &str) -> Handle<AudioSource> {
        self.0[name].clone()
    }
}

fn load_clips(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(Clips(CLIPS.iter().map(|&name| (name, asset_server.load(format!("audio/{name}")))).collect()));
}

/// Decides the acoustics from the state of the van and of the player. Needs no sound device.
pub fn update_acoustics(
    sim: Res<EngineSimState>,
    body: Query<&Transform, With<FirstPersonPlayer>>,
    eye: Query<&GlobalTransform, With<PlayerCamera>>,
    hinges: Query<(&HingePart, Option<&DetachablePart>)>,
    mut place: ResMut<Acoustics>,
) {
    let (Ok(body), Ok(eye)) = (body.single(), eye.single()) else { return };
    let local = Quat::from_rotation_y(-sim.veh_yaw) * (body.translation - sim.veh_pos);
    // `is_open` turns on the click; the panel itself is still swinging.
    let cab_open = hinges.iter().any(|(hinge, part)| {
        matches!(
            hinge.kind,
            HingeKind::DoorFL
                | HingeKind::DoorFR
                | HingeKind::CargoDoorR
                | HingeKind::RearDoorL
                | HingeKind::RearDoorR
                | HingeKind::EngineDoghouse
        ) && (hinge.is_open || part.is_some_and(|p| !p.installed))
    });
    place.set_if_neq(acoustics(sim.driving_mode || inside_van(local), cab_open, eye.translation()));
}

/// Sends a change to the effects once: a tween sent again would start over from where it is.
fn apply_acoustics(
    time: Res<Time>,
    place: Res<Acoustics>,
    mut fx: ResMut<FxHandles>,
    mut sent: Local<Option<Acoustics>>,
    mut since: Local<Option<f32>>,
) {
    if *sent != Some(*place) {
        let tween = AudioTween::linear(Duration::from_secs_f32(ACOUSTIC_TWEEN_S));
        fx.low_pass.set_cutoff(place.cutoff_hz, tween.clone());
        fx.engine_reverb.set_mix(place.reverb_mix, tween.clone());
        fx.sfx_reverb.set_mix(place.reverb_mix, tween);
        info!("audio: cutoff -> {} Hz, reverb {:.2}", place.cutoff_hz, place.reverb_mix);
        *sent = Some(*place);
        *since = Some(0.0);
    } else if let Some(waited) = since.as_mut() {
        *waited += time.delta_secs();
        // The effect cannot be asked where it is: this is when its tween ends.
        if *waited >= ACOUSTIC_TWEEN_S {
            info!("audio: cutoff {} Hz reached after {:.2} s", place.cutoff_hz, waited);
            *since = None;
        }
    }
}

/// One-shots for what the hands do.
fn play_mechanic_sfx(
    clips: Res<Clips>,
    sfx: Res<AudioChannel<SfxChan>>,
    ui: Res<AudioChannel<UiChan>>,
    mut hands: ResMut<HandsState>,
) {
    while let Some(wanted) = hands.pending_sfx.pop_front() {
        let (clip, db) = match wanted {
            MechanicSfx::ErrorBuzz => {
                ui.play(clips.get("error_buzz.wav")).with_volume(-13.0);
                continue;
            }
            MechanicSfx::RatchetClick => ("ratchet.wav", -8.0),
            MechanicSfx::MetalDrop => ("metal_drop.wav", -9.0),
            MechanicSfx::DoorSlam => ("door_slam.wav", -6.5),
            MechanicSfx::PourGlug | MechanicSfx::DripPlink => ("pour_glug.wav", -11.0),
            MechanicSfx::SwitchClick | MechanicSfx::JackPump | MechanicSfx::BackpackZip | MechanicSfx::WipeRag => {
                ("switch_click.wav", -10.0)
            }
            MechanicSfx::GearGrind => ("gear_grind.wav", -8.0),
            MechanicSfx::TireHiss => ("air_hiss.wav", -10.0),
            MechanicSfx::TireThump => ("tire_thump.wav", -8.0),
        };
        sfx.play(clips.get(clip)).with_volume(db);
    }
}

#[derive(Default)]
struct Voices {
    layers: [Option<Handle<AudioInstance>>; 3],
    starter: Option<Handle<AudioInstance>>,
    whine: Option<Handle<AudioInstance>>,
    roll: [Option<Handle<AudioInstance>>; 4],
    rain: Option<Handle<AudioInstance>>,
}

/// Seconds between updates of the loops.
const TICK_S: f32 = 0.05;

/// Starts `clip` once, silent, and then sets how it is to sound. Nothing is set until the clip has
/// loaded and there is an instance, so it is set again on every tick.
fn drive_voice<C: Resource>(
    voice: &mut Option<Handle<AudioInstance>>,
    clip: Handle<AudioSource>,
    channel: &AudioChannel<C>,
    instances: &mut Assets<AudioInstance>,
    (db, rate, pan): (f32, f64, f32),
) {
    let voice = voice.get_or_insert_with(|| channel.play(clip).looped().with_volume(SILENT_DB).handle());
    if let Some(mut instance) = instances.get_mut(voice.id()) {
        let tween = AudioTween::linear(Duration::from_millis(60));
        instance.set_decibels(db.max(SILENT_DB), tween.clone());
        instance.set_playback_rate(rate, tween.clone());
        instance.set_panning(pan, tween);
    }
}

#[allow(clippy::too_many_arguments)]
fn play_vehicle_loops(
    time: Res<Time>,
    clips: Res<Clips>,
    engine: Res<AudioChannel<EngineChan>>,
    ambient: Res<AudioChannel<AmbientChan>>,
    mut instances: ResMut<Assets<AudioInstance>>,
    sim: Res<EngineSimState>,
    weather: Res<AtmosControlState>,
    registry: Res<BukhankaRegistry>,
    places: Query<&GlobalTransform>,
    ear: Query<&GlobalTransform, With<PlayerCamera>>,
    mut voices: Local<Voices>,
    mut clock: Local<(f32, f32)>,
) {
    let (since, beat) = &mut *clock;
    *since += time.delta_secs();
    if *since < TICK_S {
        return;
    }
    // Eight beats a second at most: the ticks would alias anything faster.
    *beat = (*beat + *since * (sim.rpm / 120.0).min(8.0)).fract();
    *since = 0.0;

    let root = registry.root.and_then(|r| places.get(r).ok()).copied().unwrap_or_default();
    let ear = ear.single().copied().unwrap_or_default();
    let mix = |at: Vec3, ref_m: f32| {
        spatial_mix(root.transform_point(at) - ear.translation(), ear.right().as_vec3(), ref_m)
    };
    let gearbox = registry.part_centers.get("Part_Drive_Gearbox_4Spd").copied().unwrap_or(Vec3::new(0.0, 0.7, 0.3));
    let (engine_db, engine_pan) = mix(engine_at(&registry), ENGINE_NEAR_M);
    let (gear_db, gear_pan) = mix(gearbox, ENGINE_NEAR_M);
    let (road_db, road_pan) = mix(Vec3::ZERO, 3.0);

    let missing = sim.misfire_count + u8::from(sim.sputtering);
    let dip = misfire_gain(missing, *beat);
    for (i, (amp, rate)) in engine_layers(sim.rpm).into_iter().enumerate() {
        let db = if sim.running && amp > 0.0 {
            -10.0 + 4.0 * sim.throttle + 20.0 * (amp * dip).log10() + engine_db
        } else {
            SILENT_DB
        };
        let clip = clips.get(CLIPS[i]);
        drive_voice(&mut voices.layers[i], clip, &*engine, &mut instances, (db, rate, engine_pan));
    }

    // A dead battery turns nothing, and says nothing.
    let turning = sim.starter_cranking && sim.rpm > 20.0 && !sim.running;
    let starter = (
        if turning { -9.0 + engine_db } else { SILENT_DB },
        f64::from((sim.rpm / 180.0).clamp(0.7, 1.2)),
        engine_pan,
    );
    drive_voice(&mut voices.starter, clips.get("starter.wav"), &*engine, &mut instances, starter);

    let (db, rate) = whine(sim.veh_speed);
    drive_voice(&mut voices.whine, clips.get("gear_whine.wav"), &*engine, &mut instances, (db + gear_db, rate, gear_pan));

    let (ground, db, rate) = roll(sim.veh_speed, sim.surface);
    for (i, clip) in ROLL_CLIPS.into_iter().enumerate() {
        let db = if i == ground { db + road_db } else { SILENT_DB };
        drive_voice(&mut voices.roll[i], clips.get(clip), &*engine, &mut instances, (db, rate, road_pan));
    }

    let rain = if weather.preset == WeatherPreset::Rain { -16.0 } else { SILENT_DB };
    drive_voice(&mut voices.rain, clips.get("rain.wav"), &*ambient, &mut instances, (rain, 1.0, 0.0));
}

/// The acoustics without any sound, for tests.
pub fn add_acoustics(app: &mut App) {
    app.init_resource::<Acoustics>().add_systems(Update, update_acoustics);
}

/// Goes after `AudioPlugin`: a channel's track can only be made on an audio output that exists.
pub struct FxAudioPlugin;

impl Plugin for FxAudioPlugin {
    fn build(&self, app: &mut App) {
        let mut engine = AudioTrack::new();
        // The builder's own cut-off is 1 kHz, which would muffle everything.
        let low_pass = engine.add_effect(FilterBuilder::new().mode(FilterMode::LowPass).cutoff(CUTOFF_OPEN_HZ));
        let engine_reverb = engine.add_effect(ReverbBuilder::new().feedback(0.7).damping(0.4).mix(0.0_f32));
        let mut sfx = AudioTrack::new();
        let sfx_reverb = sfx.add_effect(ReverbBuilder::new().feedback(0.7).damping(0.4).mix(0.0_f32));
        let (mut ambient, mut ui) = (AudioTrack::new(), AudioTrack::new());
        // Last on each track, so that the reverb's tail is turned down with the rest.
        let volumes = [&mut engine, &mut sfx, &mut ambient, &mut ui]
            .map(|track| track.add_effect(VolumeControlBuilder::default()));
        app.init_resource::<GameSettings>()
            .add_audio_channel_with_track::<EngineChan>(engine)
            .add_audio_channel_with_track::<SfxChan>(sfx)
            .add_audio_channel_with_track::<AmbientChan>(ambient)
            .add_audio_channel_with_track::<UiChan>(ui)
            .insert_resource(FxHandles { low_pass, engine_reverb, sfx_reverb, volumes })
            .add_systems(Update, apply_volumes);
        add_acoustics(app);
        app.add_systems(Startup, load_clips).add_systems(
            Update,
            (apply_acoustics.after(update_acoustics), play_mechanic_sfx, play_vehicle_loops)
                .run_if(resource_exists::<Clips>),
        );
    }
}
