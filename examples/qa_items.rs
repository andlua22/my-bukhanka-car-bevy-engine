//! Runs the real game and measures what Phase 2 promises of loose things: cargo that locks and
//! rides over the hill, parts let go inside, on and beside the van, and the sounds they make.
//!
//! `cargo run --example qa_items [OUT_DIR] [hill]`, where `hill` stops after the drive.

use std::sync::LazyLock;

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::cargo::{CargoLocked, unlock_cargo};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::drivetrain::DrivetrainState;
use my_golf_4_car::bukhanka::engine_sim::{DriveMode, EngineSimState};
use my_golf_4_car::bukhanka::environment::terrain_height_at;
use my_golf_4_car::bukhanka::inventory::PhysicalItem;
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::vehicle_mass::VehicleMassReadout;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, Msg};

/// The log is in English whatever the screen says.
static EN: LazyLock<Loc> = LazyLock::new(|| Loc::new(Lang::En));

/// A message in the log; nothing where there is none.
fn en(msg: Option<&Msg>) -> String {
    msg.map(|msg| EN.format(msg)).unwrap_or_default()
}

/// Where a thing is let go, in the van's frame.
const SPOTS: [(&str, Vec3); 4] = [
    ("in the bay", Vec3::new(0.15, 1.25, -0.95)),
    ("in the cab", Vec3::new(0.35, 1.35, 1.15)),
    ("on the roof", Vec3::new(0.0, 2.60, -0.60)),
    ("beside", Vec3::new(2.40, 1.20, -0.40)),
];

/// Every part of 8 kg and more that comes off as one thing; the road wheels go last.
/// Speed the van has at the foot of the ridge, m/s.
const RUN_UP: f32 = 7.0;

const HEAVY: [&str; 16] = [
    "Part_Body_CargoDoor_R",
    "Part_Body_Door_FR",
    "Part_Body_RearDoor_L",
    "Part_Body_Seat_Driver",
    "Part_Body_Seat_RearBench_L",
    "Part_Body_Bumper_Front",
    "Part_Elec_Battery_12V",
    "Part_Body_Dashboard",
    "Part_Body_EngineDoghouse",
    "Part_Wheel_Spare",
    "Part_UMZ417_Block",
    "Part_UMZ417_CylinderHead",
    "Part_Drive_TransferCase_RK",
    "Part_UMZ417_Radiator",
    "Part_Axle_Front",
    "Part_Wheel_Rim_FL",
];

#[derive(Resource, Default)]
struct Probe {
    step: usize,
    since: f32,
    out: String,
    can: Option<Entity>,
    drop: usize,
    dropped: Option<Entity>,
    released_at: f32,
    van_at: Vec3,
    peak_speed: f32,
    peak_rise: f32,
    peak_van: f32,
    can_slip: f32,
    top_speed: f32,
    steepest: f32,
    reported: f32,
    worst: (f32, f32, f32),
    stalls: u32,
    hill_only: bool,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe { out, hill_only: std::env::args().nth(2).is_some(), ..default() })
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        .add_systems(Update, probe)
        .run();
}

/// Keys and clicks meant for other windows must not reach the game; the probe presses its own.
fn ignore_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    probe: Res<Probe>,
    drive: Res<DrivetrainState>,
    van: Query<(&Position, &Rotation, &LinearVelocity), With<BukhankaRoot>>,
) {
    keys.reset_all();
    mouse.reset_all();
    if probe.step != 3 {
        return;
    }
    let Ok((at, turn, linear)) = van.single() else { return };
    // As a driver would, off the throttle as soon as the wheels run ahead of the van.
    let spin = drive.wheels.iter().map(|w| w.omega.abs() * 0.372).fold(0.0, f32::max) - linear.0.length();
    if spin < 1.2 {
        keys.press(KeyCode::KeyW);
    }
    // Steer for a point on the road a few metres ahead.
    let ahead = Vec3::new(road(at.0.z + 6.0), at.0.y, at.0.z + 6.0);
    let off = (turn.0.inverse() * (ahead - at.0)).x;
    if off > 0.3 {
        keys.press(KeyCode::KeyA);
    } else if off < -0.3 {
        keys.press(KeyCode::KeyD);
    }
}

/// The road's centre line, as in `terrain_height_at`.
fn road(z: f32) -> f32 {
    ((z - 12.0) * 0.055).sin() * 6.5
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    mass: Res<'w, VehicleMassReadout>,
    van: Query<
        'w,
        's,
        (&'static mut Position, &'static mut Rotation, &'static mut LinearVelocity, &'static mut AngularVelocity),
        With<BukhankaRoot>,
    >,
    items: Query<'w, 's, (Entity, &'static PhysicalItem)>,
    bodies: Query<'w, 's, (&'static Position, &'static LinearVelocity), Without<BukhankaRoot>>,
    locked: Query<'w, 's, (&'static CargoLocked, &'static GlobalTransform)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
}

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !game.registry.vehicle_ready || now < 22.0 {
        return;
    }
    let Some(root) = game.registry.root else { return };
    let Ok((mut at, mut turn, mut linear, mut angular)) = game.van.single_mut() else { return };
    let waited = now - probe.since;
    let van_to_world = |at: Vec3, turn: Quat, local: Vec3| at + turn * local;
    let next = |probe: &mut Probe| {
        probe.step += 1;
        probe.since = now;
    };
    match probe.step {
        // Onto the road below the hill.
        0 => {
            println!("QA van {:.1} kg", game.mass.total_mass_kg);
            // Past the mud dip, at the foot of the ridge.
            at.0 = Vec3::new(road(28.0), terrain_height_at(road(28.0), 28.0) + 0.15, 28.0);
            turn.0 = Quat::from_rotation_y((road(28.5) - road(27.5)).atan());
            (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
            game.sim.handbrake = true;
            next(&mut probe);
        }
        1 if waited > 4.0 => {
            let can = game.items.iter().find(|(_, i)| i.label.contains("Jerrycan"));
            let Some((can, item)) = can else {
                println!("QA FAIL no jerrycan; items: {:?}", game.items.iter().map(|i| &i.1.label).collect::<Vec<_>>());
                exit.write(AppExit::error());
                return;
            };
            println!("QA cargo: {} ({:.1} kg) let go in the bay", item.label, item.weight_kg);
            probe.can = Some(can);
            let spot = van_to_world(at.0, turn.0, Vec3::new(0.45, 1.15, -1.2));
            let_go(&mut commands, can, Transform::from_translation(spot).with_rotation(turn.0));
            next(&mut probe);
        }
        2 if game.locked.contains(probe.can.unwrap()) => {
            let (locked, _) = game.locked.get(probe.can.unwrap()).unwrap();
            println!(
                "QA cargo locked {waited:.2} s after release at {:.3} in the van; van {:.1} kg",
                locked.local.translation, game.mass.total_mass_kg
            );
            game.sim.driving_mode = true;
            game.sim.ignition_on = true;
            game.sim.running = true;
            game.sim.rpm = 900.0;
            game.sim.throttle = 0.3;
            game.sim.gear = 1;
            game.sim.drive_mode = DriveMode::FourWdLow;
            game.sim.handbrake = false;
            // A run at the ridge: from a standstill the van stops short of the crest.
            linear.0 = turn.0 * Vec3::Z * RUN_UP;
            next(&mut probe);
        }
        2 if waited > 8.0 => {
            println!("QA FAIL the jerrycan never locked");
            exit.write(AppExit::error());
        }
        3 => {
            game.sim.handbrake = false;
            // Feathering at a crawl can stall it; the key goes round again.
            if !game.sim.running {
                probe.stalls += 1;
                game.sim.running = true;
                game.sim.rpm = 900.0;
                game.sim.throttle = 0.4;
            }
            let Ok((locked, can)) = game.locked.get(probe.can.unwrap()) else {
                println!("QA FAIL the jerrycan came loose");
                exit.write(AppExit::error());
                return;
            };
            let van_now = game.transforms.get(root).unwrap();
            let in_van = van_now.affine().inverse().transform_point3(can.translation());
            probe.can_slip = probe.can_slip.max((in_van - locked.local.translation).length());
            let pitch = turn.0.to_euler(EulerRot::YXZ).1.to_degrees();
            probe.top_speed = probe.top_speed.max(linear.0.length());
            probe.steepest = probe.steepest.max(pitch.abs());
            if now - probe.reported > 2.0 {
                probe.reported = now;
                println!(
                    "QA drive z {:.1} height {:.2} speed {:.2} m/s pitch {pitch:+.1} deg gear {} rpm {:.0} throttle {:.2} running {} {}",
                    at.0.z, at.0.y, linear.0.length(), game.sim.gear, game.sim.rpm, game.sim.throttle,
                    game.sim.running, en(game.sim.missing_reason.as_ref())
                );
                if at.0.z > 38.0 && at.0.z < 46.0 {
                    let out = probe.out.clone();
                    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{out}/hill.png")));
                }
            }
            if at.0.z > 56.0 || waited > 45.0 {
                println!(
                    "QA hill: z {:.1} after {waited:.1} s, top speed {:.2} m/s, steepest {:.1} deg, jerrycan moved {:.5} m in the van, {} restarts",
                    at.0.z, probe.top_speed, probe.steepest, probe.can_slip, probe.stalls
                );
                game.sim.driving_mode = false;
                game.sim.running = false;
                game.sim.gear = 0;
                // Back to the flat, level, for the drops.
                at.0 = Vec3::new(0.0, 0.05, -1.0);
                turn.0 = Quat::IDENTITY;
                (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
                game.sim.handbrake = true;
                if probe.hill_only {
                    exit.write(AppExit::Success);
                }
                next(&mut probe);
            }
        }
        4 if waited > 4.0 => next(&mut probe),
        // Let a part go.
        5 => {
            let (part, spot) = (probe.drop / SPOTS.len(), probe.drop % SPOTS.len());
            let Some(&name) = HEAVY.get(part) else {
                let (speed, rise, van) = probe.worst;
                println!("QA drops done: {} releases, worst item speed {speed:.2} m/s, worst rise {rise:.2} m, worst van speed {van:.2} m/s", probe.drop);
                probe.step = 7;
                probe.since = now;
                return;
            };
            let Some(&entity) = game.registry.parts_by_name.get(name) else {
                println!("QA no part {name}");
                probe.drop += SPOTS.len();
                return;
            };
            let place = Transform::from_translation(van_to_world(at.0, turn.0, SPOTS[spot].1)).with_rotation(turn.0);
            // The first spot takes the part off; the others move the same body about.
            if spot == 0 {
                commands.run_system_cached_with(take_off, (entity, place));
            }
            commands.run_system_cached_with(release, (entity, place));
            probe.dropped = Some(entity);
            probe.released_at = place.translation.y;
            probe.van_at = at.0;
            (probe.peak_speed, probe.peak_rise, probe.peak_van) = (0.0, 0.0, 0.0);
            next(&mut probe);
        }
        6 => {
            let entity = probe.dropped.unwrap();
            if let Ok((body, speed)) = game.bodies.get(entity) {
                probe.peak_speed = probe.peak_speed.max(speed.0.length());
                probe.peak_rise = probe.peak_rise.max(body.0.y - probe.released_at);
            }
            probe.peak_van = probe.peak_van.max(linear.0.length());
            if waited > 2.5 {
                let (part, spot) = (probe.drop / SPOTS.len(), probe.drop % SPOTS.len());
                let ended = game.bodies.get(entity).map(|(p, _)| turn.0.inverse() * (p.0 - at.0));
                let how = match (game.locked.contains(entity), ended) {
                    (true, _) => "locked as cargo".to_owned(),
                    (false, Ok(end)) => format!("lies at {end:.2}"),
                    _ => "gone".to_owned(),
                };
                let launched = probe.peak_speed > 7.0 || probe.peak_rise > 0.5 || probe.peak_van > 0.5;
                println!(
                    "QA drop {} {}: peak {:.2} m/s, rise {:.2} m, van {:.2} m/s, {how}{}",
                    HEAVY[part], SPOTS[spot].0, probe.peak_speed, probe.peak_rise, probe.peak_van,
                    if launched { "  <-- LAUNCH" } else { "" }
                );
                probe.worst = (probe.worst.0.max(probe.peak_speed), probe.worst.1.max(probe.peak_rise), probe.worst.2.max(probe.peak_van));
                probe.drop += 1;
                // Out of the way once all four spots are done.
                if spot == SPOTS.len() - 1 {
                    let far = Vec3::new(-12.0 - part as f32, 1.0, -3.0);
                    commands.run_system_cached_with(release, (entity, Transform::from_translation(far)));
                }
                probe.step = 5;
                probe.since = now;
            }
        }
        // A wrench, a tyre and a canister, a metre up, for their sounds.
        7 => {
            for (i, wanted) in ["17mm", "Summer Tyre", "Coolant"].into_iter().enumerate() {
                match game.items.iter().find(|(_, it)| it.label.contains(wanted)) {
                    Some((e, item)) => {
                        println!("QA sound: {} let go", item.label);
                        let_go(&mut commands, e, Transform::from_xyz(3.5 + i as f32, 1.1, -3.0));
                    }
                    None => println!("QA no item like {wanted}: {:?}", game.items.iter().map(|i| &i.1.label).collect::<Vec<_>>()),
                }
            }
            next(&mut probe);
        }
        8 if waited > 3.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

#[derive(SystemParam)]
struct Off<'w, 's> {
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
}

/// Takes `part` off the van, unless it is off already.
fn take_off(In((part, at)): In<(Entity, Transform)>, mut commands: Commands, mut off: Off) {
    let world = DetachWorld { parts: &mut off.parts, detached: &mut off.detached };
    if detach_part(&mut commands, world, &off.hulls, part, at, true).is_none() {
        println!("QA could not take off {part}");
    }
}

fn release(
    In((entity, at)): In<(Entity, Transform)>,
    mut commands: Commands,
    locked: Query<(&CargoLocked, &GlobalTransform)>,
) {
    // As picking it up does.
    if let Ok((cargo, now)) = locked.get(entity) {
        unlock_cargo(&mut commands, entity, cargo, now, Vec3::ZERO);
    }
    let_go(&mut commands, entity, at);
}
