//! Runs the real game through Phase 7: the cold and warm start on the real keys, the exhaust, the
//! wipers and needles at 0, 50 and 100%, both steering locks, the boots, mud off the wheels, sparks.
//!
//! `cargo run --example qa_cab -- OUT_DIR`

use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Rotation};
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::window::PresentMode;
use bevy_kira_audio::{AudioInstance, PlaybackState};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{AnimGaugeNeedle, BukhankaRegistry, BukhankaRoot, DetachablePart, HingePart};
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use my_golf_4_car::bukhanka::cab_controls::CabControlsState;
use my_golf_4_car::bukhanka::engine_sim::{DriveMode, EngineSimState, needle_rotation};
use my_golf_4_car::bukhanka::environment::terrain_height_at;
use my_golf_4_car::bukhanka::flexible_wiring::{CableEnd, Harness, HeldEnd, cable_label};
use my_golf_4_car::bukhanka::gearbox_sim::PartCondition;
use my_golf_4_car::bukhanka::inventory::{HandsState, PhysicalItem, WorkshopKind};
use my_golf_4_car::bukhanka::mud::VanMud;
use my_golf_4_car::bukhanka::particles::{PuffParticle, SparkLight};
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::player_character::FpSegment;

/// Atmos makes its cloud noise for about 12 s after start.
const WARMUP_S: f32 = 22.0;

#[derive(Clone, Copy)]
enum Step {
    Wait(f32),
    Weather(WeatherPreset),
    /// Into the cab with the key on, the engine stopped, this choke and coolant.
    Cold(f32, f32),
    /// Holds X until the engine runs or the seconds are over, and says which.
    Crank(&'static str, f32),
    /// Keeps the engine turning over at idle, or lets it be.
    Idle(bool),
    Coolant(f32),
    Choke(f32),
    WearPiston(f32),
    View(Vec3, Vec3),
    /// Back to the player's own eyes.
    OwnEyes,
    Wipers(f32),
    Needles(Option<f32>),
    Hold(Option<KeyCode>),
    Ignition(bool),
    Van(Vec2, f32),
    Drive(bool),
    Walk(Vec3),
    Mud(f32),
    Pull(&'static str, CableEnd),
    Report(&'static str),
    Shot(&'static str),
    /// Looks at a spark the moment there is one, and takes it.
    SparkShot(&'static str),
    /// Swings a door or the engine cover, as a click does.
    Hinge(&'static str, bool),
    Latches(bool),
    /// Takes the 13 mm wrench into the right hand, or puts it back.
    Wrench(bool),
    /// How many sounds are playing.
    Voices(&'static str),
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    let exhaust = View(Vec3::new(-2.5, 0.95, -3.1), Vec3::new(-1.1, 0.40, -1.9));
    let wipers = View(Vec3::new(0.0, 1.68, 3.35), Vec3::new(0.0, 1.55, 1.9));
    let dash = View(Vec3::new(0.60, 1.36, 1.44), Vec3::new(0.60, 1.27, 1.75));
    let rim = View(Vec3::new(-0.05, 1.75, 1.25), Vec3::new(0.62, 1.12, 1.55));
    let side = View(Vec3::new(-5.0, 1.5, 0.3), Vec3::new(0.0, 0.8, 0.0));
    let legs = View(Vec3::new(0.60, 1.90, 0.95), Vec3::new(0.60, 1.05, 1.60));
    if std::env::var("QA_AUDIO").is_ok() {
        return sound_script();
    }
    vec![
        // 1. The cold start, on the real keys.
        Weather(WeatherPreset::Snowfall), Wait(3.0),
        Cold(0.0, -6.0), Wait(0.5), Crank("-6 C, choke in", 8.0), Wait(1.0),
        Cold(1.0, -6.0), Wait(0.5), Crank("-6 C, choke out", 8.0), Wait(1.0),
        Cold(0.0, 85.0), Wait(0.5), Crank("warm, choke in", 4.0), Wait(1.0),
        // 2. The exhaust.
        Weather(WeatherPreset::Clear), Wait(3.0), exhaust, Idle(true),
        Coolant(5.0), Choke(1.0), Wait(3.0), Report("rich"), Shot("smoke_black"),
        Choke(0.0), Wait(3.0), Report("cold"), Shot("smoke_white"),
        Coolant(85.0), WearPiston(0.3), Wait(3.0), Report("worn piston"), Shot("smoke_blue"),
        WearPiston(1.0), Wait(3.0), Report("warm and healthy"), Idle(false),
        // 3. Wipers and needles, key off so that both stay where they are put.
        Ignition(false), wipers, Wipers(0.0), Wait(1.0), Shot("wipers_000"),
        Wipers(0.5), Wait(0.5), Shot("wipers_050"), Wipers(1.0), Wait(0.5), Shot("wipers_100"), Wipers(0.0),
        dash, Needles(Some(0.0)), Wait(1.0), Shot("needles_000"), Needles(Some(0.5)), Wait(0.5), Shot("needles_050"),
        Needles(Some(1.0)), Wait(0.5), Shot("needles_100"), Needles(None),
        // 4. Full lock both ways.
        OwnEyes, Hold(Some(KeyCode::KeyA)), Wait(3.0), Report("full left"), Shot("lock_left"), rim, Wait(0.3), Shot("lock_left_side"), OwnEyes,
        Hold(Some(KeyCode::KeyD)), Wait(5.0), Report("full right"), Shot("lock_right"), rim, Wait(0.3), Shot("lock_right_side"), Hold(None),
        OwnEyes, Wait(2.0), Shot("driver_eyes"),
        legs, Wait(0.5), Shot("seated_legs"), Hold(Some(KeyCode::KeyS)), Wait(1.0), Shot("seated_legs_braking"), Hold(None),
        View(Vec3::new(2.4, 1.35, 1.9), Vec3::new(0.8, 1.05, 1.3)), Wait(0.5), Shot("seated_outside_the_door"),
        Wrench(true), OwnEyes, Wait(1.0), Shot("wheel_with_wrench"), Wrench(false), OwnEyes,
        // 5. Boots, on the floor, crouched and in the pit.
        Walk(Vec3::new(2.3, 0.96, 0.3)), View(Vec3::new(3.7, 0.75, 1.3), Vec3::new(2.3, 0.45, 0.3)), Wait(3.0),
        Report("standing"), Shot("boots_standing"),
        Hold(Some(KeyCode::KeyC)), Wait(1.5), Report("crouched"), Shot("boots_crouched"), Hold(None),
        Walk(Vec3::new(0.0, -0.62, 0.0)), View(Vec3::new(0.05, -0.55, -2.6), Vec3::new(0.0, -0.9, 0.0)), Wait(3.0),
        Report("in the pit"), Shot("boots_pit"),
        // 6. Out on the track: mud off the wheels and onto the paint.
        Walk(Vec3::new(5.0, 0.96, -3.0)), Van(Vec2::new(0.8, 16.5), 0.0), Wait(3.0), Drive(true), View(Vec3::new(3.6, 1.0, -3.6), Vec3::new(0.4, 0.4, -0.8)), Wait(2.2),
        Report("driving in mud"), Shot("mud_spray"), Wait(4.0), Report("after the mud"), Drive(false), Van(Vec2::new(0.0, 0.0), 0.0), side, Wait(3.0),
        Mud(1.0), Wait(1.0), Shot("mud_caked"), Mud(0.0), Wait(1.0), Shot("mud_clean"),
        // 7. A battery cable off at the starter, and a plug lead off with the engine turning.
        Walk(Vec3::new(4.0, 0.96, 6.0)), Pull("Power BatToStarter", CableEnd::B), Wait(2.0), Report("battery cable hanging"),
        Pull("HV Spark 1", CableEnd::B), Idle(true), Wait(2.0), Report("plug lead hanging, engine turning"),
        SparkShot("spark"), Wait(0.5),
    ]
    .into_iter()
    .chain(sound_script())
    .collect()
}

/// 8. The ears: the driver's door and the engine cover from the seat, then outside and in the pit.
fn sound_script() -> Vec<Step> {
    use Step::*;
    let (door, cover) = ("Part_Body_Door_FR", "Part_Body_EngineDoghouse");
    vec![
        OwnEyes, Weather(WeatherPreset::Clear), Van(Vec2::new(0.0, 0.0), 0.0), Wait(3.0), Cold(0.0, 20.0), Wait(1.5),
        Hinge(door, true), Wait(0.8), Hinge(door, false), Wait(0.8),
        Latches(false), Hinge(cover, true), Wait(0.8), Hinge(cover, false), Latches(true), Wait(0.8),
        Idle(true), Wait(2.0), Voices("idling in the cab"), Idle(false),
        Walk(Vec3::new(8.0, 0.96, 16.0)), Wait(0.3), Walk(Vec3::new(8.0, 0.96, 16.0)), Wait(1.5), Voices("outside"),
        Walk(Vec3::new(0.0, -0.62, 0.0)), Wait(1.5),
        Walk(Vec3::new(2.3, 0.96, 0.3)), Wait(1.5),
        Exit,
    ]
}

#[derive(Resource)]
struct Probe {
    script: Vec<Step>,
    step: usize,
    since: f32,
    out: String,
    view: Option<(Vec3, Vec3)>,
    held: Option<KeyCode>,
    idle: bool,
    drive: bool,
    needles: Option<f32>,
    choke: Option<f32>,
    coolant: Option<f32>,
    most_particles: usize,
    most_lights: usize,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            script: script(), step: 0, since: 0.0, out, view: None, held: None, idle: false, drive: false,
            needles: None, choke: None, coolant: None, most_particles: 0, most_lights: 0,
        })
        // A window that is hidden gets no frame callbacks: do not wait for them.
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
            }
        })
        .add_systems(PreUpdate, keys.after(InputSystems))
        .add_systems(Update, probe)
        .add_systems(PostUpdate, set_needles.before(TransformSystems::Propagate))
        .add_systems(PostUpdate, hold_view.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .add_systems(Last, (hold_view, count, hide_arms))
        .run();
}

/// Where the eye is put, given in the van's own frame.
fn hold_view(
    probe: Res<Probe>,
    mut cam: Query<(&mut Transform, &mut GlobalTransform, Option<&ChildOf>), With<PlayerCamera>>,
    parents: Query<&GlobalTransform, Without<PlayerCamera>>,
    van: Query<&GlobalTransform, (With<BukhankaRoot>, Without<PlayerCamera>)>,
) {
    let (Some((eye, look)), Ok((mut local, mut global, parent)), Ok(van)) = (probe.view, cam.single_mut(), van.single()) else {
        return;
    };
    let (eye, look) = (van.transform_point(eye), van.transform_point(look));
    let view = GlobalTransform::from(Transform::from_translation(eye).looking_at(look, Vec3::Y));
    let parent = parent.and_then(|p| parents.get(p.parent()).ok()).copied().unwrap_or_default();
    *local = view.reparented_to(&parent);
    *global = view;
}

/// The game hears only what the probe holds down.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<LookCaptureState>,
    probe: Res<Probe>,
    mut was: Local<Option<KeyCode>>,
) {
    keys.reset_all();
    mouse.reset_all();
    capture.captured = true;
    if let Some(key) = probe.held {
        keys.press(key);
        if *was == Some(key) {
            keys.clear_just_pressed(key);
        }
    }
    if probe.drive {
        keys.press(KeyCode::KeyW);
        keys.clear_just_pressed(KeyCode::KeyW);
    }
    *was = probe.held;
}

fn hide_arms(probe: Res<Probe>, sim: Res<EngineSimState>, mut body: Query<(&FpSegment, &mut Visibility)>) {
    let outside = probe.view.is_some() && !sim.driving_mode;
    for (segment, mut visibility) in &mut body {
        if matches!(segment, FpSegment::UpperArm { .. } | FpSegment::Forearm { .. } | FpSegment::Hand { .. }) {
            visibility.set_if_neq(if outside { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
}

fn set_needles(probe: Res<Probe>, mut needles: Query<(&AnimGaugeNeedle, &mut Transform)>) {
    let Some(value) = probe.needles else { return };
    for (needle, mut tf) in &mut needles {
        tf.rotation = needle_rotation(needle.rest_rotation, value);
    }
}

fn count(mut probe: ResMut<Probe>, puffs: Query<&PuffParticle>, lights: Query<&SparkLight>) {
    probe.most_particles = probe.most_particles.max(puffs.iter().count());
    probe.most_lights = probe.most_lights.max(lights.iter().count());
}

type Body<'a> = (&'a mut Position, &'a mut Rotation, &'a mut LinearVelocity, &'a mut AngularVelocity);

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    cab: ResMut<'w, CabControlsState>,
    atmos: ResMut<'w, AtmosControlState>,
    harness: ResMut<'w, Harness>,
    mud: ResMut<'w, VanMud>,
    van: Query<'w, 's, Body<'static>, (With<BukhankaRoot>, Without<FirstPersonPlayer>)>,
    player: Query<'w, 's, (&'static mut Position, &'static mut Transform, &'static mut LinearVelocity), With<FirstPersonPlayer>>,
    parts: Query<'w, 's, (&'static DetachablePart, &'static mut PartCondition)>,
    puffs: Query<'w, 's, &'static PuffParticle>,
    hinges: Query<'w, 's, &'static mut HingePart>,
    instances: Res<'w, Assets<AudioInstance>>,
    at: Query<'w, 's, &'static GlobalTransform>,
    sparks: Query<'w, 's, (&'static PuffParticle, &'static Transform), Without<FirstPersonPlayer>>,
    hands: ResMut<'w, HandsState>,
    mechanic: Query<'w, 's, &'static mut FirstPersonPlayer>,
    items: Query<'w, 's, (Entity, &'static PhysicalItem)>,
}

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    if !game.registry.vehicle_ready || now < WARMUP_S {
        probe.since = now;
        return;
    }
    // What the probe holds steady, over whatever the game does to it.
    if let Some(choke) = probe.choke {
        game.sim.choke = choke;
    }
    if let Some(coolant) = probe.coolant {
        game.sim.coolant_temp_c = coolant;
    }
    if (probe.idle || probe.drive) && !game.sim.running {
        game.sim.ignition_on = true;
        game.sim.running = true;
        game.sim.rpm = 900.0;
    }
    let waited = now - probe.since;
    match probe.script[probe.step] {
        Step::Wait(seconds) => {
            if waited < seconds {
                return;
            }
        }
        Step::Weather(preset) => apply_weather_preset(&mut game.atmos, preset),
        Step::Cold(choke, coolant) => {
            probe.held = None;
            game.sim.driving_mode = true;
            game.sim.running = false;
            game.sim.rpm = 0.0;
            game.sim.gear = 0;
            game.sim.ignition_on = true;
            game.sim.handbrake = true;
            game.sim.choke = choke;
            game.sim.coolant_temp_c = coolant;
            game.sim.battery_volts = 12.6;
        }
        Step::Crank(what, seconds) => {
            probe.held = Some(KeyCode::KeyX);
            if !game.sim.running && waited < seconds {
                return;
            }
            probe.held = None;
            println!(
                "QA start {what}: {} after {waited:.2} s (air {:.0} C, coolant {:.0} C, rpm {:.0}, battery {:.1} V)",
                if game.sim.running { "RUNS" } else { "does not start" },
                game.sim.ambient_temp_c, game.sim.coolant_temp_c, game.sim.rpm, game.sim.battery_volts
            );
        }
        Step::Idle(on) => {
            probe.idle = on;
            if !on {
                (probe.choke, probe.coolant) = (None, None);
                game.sim.running = false;
            }
        }
        Step::Coolant(c) => probe.coolant = Some(c),
        Step::Choke(c) => probe.choke = Some(c),
        Step::WearPiston(condition) => {
            for (part, mut worn) in &mut game.parts {
                if part.name == "Part_UMZ417_Piston_1" {
                    worn.condition = condition;
                }
            }
        }
        Step::View(eye, look) => probe.view = Some((eye, look)),
        Step::OwnEyes => {
            probe.view = None;
            if game.sim.driving_mode
                && let Ok(mut me) = game.mechanic.single_mut()
            {
                (me.yaw, me.pitch) = (game.sim.veh_yaw + std::f32::consts::PI, -0.5);
            }
        }
        Step::Wrench(take) => {
            let wrench = game.items.iter().find(|(_, item)| item.kind == WorkshopKind::Wrench(13));
            game.hands.main_hand = wrench.filter(|_| take).map(|(e, _)| e);
        }
        Step::Wipers(share) => {
            game.cab.wiper_angle = 1.40 * share;
            // Any phase but zero is a stroke under way, which stops without power.
            game.cab.wiper_phase = share * std::f32::consts::PI;
        }
        Step::Needles(value) => probe.needles = value,
        Step::Hold(key) => probe.held = key,
        Step::Ignition(on) => {
            game.sim.ignition_on = on;
            game.sim.running = false;
            game.sim.rpm = 0.0;
        }
        Step::Van(at, yaw) => {
            if let Ok((mut position, mut rotation, mut linear, mut angular)) = game.van.single_mut() {
                position.0 = Vec3::new(at.x, terrain_height_at(at.x, at.y) + 0.2, at.y);
                rotation.0 = Quat::from_rotation_y(yaw);
                (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
            }
        }
        Step::Drive(on) => {
            probe.drive = on;
            game.sim.driving_mode = true;
            game.sim.gear = i8::from(on);
            game.sim.drive_mode = DriveMode::FourWdLow;
            game.sim.handbrake = !on;
        }
        Step::Walk(at) => {
            game.sim.driving_mode = false;
            if let Ok((mut position, mut tf, mut linear)) = game.player.single_mut() {
                (position.0, tf.translation, linear.0) = (at, at, Vec3::ZERO);
            }
        }
        Step::Mud(level) => game.mud.0 = level,
        Step::Pull(label, end) => {
            let cable = (0..15).find(|&i| cable_label(i) == label);
            match cable.map(|cable| game.harness.pull(HeldEnd { cable, end })) {
                Some(Ok(())) => {}
                other => println!("QA FAIL pull {label}: {other:?}"),
            }
        }
        Step::Report(what) => {
            let mut kinds = std::collections::BTreeMap::new();
            for puff in &game.puffs {
                *kinds.entry(puff.kind.map_or("Spark".to_owned(), |k| format!("{k:?}"))).or_insert(0) += 1;
            }
            let player = game.player.single_mut().map_or(Vec3::ZERO, |(position, ..)| position.0);
            println!(
                "QA {what}: puffs {kinds:?}, most alive {}, most spark lights {}, mud {:.2}, speed {:.1}, steer {:.2}, player y {:.3}",
                probe.most_particles, probe.most_lights, game.mud.0, game.sim.veh_speed, game.sim.steer_angle, player.y
            );
            (probe.most_particles, probe.most_lights) = (0, 0);
        }
        Step::Shot(name) => {
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
            println!("QA shot {name}");
        }
        Step::SparkShot(name) => {
            if waited > 6.0 {
                println!("QA FAIL no spark");
                probe.step += 1;
                probe.since = now;
                return;
            }
            let Some(van) = game.registry.root.and_then(|r| game.at.get(r).ok()) else { return };
            let into_van = van.affine().inverse();
            // One at the engine, not at the battery cable under the floor.
            let spark = game
                .sparks
                .iter()
                .filter(|(puff, _)| puff.kind.is_none())
                .map(|(_, tf)| into_van.transform_point3(tf.translation))
                .find(|at| at.y > 0.85);
            let Some(at) = spark else { return };
            // The body and the engine cover off the picture: the wires are under them.
            for (part, &e) in &game.registry.parts_by_name {
                if part.starts_with("Part_Body_") {
                    commands.entity(e).insert(Visibility::Hidden);
                }
            }
            probe.view = Some((at + Vec3::new(0.30, 0.30, -0.35), at));
            println!("QA spark at {at:.2} in the van");
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
        }
        Step::Hinge(name, open) => match game.registry.parts_by_name.get(name).map(|&e| game.hinges.get_mut(e)) {
            Some(Ok(mut hinge)) => {
                hinge.is_open = open;
                println!("QA {name} {}", if open { "opened" } else { "shut" });
            }
            _ => println!("QA FAIL no hinge on {name}"),
        },
        Step::Latches(latched) => game.cab.doghouse_latched = [latched; 4],
        Step::Voices(what) => {
            let playing = game.instances.iter().filter(|(_, i)| matches!(i.state(), PlaybackState::Playing { .. })).count();
            println!("QA {what}: {playing} voices playing");
        }
        Step::Exit => {
            exit.write(AppExit::Success);
            return;
        }
    }
    probe.step += 1;
    probe.since = now;
}
