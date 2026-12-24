//! Measures the frame time of the real game on a whole 1920x1080 screen with vsync off, the GPU and
//! CPU time of each render pass, and what an autosave costs a frame. Takes a picture of every scene.
//!
//! ```sh
//! cargo build --release --example qa_perf
//! XDG_DATA_HOME=EMPTY_DIR target/release/examples/qa_perf OUT_DIR PART [nodiag]
//! ```
//!
//! Run it from an empty folder, with `BEVY_ASSET_ROOT` set to the repository, so that no saved look
//! applies. `PART`:
//! - `scan`: many views round the garage and the hill, a second each, to find the slowest;
//! - `scenes [NAME ...]`: the scenes, or those named, some seconds each;
//! - `low ...`: the same with the lower graphics chosen, as in `low scenes`;
//! - `vsync ...`: the same with the frames waiting for the screen, as a new player has them;
//! - `ab SCENE [VARIANT ...]`: one scene with one thing at a time turned off or down, to see what each costs;
//! - `save`: autosaves every few seconds against none, the capture, the write and the size. The slot
//!   is in `target/qa-perf`, on a real disk.
//!
//! The camera is the player's own: the probe puts the player or the van somewhere and looks. What
//! the desk's keys, mouse and pads say is thrown away.

use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use avian3d::collision::CollisionDiagnostics;
use avian3d::dynamics::solver::SolverDiagnostics;
use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Rotation};
use bevy::app::{FixedMainScheduleOrder, MainScheduleOrder, SpawnScene};
use bevy::camera::Viewport;
use bevy::diagnostic::DiagnosticsStore;
use bevy::ecs::message::MessageUpdateSystems;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::light::{DirectionalLightShadowMap, VolumetricLight};
use bevy::picking::PickingSystems;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::render::view::window::prepare_windows;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{
    CursorMoved, MonitorSelection, PresentMode, PrimaryWindow, WindowFocused, WindowMode, WindowResolution,
};
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_atmos::knobs;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::BukhankaRoot;
use my_golf_4_car::bukhanka::atmos_weather::WeatherPreset;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::environment::{ShopLampLight, terrain_height_at};
use my_golf_4_car::bukhanka::loc_keys::LocKey;
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::save::io::SaveWriter;
use my_golf_4_car::bukhanka::save::{Autosave, Baseline, capture};
use my_golf_4_car::bukhanka::settings::{GameSettings, SettingsFile};
use my_golf_4_car::bukhanka::state::{AppState, PlayState};
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;
use my_golf_4_car::bukhanka::ui::theme::Tr;

/// The eye above the middle of the standing player.
const EYE_UP: f32 = 0.68;
/// Atmos makes its cloud noise, the models come in and the world settles.
const WARMUP_S: f32 = 20.0;
/// Rain and the wet ground take this long to come up.
const WEATHER_S: f32 = 18.0;
/// Fewest frames of a measurement, however long it has run.
const MIN_FRAMES: usize = 400;

type Act = Box<dyn FnMut(&mut World) + Send + Sync>;
type Ready = Box<dyn FnMut(&mut World) -> bool + Send + Sync>;

enum Step {
    Wait(f32),
    Do(Act),
    Until(&'static str, f32, Ready),
    /// Records frames for this many seconds, and at least this many of them.
    Measure(String, f32, usize),
    Picture(String),
}

/// One frame of a measurement.
#[derive(Clone, Copy)]
struct Frame {
    ms: f64,
    /// From `First` to `Last` of the main world.
    main_ms: f64,
    /// An autosave was captured in it.
    saved: bool,
    /// The render world's whole frame, and the part of it that waited for a picture to draw on:
    /// with the pipeline full that is the wait for the GPU.
    render_ms: f64,
    wait_ms: f64,
    /// The main world's schedules, and how many steps of physics the frame had.
    parts: [f64; PARTS.len()],
    ticks: u32,
    /// Summed over the steps of the frame.
    physics: Physics,
}

/// What the fixed steps took: each of their schedules, and inside the physics its parts.
#[derive(Clone, Copy, Default)]
struct Physics {
    /// FixedPreUpdate, FixedUpdate (the game's own), FixedPostUpdate (avian and what is round it).
    pre: f64,
    game: f64,
    post: f64,
    broad: f64,
    narrow: f64,
    solver: f64,
    contacts: f64,
}

/// The schedules of a frame of the main world, in their order.
const PARTS: [&str; 7] = ["First", "PreUpdate", "fixed steps", "Update", "SpawnScene", "PostUpdate", "Last"];

/// The same within a fixed step.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct FixedMark(usize);

/// Run between one schedule of the main world and the next.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Mark(usize);

#[derive(Default)]
struct RenderTimes {
    began: Option<Instant>,
    asked: Option<Instant>,
    render_ms: f64,
    wait_ms: f64,
}

/// Written in the render world, read in the main one.
#[derive(Resource, Clone, Default)]
struct RenderClock(Arc<Mutex<RenderTimes>>);

fn render_begins(clock: Res<RenderClock>) {
    clock.0.lock().unwrap().began = Some(Instant::now());
}

fn before_the_window(clock: Res<RenderClock>) {
    clock.0.lock().unwrap().asked = Some(Instant::now());
}

fn after_the_window(clock: Res<RenderClock>) {
    let mut t = clock.0.lock().unwrap();
    t.wait_ms = t.asked.map_or(0.0, |at| at.elapsed().as_secs_f64() * 1000.0);
}

fn render_ends(clock: Res<RenderClock>) {
    let mut t = clock.0.lock().unwrap();
    t.render_ms = t.began.map_or(0.0, |at| at.elapsed().as_secs_f64() * 1000.0);
}

struct Run {
    label: String,
    seconds: f32,
    least: usize,
    began: Instant,
    wall: u64,
    frames: Vec<Frame>,
    /// Sum and count of every render diagnostic, and when each was last seen.
    passes: BTreeMap<String, (f64, u32)>,
    seen: BTreeMap<String, Instant>,
    /// CPU time of every thread of the game, and of the whole machine, when it began.
    threads: BTreeMap<String, (String, u64)>,
    machine: (u64, u64),
}

/// The CPU time each of the game's threads has had, in clock ticks of 10 ms, with its name.
fn threads() -> BTreeMap<String, (String, u64)> {
    let tasks = std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten();
    tasks
        .filter_map(|task| {
            let stat = std::fs::read_to_string(task.path().join("stat")).ok()?;
            // The name is in brackets and may hold spaces; utime and stime are the 14th and 15th.
            let (head, rest) = stat.rsplit_once(')')?;
            let name = head.split_once('(')?.1.to_owned();
            let ticks = rest.split_whitespace().skip(11).take(2).filter_map(|t| t.parse::<u64>().ok()).sum();
            Some((task.file_name().to_string_lossy().into_owned(), (name, ticks)))
        })
        .collect()
}

/// Busy and all ticks of all the machine's cores together.
fn machine() -> (u64, u64) {
    let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    let all: Vec<u64> =
        stat.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|t| t.parse().ok()).collect();
    let total: u64 = all.iter().take(8).sum();
    let idle: u64 = all.iter().skip(3).take(2).sum();
    (total.saturating_sub(idle), total)
}

#[derive(Resource, Default)]
struct Probe {
    script: VecDeque<Step>,
    since: Option<Instant>,
    out: String,
    run: Option<Run>,
    /// What every measurement came to, for the table at the end.
    table: Vec<String>,
    frame_began: Option<Instant>,
    main_ms: f64,
    /// When each schedule of this frame ended, from its start.
    marks: [f64; PARTS.len()],
    ticks: u32,
    writing: bool,
    physics: Physics,
    step_at: Option<Instant>,
}

/// Keys kept down, and the van kept to the road.
#[derive(Resource, Default)]
struct Drive {
    on: bool,
}

/// The lamps `ab` has taken the shadows from.
#[derive(Resource, Default)]
struct Held(Vec<Entity>);

fn act(what: impl FnMut(&mut World) + Send + Sync + 'static) -> Step {
    Step::Do(Box::new(what))
}

fn until(what: &'static str, seconds: f32, ready: impl FnMut(&mut World) -> bool + Send + Sync + 'static) -> Step {
    Step::Until(what, seconds, Box::new(ready))
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The middle of the dirt road at `z`, as `terrain_height_at` lays it.
fn road_x(z: f32) -> f32 {
    ((z - 12.0).max(0.0) * 0.055).sin() * 6.5
}

/// Yaw and pitch of the player's camera looking along `dir`.
fn angles(dir: Vec3) -> (f32, f32) {
    let dir = dir.normalize();
    ((-dir.x).atan2(-dir.z), dir.y.asin())
}

fn turn(world: &mut World, yaw: f32, pitch: f32) {
    let mut players = world.query::<&mut FirstPersonPlayer>();
    let mut player = players.single_mut(world).expect("the player");
    (player.yaw, player.pitch) = (yaw, pitch);
}

/// Puts the player where the eye is at `eye`, looking along `yaw` and `pitch`.
fn place(world: &mut World, eye: Vec3, yaw: f32, pitch: f32) {
    let at = eye - Vec3::Y * EYE_UP;
    let mut players = world.query::<(&mut Transform, &mut Position, &mut LinearVelocity, &mut FirstPersonPlayer)>();
    let (mut tf, mut position, mut velocity, mut player) = players.single_mut(world).expect("the player");
    (tf.translation, position.0, velocity.0) = (at, at, Vec3::ZERO);
    (player.yaw, player.pitch) = (yaw, pitch);
}

fn stand(world: &mut World, eye: Vec3, look: Vec3) {
    let (yaw, pitch) = angles(look - eye);
    place(world, eye, yaw, pitch);
}

/// On the ground at `x`, `z`, with the eye at a standing man's height.
fn on_ground(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, terrain_height_at(x, z) + 1.7, z)
}

/// The van on the ground at `x`, `z`, at rest, headed along `yaw`.
fn put_van(world: &mut World, x: f32, z: f32, yaw: f32) {
    let at = Vec3::new(x, terrain_height_at(x, z) + 0.2, z);
    let facing = Quat::from_rotation_y(yaw);
    let mut vans = world.query_filtered::<
        (&mut Transform, &mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity),
        With<BukhankaRoot>,
    >();
    let (mut tf, mut position, mut rotation, mut linear, mut angular) = vans.single_mut(world).expect("the van");
    (tf.translation, tf.rotation) = (at, facing);
    (position.0, rotation.0) = (at, facing);
    (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
    let mut sim = world.resource_mut::<EngineSimState>();
    (sim.veh_pos, sim.veh_yaw, sim.veh_speed, sim.veh_pitch, sim.veh_roll) = (at, yaw, 0.0, 0.0, 0.0);
}

/// Into the driver's seat, the engine idling, looking a little down the bonnet.
fn sit(world: &mut World) {
    let mut sim = world.resource_mut::<EngineSimState>();
    (sim.driving_mode, sim.ignition_on, sim.running, sim.rpm) = (true, true, true, 900.0);
    let yaw = sim.veh_yaw + PI;
    turn(world, yaw, -0.10);
}

fn get_out(world: &mut World) {
    let mut sim = world.resource_mut::<EngineSimState>();
    (sim.driving_mode, sim.ignition_on, sim.running, sim.gear, sim.handbrake) = (false, false, false, 0, true);
}

fn weather(world: &mut World, preset: WeatherPreset, hour: f32) {
    let mut settings = world.resource_mut::<GameSettings>();
    settings.choose_weather(preset);
    settings.choose_hour(hour);
}

/// Where the player and the van go for a scene, and how long it then has to settle.
fn scene(name: &str) -> (Vec<Step>, f32) {
    use Step::*;
    const HILL_Z: f32 = 45.0;
    let rain = || act(|w| weather(w, WeatherPreset::Rain, 13.0));
    let parked = |eye: Vec3, look: Vec3| {
        vec![
            act(|w| {
                get_out(w);
                put_van(w, road_x(HILL_Z), HILL_Z, 0.0);
            }),
            Wait(1.0),
            act(move |w| stand(w, eye, look)),
        ]
    };
    let at_home = |w: &mut World| {
        get_out(w);
        put_van(w, 0.0, 0.0, 0.0);
    };
    let beside_hill = on_ground(road_x(HILL_Z) + 4.0, HILL_Z + 6.0);
    let mut steps = vec![act(move |w| w.resource_mut::<Drive>().on = false)];
    match name {
        "garage_start" => steps.extend([act(at_home), Wait(0.5), act(start_view)]),
        // The slowest the scan found in the garage.
        "garage_most" => steps.extend([act(at_home), Wait(0.5), act(|w| stand(w, MOST.0, MOST.1))]),
        "garage_night" => steps.extend([
            act(at_home),
            act(|w| weather(w, WeatherPreset::Clear, 22.5)),
            Wait(0.5),
            act(|w| stand(w, MOST.0, MOST.1)),
        ]),
        "cab" => steps.extend([act(at_home), Wait(0.5), act(sit)]),
        "hill_drive" => steps.extend([
            rain(),
            act(|w| {
                put_van(w, road_x(14.0), 14.0, 0.0);
                sit(w);
                let mut sim = w.resource_mut::<EngineSimState>();
                (sim.gear, sim.handbrake) = (0, true);
            }),
            Wait(WEATHER_S),
            act(|w| {
                put_van(w, road_x(12.0), 12.0, 0.0);
                let mut sim = w.resource_mut::<EngineSimState>();
                (sim.gear, sim.handbrake) = (1, false);
                w.resource_mut::<Drive>().on = true;
            }),
        ]),
        "hill_stand" => {
            steps.push(rain());
            steps.extend(parked(beside_hill, Vec3::new(0.0, 1.0, 0.0)));
        }
        // The other way: over the van and on up the road.
        "hill_stand_away" => {
            steps.push(rain());
            steps.extend(parked(on_ground(road_x(32.0) + 3.0, 32.0), Vec3::new(0.0, 2.0, 70.0)));
        }
        "rain_garage" => steps.extend([act(at_home), rain(), Wait(0.5), act(|w| stand(w, MOST.0, MOST.1))]),
        "hill_fog" => {
            steps.push(act(|w| weather(w, WeatherPreset::FoggyMorning, 6.4)));
            steps.extend(parked(beside_hill, Vec3::new(0.0, 1.0, 0.0)));
        }
        "hill_snow" => {
            steps.push(act(|w| weather(w, WeatherPreset::Snowfall, 13.0)));
            steps.extend(parked(beside_hill, Vec3::new(0.0, 1.0, 0.0)));
        }
        other => panic!("no scene {other}"),
    }
    let settle = match name {
        "hill_drive" => 0.5,
        "hill_stand" | "hill_stand_away" | "rain_garage" | "hill_snow" => WEATHER_S,
        _ => 6.0,
    };
    (steps, settle)
}

/// The view a new game opens on.
fn start_view(world: &mut World) {
    stand(world, Vec3::new(-2.85, 1.05 + EYE_UP, 3.15), Vec3::new(0.0, 1.10, 0.0));
}

/// The eye and what it looks at, in the slowest view of the garage.
const MOST: (Vec3, Vec3) = (Vec3::new(3.6, 1.7, -4.3), Vec3::new(0.1, 1.1, -0.8));

const SCENES: [&str; 9] = [
    "garage_start",
    "garage_most",
    "cab",
    "garage_night",
    "hill_drive",
    "hill_stand",
    "hill_stand_away",
    "rain_garage",
    "hill_fog",
];

fn measured(name: &str, label: &str, seconds: f32) -> Vec<Step> {
    let (mut steps, settle) = scene(name);
    steps.push(Step::Wait(settle));
    // The drive is as long as the road, not as long as the frames take.
    let least = if name == "hill_drive" { 0 } else { MIN_FRAMES };
    steps.push(Step::Measure(label.to_owned(), seconds, least));
    steps.push(Step::Picture(label.to_owned()));
    steps
}

fn scenes(names: &[String]) -> Vec<Step> {
    let names: Vec<String> =
        if names.is_empty() { SCENES.iter().map(|&s| s.to_owned()).collect() } else { names.to_vec() };
    names.iter().flat_map(|name| measured(name, name, 10.0)).collect()
}

/// Eight ways round from each of these, standing.
fn scan() -> Vec<Step> {
    let spots = [
        ("rear_left", Vec3::new(-3.9, 1.7, -4.3)),
        ("rear_right", Vec3::new(3.6, 1.7, -4.3)),
        ("front_left", Vec3::new(-3.9, 1.7, 4.6)),
        ("front_right", Vec3::new(3.9, 1.7, 4.6)),
        ("apron", Vec3::new(0.0, 1.7, 10.0)),
        ("yard", on_ground(7.0, 18.0)),
        ("hill", on_ground(4.0, 45.0)),
    ];
    let mut steps = Vec::new();
    for (name, eye) in spots {
        for i in 0..8 {
            let yaw = i as f32 * PI / 4.0;
            steps.push(act(move |w| place(w, eye, yaw, -0.12)));
            steps.push(Step::Wait(0.8));
            steps.push(Step::Measure(format!("scan_{name}_{}", i * 45), 1.0, 0));
        }
    }
    steps
}

/// Turns one thing off or down, or back.
fn variant(world: &mut World, name: &str, on: bool) {
    let knob = |name: &str, low: f32, usual: f32| knobs::set(name, Some(if on { low } else { usual }));
    match name {
        // Nothing changed: the picture the others are held against.
        "baseline" => {}
        "no_ssao" => world.resource_mut::<GameSettings>().ssao = Some(!on),
        "no_taa" => world.resource_mut::<GameSettings>().taa = !on,
        "no_shadows" => world.resource_mut::<GameSettings>().shadows = !on,
        "no_contact" => knob("shadows.contact", 0.0, 1.0),
        "no_shafts" => knob("shafts.strength", 0.0, 0.85),
        "shafts_14" => knob("shafts.steps", 14.0, 28.0),
        "no_clouds" => knob("clouds.quality", 0.0, 2.0),
        "clouds_low" => knob("clouds.quality", 1.0, 2.0),
        "cascades_2" => knob("shadows.cascades", 2.0, 4.0),
        "shadowmap_2048" => world.resource_mut::<DirectionalLightShadowMap>().size = if on { 2048 } else { 4096 },
        "no_lamp_shadows" => {
            if on {
                let lit: Vec<Entity> = world
                    .query_filtered::<(Entity, &SpotLight), With<ShopLampLight>>()
                    .iter(world)
                    .filter(|(_, l)| l.shadow_maps_enabled)
                    .map(|(e, _)| e)
                    .collect();
                for &lamp in &lit {
                    world.get_mut::<SpotLight>(lamp).expect("a lamp").shadow_maps_enabled = false;
                }
                world.resource_mut::<Held>().0 = lit;
            } else {
                for lamp in std::mem::take(&mut world.resource_mut::<Held>().0) {
                    world.get_mut::<SpotLight>(lamp).expect("a lamp").shadow_maps_enabled = true;
                }
            }
        }
        // A quarter of the pixels, to tell whether the GPU or the CPU holds the frame.
        "quarter_pixels" => {
            let mut cameras = world.query_filtered::<&mut Camera, With<PlayerCamera>>();
            let mut camera = cameras.single_mut(world).expect("the camera");
            camera.viewport = on.then(|| Viewport { physical_size: UVec2::new(960, 540), ..default() });
        }
        // The least there is to do: whatever a frame still takes is not the picture's.
        "bare" => {
            for one in ["no_shafts", "no_shadows", "quarter_pixels"] {
                variant(world, one, on);
            }
        }
        "steps_16" => knob("shafts.steps", 16.0, 28.0),
        "steps_20" => knob("shafts.steps", 20.0, 28.0),
        // The lamps light the air no more; the sun still does.
        "no_lamp_shafts" => {
            if on {
                let lit: Vec<Entity> = world
                    .query_filtered::<Entity, (With<ShopLampLight>, With<VolumetricLight>)>()
                    .iter(world)
                    .collect();
                for &lamp in &lit {
                    world.entity_mut(lamp).remove::<VolumetricLight>();
                }
                world.resource_mut::<Held>().0 = lit;
            } else {
                for lamp in std::mem::take(&mut world.resource_mut::<Held>().0) {
                    world.entity_mut(lamp).insert(VolumetricLight);
                }
            }
        }
        "fifo" | "mailbox" | "immediate" | "latency_1" | "latency_3" => {
            let mut windows = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
            let mut window = windows.single_mut(world).expect("a window");
            let latency = |frames| std::num::NonZero::new(frames).filter(|_| on);
            match name {
                "latency_1" => window.desired_maximum_frame_latency = latency(1),
                "latency_3" => window.desired_maximum_frame_latency = latency(3),
                _ => {
                    window.present_mode = match name {
                        _ if !on => PresentMode::AutoNoVsync,
                        "fifo" => PresentMode::Fifo,
                        "mailbox" => PresentMode::Mailbox,
                        _ => PresentMode::Immediate,
                    }
                }
            }
        }
        "no_bloom" => {
            let camera = world.query_filtered::<Entity, With<PlayerCamera>>().single(world).expect("the camera");
            if on {
                world.entity_mut(camera).remove::<Bloom>();
            } else {
                world.entity_mut(camera).insert(Bloom { intensity: 0.14, ..Bloom::NATURAL });
            }
        }
        other => panic!("no variant {other}"),
    }
}

const VARIANTS: [&str; 14] = [
    "no_ssao",
    "no_taa",
    "no_shadows",
    "no_contact",
    "no_lamp_shadows",
    "no_shafts",
    "shafts_14",
    "no_clouds",
    "clouds_low",
    "shadowmap_2048",
    "cascades_2",
    "no_bloom",
    "quarter_pixels",
    "bare",
];

fn ab(name: &str, only: &[String]) -> Vec<Step> {
    let (mut steps, settle) = scene(name);
    steps.push(Step::Wait(settle));
    // The GPU of a laptop slows as it heats: each is held against a baseline taken just before.
    let chosen: Vec<String> =
        if only.is_empty() { VARIANTS.iter().map(|&v| v.to_owned()).collect() } else { only.to_vec() };
    for v in chosen {
        steps.push(Step::Wait(2.0));
        let (on, off) = (v.clone(), v.clone());
        steps.push(Step::Measure(format!("{name}_before_{v}"), 4.0, 0));
        steps.push(act(move |w| variant(w, &on, true)));
        steps.push(Step::Wait(3.0));
        steps.push(Step::Measure(format!("{name}_{v}"), 4.0, 0));
        steps.push(Step::Picture(format!("{name}_{v}")));
        steps.push(act(move |w| variant(w, &off, false)));
    }
    steps
}

/// Autosaves against none in one view, then what a capture and a write take on their own.
fn save() -> Vec<Step> {
    use Step::*;
    let mut steps = vec![act(start_view), Wait(8.0), Measure("save_none".to_owned(), 30.0, 0)];
    steps.extend([
        act(|w| w.resource_mut::<Autosave>().every_s = 3.0),
        Measure("save_every_3s".to_owned(), 30.0, 0),
        act(|w| w.resource_mut::<Autosave>().every_s = f32::MAX),
        Wait(2.0),
        act(|w| {
            let mut captures = Vec::new();
            let mut writes = Vec::new();
            let slot = w.resource::<SaveSlot>().0.clone().expect("a slot");
            for _ in 0..20 {
                let began = Instant::now();
                let save = capture(w);
                captures.push(began.elapsed().as_secs_f64() * 1000.0);
                // Serialised, written, synced to the disk and put in place.
                let began = Instant::now();
                w.resource_mut::<SaveWriter>().write_now(&slot, save).expect("a write");
                writes.push(began.elapsed().as_secs_f64() * 1000.0);
            }
            let size = std::fs::metadata(&slot).map_or(0, |m| m.len());
            println!("QA capture ms: {}", spread(captures));
            println!("QA write ms:   {}", spread(writes));
            println!("QA slot {} holds {size} bytes", slot.display());
        }),
    ]);
    steps
}

fn spread(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    let n = all.len();
    format!("least {:.2}, median {:.2}, most {:.2} of {n}", all[0], all[n / 2], all[n - 1])
}

fn button(world: &mut World, key: LocKey) -> Option<Entity> {
    let texts: Vec<Entity> =
        world.query::<(Entity, &Tr)>().iter(world).filter(|(_, t)| t.0.key == key).map(|(e, _)| e).collect();
    texts.into_iter().find_map(|mut at| {
        loop {
            let e = world.entity(at);
            if e.contains::<Button>() {
                return Some(at);
            }
            at = e.get::<ChildOf>()?.parent();
        }
    })
}

/// From the menu into a new game, and the world settled.
fn start() -> Vec<Step> {
    use Step::*;
    vec![
        until("the main menu", 180.0, |w| *w.resource::<State<AppState>>().get() == AppState::MainMenu),
        Wait(5.0),
        // One long first frame can use up that wait before the menu is there.
        until("the New Game button", 60.0, |w| button(w, LocKey::MenuNewGame).is_some()),
        act(|w| {
            let new_game = button(w, LocKey::MenuNewGame).expect("New Game");
            w.trigger(Activate { entity: new_game });
        }),
        until("the game", 30.0, |w| {
            w.get_resource::<State<PlayState>>().is_some_and(|s| *s.get() == PlayState::Running)
                && w.contains_resource::<Baseline>()
        }),
        // No save of its own in the middle of a measurement.
        act(|w| w.resource_mut::<Autosave>().every_s = f32::MAX),
        Wait(WARMUP_S),
        act(|w| {
            let mut windows = w.query_filtered::<&Window, With<PrimaryWindow>>();
            let window = windows.single(w).expect("a window");
            let surface = window.physical_size();
            let (present, scale) = (window.present_mode, window.scale_factor());
            let mut cameras = w.query_filtered::<&Camera, With<PlayerCamera>>();
            let viewport = cameras.single(w).ok().and_then(Camera::physical_viewport_size);
            println!("QA window {surface} physical, scale {scale}, {present:?}; the camera draws {viewport:?}");
        }),
    ]
}

fn report(run: Run, out: &str) -> String {
    let n = run.frames.len();
    let mut ms: Vec<f64> = run.frames.iter().map(|f| f.ms).collect();
    let total: f64 = ms.iter().sum();
    let mean = total / n as f64;
    let csv: String = run
        .frames
        .iter()
        .map(|f| format!("{:.3},{:.3},{:.3},{:.3},{}\n", f.ms, f.main_ms, f.render_ms, f.wait_ms, u8::from(f.saved)))
        .collect();
    let _ = std::fs::write(format!("{out}/{}.csv", run.label), format!("ms,main_ms,render_ms,wait_ms,saved\n{csv}"));
    ms.sort_by(f64::total_cmp);
    let slowest = (n / 100).max(1);
    let low = ms[n - slowest..].iter().sum::<f64>() / slowest as f64;
    let average = |of: fn(&Frame) -> f64| run.frames.iter().map(of).sum::<f64>() / n as f64;
    let (main, render, wait) = (average(|f| f.main_ms), average(|f| f.render_ms), average(|f| f.wait_ms));
    let over = ms.iter().filter(|&&m| m > 1000.0 / 60.0).count();
    let mut passes: Vec<(&str, f64)> =
        run.passes.iter().map(|(name, &(sum, count))| (name.as_str(), sum / f64::from(count))).collect();
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let of = |end: &str| {
        passes
            .iter()
            .filter_map(|&(name, value)| Some((name.strip_prefix("render/")?.strip_suffix(end)?, value)))
            .collect::<Vec<_>>()
    };
    let (gpu, cpu) = (of("/elapsed_gpu"), of("/elapsed_cpu"));
    // A span within a span is not counted twice.
    let outer = |all: &[(&str, f64)]| all.iter().filter(|p| !p.0.contains('/')).map(|p| p.1).sum::<f64>();
    let (gpu_sum, cpu_sum) = (outer(&gpu), outer(&cpu));
    let every: String = passes.iter().map(|(name, value)| format!("{value:.3} {name}\n")).collect();
    let _ = std::fs::write(format!("{out}/{}.passes.txt", run.label), every);
    let line = format!(
        "{:<28} {n:>5} frames, {:>6.1} fps mean ({mean:.2} ms), median {:.2}, p99 {:.2}, 1% low {:>6.1} fps, \
         worst {:.2} ms, over 16.7 ms: {over}, main world {main:.2} ms, render world {render:.2} ms of which waiting \
         {wait:.2}, passes GPU {gpu_sum:.2} CPU {cpu_sum:.2} ms",
        run.label,
        1000.0 / mean,
        ms[n / 2],
        ms[(n * 99 / 100).min(n - 1)],
        1000.0 / low,
        ms[n - 1],
    );
    println!("QA {line}");
    println!("QA   at unix {}..{}", run.wall, unix());
    let list = |all: &[(&str, f64)]| {
        all.iter().take(14).map(|(name, value)| format!("{name} {value:.2}")).collect::<Vec<_>>().join(", ")
    };
    // Which threads the frame's CPU time went to, and how busy the machine was with everything.
    let mut spent: Vec<(String, f64)> = threads()
        .into_iter()
        .map(|(id, (name, ticks))| {
            let before = run.threads.get(&id).map_or(0, |t| t.1);
            (name, ticks.saturating_sub(before) as f64 * 10.0 / n as f64)
        })
        .collect();
    spent.sort_by(|a, b| b.1.total_cmp(&a.1));
    let all: f64 = spent.iter().map(|t| t.1).sum();
    let now = machine();
    let busy = (now.0 - run.machine.0) as f64 / (now.1 - run.machine.1).max(1) as f64;
    let top: Vec<String> = spent.iter().take(5).map(|(name, ms)| format!("{name} {ms:.1}")).collect();
    println!(
        "QA   CPU ms a frame by thread: {}; all threads {all:.1}; the machine's cores {:.0} % busy",
        top.join(", "),
        busy * 100.0
    );
    let parts: Vec<String> = PARTS
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{name} {:.2}", run.frames.iter().map(|f| f.parts[i]).sum::<f64>() / n as f64))
        .collect();
    let ticks = run.frames.iter().map(|f| f64::from(f.ticks)).sum::<f64>() / n as f64;
    println!("QA   main world ms: {}; {ticks:.2} physics steps a frame", parts.join(", "));
    let steps = run.frames.iter().map(|f| f64::from(f.ticks)).sum::<f64>().max(1.0);
    let each = |of: fn(&Physics) -> f64| run.frames.iter().map(|f| of(&f.physics)).sum::<f64>() / steps;
    println!(
        "QA   a step ms: FixedPreUpdate {:.2}, FixedUpdate {:.2}, FixedPostUpdate {:.2} of which broad {:.2}, \
         narrow {:.2}, solver {:.2}; {:.0} contacts",
        each(|p| p.pre),
        each(|p| p.game),
        each(|p| p.post),
        each(|p| p.broad),
        each(|p| p.narrow),
        each(|p| p.solver),
        each(|p| p.contacts),
    );
    if !gpu.is_empty() {
        println!("QA   gpu ms: {}", list(&gpu));
        println!("QA   cpu ms: {}", list(&cpu));
    }
    let saved: Vec<usize> = (0..n).filter(|&i| run.frames[i].saved).collect();
    if !saved.is_empty() {
        for i in saved {
            let around = &run.frames[i.saturating_sub(1)..(i + 4).min(n)];
            let times: Vec<String> =
                around.iter().map(|f| format!("{}{:.2}", if f.saved { "*" } else { "" }, f.ms)).collect();
            println!(
                "QA   autosave: frames round it {} ms (* captured, main world {:.2} ms)",
                times.join(" "),
                run.frames[i].main_ms
            );
        }
    }
    line
}

/// The first thing of a frame: what the frame before took.
fn frame_starts(mut probe: ResMut<Probe>, writer: Res<SaveWriter>, clock: Res<RenderClock>) {
    let now = Instant::now();
    let saved = writer.busy() && !probe.writing;
    probe.writing = writer.busy();
    let main_ms = probe.main_ms;
    let marks = probe.marks;
    let parts = std::array::from_fn(|i| marks[i] - if i == 0 { 0.0 } else { marks[i - 1] });
    let ticks = std::mem::take(&mut probe.ticks);
    let physics = std::mem::take(&mut probe.physics);
    if let Some(was) = probe.frame_began.replace(now)
        && let Some(run) = &mut probe.run
    {
        let (render_ms, wait_ms) = {
            let t = clock.0.lock().unwrap();
            (t.render_ms, t.wait_ms)
        };
        run.frames.push(Frame {
            ms: (now - was).as_secs_f64() * 1000.0,
            main_ms,
            saved,
            render_ms,
            wait_ms,
            parts,
            ticks,
            physics,
        });
    }
}

fn frame_ends(mut probe: ResMut<Probe>) {
    if let Some(began) = probe.frame_began {
        probe.main_ms = began.elapsed().as_secs_f64() * 1000.0;
        probe.marks[PARTS.len() - 1] = probe.main_ms;
    }
}

/// Between the fixed schedules of one step.
fn step_mark(at: usize) -> impl FnMut(ResMut<Probe>) {
    move |mut probe: ResMut<Probe>| {
        let now = Instant::now();
        let Some(was) = probe.step_at.replace(now) else { return };
        let ms = (now - was).as_secs_f64() * 1000.0;
        match at {
            1 => probe.physics.pre += ms,
            2 => probe.physics.game += ms,
            3 => probe.physics.post += ms,
            _ => {}
        }
    }
}

fn tick(mut probe: ResMut<Probe>, collision: Res<CollisionDiagnostics>, s: Res<SolverDiagnostics>) {
    probe.ticks += 1;
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    probe.physics.broad += ms(collision.broad_phase);
    probe.physics.narrow += ms(collision.narrow_phase);
    probe.physics.solver += ms(s.prepare_constraints
        + s.update_velocity_increments
        + s.integrate_velocities
        + s.warm_start
        + s.solve_constraints
        + s.integrate_positions
        + s.relax_velocities
        + s.apply_restitution
        + s.finalize
        + s.store_impulses
        + s.swept_ccd);
    probe.physics.contacts += f64::from(collision.contact_count);
}

fn read_passes(mut probe: ResMut<Probe>, store: Res<DiagnosticsStore>) {
    let Some(run) = &mut probe.run else { return };
    for diagnostic in store.iter() {
        let path = diagnostic.path().as_str();
        if !path.starts_with("render/") || !path.contains("/elapsed_") {
            continue;
        }
        let Some(latest) = diagnostic.measurement() else { continue };
        if latest.time < run.began || run.seen.get(path) == Some(&latest.time) {
            continue;
        }
        run.seen.insert(path.to_owned(), latest.time);
        let pass = run.passes.entry(path.to_owned()).or_default();
        pass.0 += latest.value;
        pass.1 += 1;
    }
}

fn run_script(world: &mut World) {
    let Some(mut step) = world.resource_mut::<Probe>().script.pop_front() else {
        let probe = world.resource::<Probe>();
        println!("QA ---- all");
        for line in &probe.table {
            println!("QA {line}");
        }
        world.write_message(AppExit::Success);
        return;
    };
    let now = Instant::now();
    let since = *world.resource_mut::<Probe>().since.get_or_insert(now);
    let waited = (now - since).as_secs_f32();
    let done = match &mut step {
        Step::Wait(seconds) => waited >= *seconds,
        Step::Do(what) => {
            what(world);
            true
        }
        Step::Until(what, limit, ready) => {
            let ready = ready(world);
            if !ready && waited > *limit {
                println!("QA FAIL waited {limit} s for {what}");
                world.write_message(AppExit::error());
            }
            ready
        }
        Step::Measure(label, seconds, least) => {
            let mut probe = world.resource_mut::<Probe>();
            match probe.run.as_ref().map(|r| r.frames.len()) {
                None => {
                    probe.run = Some(Run {
                        label: label.clone(),
                        seconds: *seconds,
                        least: *least,
                        began: now,
                        wall: unix(),
                        frames: Vec::new(),
                        passes: BTreeMap::new(),
                        seen: BTreeMap::new(),
                        threads: threads(),
                        machine: machine(),
                    });
                    false
                }
                Some(frames) => {
                    let done = waited >= *seconds && frames >= (*least).max(1);
                    if done {
                        let run = probe.run.take().expect("a run");
                        debug_assert!(run.seconds == *seconds && run.least == *least);
                        let out = probe.out.clone();
                        let line = report(run, &out);
                        probe.table.push(line);
                        where_we_are(world);
                    }
                    done
                }
            }
        }
        Step::Picture(name) => {
            if world.resource::<Probe>().since == Some(now) {
                let path = format!("{}/{name}.png", world.resource::<Probe>().out);
                world.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            }
            waited >= 1.0
        }
    };
    let mut probe = world.resource_mut::<Probe>();
    if done {
        probe.since = None;
    } else {
        probe.script.push_front(step);
    }
}

/// So that a scene that did not go where it was sent is seen.
fn where_we_are(world: &mut World) {
    let mut cameras = world.query_filtered::<&GlobalTransform, With<PlayerCamera>>();
    let eye = cameras.single(world).map(GlobalTransform::translation).unwrap_or_default();
    let sim = world.resource::<EngineSimState>();
    println!(
        "QA   eye {eye:.1}, van {:.1} at {:.1} m/s, in the cab {}, engine {}",
        sim.veh_pos, sim.veh_speed, sim.driving_mode, sim.running
    );
}

/// The game hears only what the probe presses: gas, and the road followed.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<LookCaptureState>,
    drive: Res<Drive>,
    sim: Res<EngineSimState>,
) {
    keys.reset_all();
    mouse.reset_all();
    capture.captured = true;
    if !drive.on {
        return;
    }
    keys.press(KeyCode::KeyW);
    let ahead = sim.veh_pos.z + 7.0;
    let wanted = (road_x(ahead) - sim.veh_pos.x).atan2(ahead - sim.veh_pos.z);
    let off = (wanted - sim.veh_yaw + PI).rem_euclid(2.0 * PI) - PI;
    if off > 0.06 {
        keys.press(KeyCode::KeyA);
    } else if off < -0.06 {
        keys.press(KeyCode::KeyD);
    }
}

fn nothing_from_the_desk(
    mut keys: ResMut<Messages<KeyboardInput>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut motion: ResMut<Messages<MouseMotion>>,
    mut moved: ResMut<Messages<CursorMoved>>,
    mut lost: ResMut<Messages<KeyboardFocusLost>>,
    mut focus: ResMut<Messages<WindowFocused>>,
) {
    keys.clear();
    buttons.clear();
    motion.clear();
    moved.clear();
    lost.clear();
    focus.clear();
}

/// The folder for the slot of the `save` part: on the disk, and the probe's own.
fn slot_on_disk() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/qa-perf");
    std::fs::create_dir_all(&dir).expect("target/qa-perf");
    std::fs::write(dir.join("qa_probe.marker"), "").expect("the probe's marker");
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("slot.ron") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    dir.join("slot.ron")
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let nodiag = args.iter().any(|a| a == "nodiag");
    args.retain(|a| a != "nodiag");
    let out = args.first().cloned().unwrap_or_else(|| ".".to_owned());
    let mut at = 1;
    let mut steps = start();
    while let Some(word @ ("low" | "vsync")) = args.get(at).map(String::as_str) {
        steps.push(if word == "low" {
            act(|w| w.resource_mut::<GameSettings>().set_low_graphics(true))
        } else {
            act(|w| variant(w, "fifo", true))
        });
        at += 1;
    }
    let part = args.get(at).cloned().unwrap_or_else(|| "scenes".to_owned());
    let rest = args.get(at + 1..).unwrap_or_default().to_vec();
    std::fs::create_dir_all(&out).expect("the output folder");
    steps.extend(match part.as_str() {
        "scan" => scan(),
        "scenes" => scenes(&rest),
        "ab" => ab(rest.first().map_or("garage_most", String::as_str), rest.get(1..).unwrap_or_default()),
        "save" => save(),
        other => panic!("no part {other}"),
    });

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>().set(WindowPlugin {
        primary_window: Some(Window {
            title: "Bukhanka performance".to_owned(),
            resolution: WindowResolution::new(1920, 1080),
            // A windowed one is cut short by the panel and the title bar.
            mode: WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            present_mode: PresentMode::AutoNoVsync,
            ..default()
        }),
        ..default()
    }))
    .add_plugins(BukhankaGamePlugin)
    .insert_resource(WinitSettings { focused_mode: UpdateMode::Continuous, unfocused_mode: UpdateMode::Continuous })
    // Nobody's settings are read or written, and only `save` keeps a game.
    .insert_resource(SettingsFile(None))
    .insert_resource(SaveSlot((part == "save").then(slot_on_disk)))
    .init_resource::<Drive>()
    .init_resource::<Held>()
    .insert_resource(Probe { script: steps.into(), out, ..default() })
    .add_systems(First, (nothing_from_the_desk.after(MessageUpdateSystems).before(PickingSystems::Input), frame_starts))
    .add_systems(PreUpdate, keys.after(InputSystems))
    .add_systems(Update, (read_passes, run_script).chain())
    .add_systems(Last, frame_ends)
    .add_systems(FixedLast, tick);
    let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
    order.insert_after(First, Mark(0));
    order.insert_after(PreUpdate, Mark(1));
    order.insert_after(RunFixedMainLoop, Mark(2));
    order.insert_after(Update, Mark(3));
    order.insert_after(SpawnScene, Mark(4));
    order.insert_after(PostUpdate, Mark(5));
    for i in 0..PARTS.len() - 1 {
        app.add_systems(Mark(i), move |mut probe: ResMut<Probe>| {
            if let Some(began) = probe.frame_began {
                probe.marks[i] = began.elapsed().as_secs_f64() * 1000.0;
            }
        });
    }
    let mut order = app.world_mut().resource_mut::<FixedMainScheduleOrder>();
    order.insert_after(FixedFirst, FixedMark(0));
    order.insert_after(FixedPreUpdate, FixedMark(1));
    order.insert_after(FixedUpdate, FixedMark(2));
    order.insert_after(FixedPostUpdate, FixedMark(3));
    for i in 0..4 {
        app.add_systems(FixedMark(i), step_mark(i));
    }
    let clock = RenderClock::default();
    app.insert_resource(clock.clone());
    app.sub_app_mut(RenderApp).insert_resource(clock).add_systems(
        Render,
        (
            render_begins.before(RenderSystems::ExtractCommands),
            before_the_window.before(prepare_windows).in_set(RenderSystems::PrepareViews),
            after_the_window.after(prepare_windows).in_set(RenderSystems::PrepareViews),
            render_ends.after(RenderSystems::PostCleanup),
        ),
    );
    if !nodiag {
        app.add_plugins(RenderDiagnosticsPlugin);
    }
    app.run();
}
