//! Runs the real game and measures what Phase 3 promises: a flat tyre, the handbrake on the ridge,
//! each jack on the flat, the ridge and the mud, a wheel pulled with nothing under it, and a drive
//! through the mud.
//!
//! `cargo run --example qa_tyres -- OUT_DIR`

use std::sync::LazyLock;

use avian3d::prelude::*;
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go, loose_layers};
use my_golf_4_car::bukhanka::drivetrain::DrivetrainState;
use my_golf_4_car::bukhanka::engine_sim::{DriveMode, EngineSimState};
use my_golf_4_car::bukhanka::environment::terrain_height_at;
use my_golf_4_car::bukhanka::inventory::{HandsState, JackKind, JackState};
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::player::PlayerCamera;
use my_golf_4_car::bukhanka::suspension_physics::SuspensionState;
use my_golf_4_car::bukhanka::tire_physics::TireState;
use my_golf_4_car::bukhanka::vehicle_mass::VehicleMassReadout;
use my_golf_4_car::bukhanka::wheels::WHEEL_SPECS;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, Msg};

/// The log is in English whatever the screen says.
static EN: LazyLock<Loc> = LazyLock::new(|| Loc::new(Lang::En));

/// A message in the log; nothing where there is none.
fn en(msg: Option<&Msg>) -> String {
    msg.map(|msg| EN.format(msg)).unwrap_or_default()
}

const JACKS: [(JackKind, &str); 3] =
    [(JackKind::Bottle2T, "bottle 2T"), (JackKind::Bottle5T, "bottle 5T"), (JackKind::FloorTrolley, "trolley")];
/// Where each thing is tried: name and the van's place.
/// Outside the garage doors: the floor inside has the inspection pit.
const FLAT: (&str, Vec2) = ("flat", Vec2::new(0.0, 8.5));
const RIDGE: (&str, Vec2) = ("ridge", Vec2::new(4.9, 34.0));
const MUD: (&str, Vec2) = ("mud", Vec2::new(2.6, 22.0));

#[derive(Clone, Copy)]
enum Step {
    Wait(f32),
    /// The van set down at rest, facing up the road.
    Van(Vec2, bool),
    Mark,
    Report(&'static str),
    Puncture(usize, bool),
    Launch(f32),
    Brake(bool),
    /// Gas on and off, steering for the road, until z or the time runs out.
    Drive(f32, f32),
    Jack(usize, usize),
    JackReport(&'static str, usize, usize),
    Unjack(usize),
    Pull(usize),
    Shot(&'static str, usize),
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    let mut s = vec![
        // The flat tyre: how far its corner and wheel go down.
        Van(FLAT.1, true), Wait(4.0), Mark, Shot("tyre_full", 0),
        Puncture(0, true), Wait(3.0), Report("flat front-left tyre"), Shot("tyre_flat", 0),
        // Which way it pulls, coasting.
        Van(Vec2::new(0.0, 0.0), false), Puncture(0, true), Wait(2.0), Mark, Launch(8.0), Wait(1.5), Report("coast 1.5 s from 8 m/s, front-left flat"),
        Van(Vec2::new(0.0, 0.0), false), Wait(2.0), Mark, Launch(8.0), Wait(1.5), Report("coast 1.5 s from 8 m/s, tyres sound"),
        Van(Vec2::new(0.0, 0.0), false), Wait(2.0), Mark, Launch(11.1), Brake(true), Wait(2.5), Report("braking from 40 km/h on the pad"), Brake(false),
        // The handbrake, nobody in the seat.
        Van(RIDGE.1, true), Wait(3.0), Mark, Wait(10.0), Report("10 s parked on the ridge, handbrake on"),
    ];
    for (site, shot) in [(FLAT, ["jack_flat_2t", "jack_flat_5t", "jack_flat_trolley"]), (RIDGE, ["jack_ridge_2t", "jack_ridge_5t", "jack_ridge_trolley"]), (MUD, ["jack_mud_2t", "jack_mud_5t", "jack_mud_trolley"])] {
        for jack in 0..3 {
            s.extend([Van(site.1, true), Wait(4.0), Jack(jack, 0), Mark, Wait(5.0), JackReport(site.0, jack, 0), Shot(shot[jack], 0), Unjack(jack), Wait(2.0)]);
        }
    }
    s.extend([
        // A rear wheel on the ridge takes half the handbrake's hold with it.
        Van(RIDGE.1, false), Wait(1.0), Jack(0, 2), Mark, Wait(5.0), JackReport("ridge, handbrake off", 0, 2), Unjack(0), Wait(1.0),
        // The mud, driven through.
        Van(Vec2::new(0.8, 13.0), false), Wait(3.0), Mark, Drive(30.0, 20.0), Report("drive into the mud"),
        // A wheel pulled with nothing under the van.
        Van(FLAT.1, true), Wait(4.0), Mark, Pull(0), Wait(3.0), Report("front-left wheel pulled, no jack"), Shot("wheel_off", 0),
        Wait(1.0), Exit,
    ]);
    s
}

#[derive(Resource)]
struct Probe {
    script: Vec<Step>,
    step: usize,
    since: f32,
    out: String,
    /// Van position, rotation, front-left mount height and speed when marked.
    mark: (Vec3, Quat, f32, f32),
    jack_rest: f32,
    braking: bool,
    driving: bool,
    view: Option<(Vec3, Vec3)>,
    slowest: f32,
    stopped_at: Option<f32>,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            script: script(), step: 0, since: 0.0, out, mark: (Vec3::ZERO, Quat::IDENTITY, 0.0, 0.0),
            jack_rest: 0.0, braking: false, driving: false, view: None, slowest: f32::MAX, stopped_at: None,
        })
        .add_systems(PreUpdate, keys.after(InputSystems))
        .add_systems(Update, probe)
        .add_systems(PostUpdate, hold_view.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .run();
}

fn hold_view(probe: Res<Probe>, mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>) {
    if let (Some((eye, look)), Ok(mut view)) = (probe.view, cam.single_mut()) {
        *view = Transform::from_translation(eye).looking_at(look, Vec3::Y).into();
    }
}

/// The road's centre line, as in `terrain_height_at`.
fn road(z: f32) -> f32 {
    ((z - 12.0).max(0.0) * 0.055).sin() * 6.5
}

/// The game hears only what the probe presses.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    probe: Res<Probe>,
    drive: Res<DrivetrainState>,
    van: Query<(&Position, &Rotation, &LinearVelocity), With<BukhankaRoot>>,
) {
    keys.reset_all();
    mouse.reset_all();
    if probe.braking {
        keys.press(KeyCode::KeyS);
    }
    let Ok((at, turn, linear)) = van.single() else { return };
    if !probe.driving {
        return;
    }
    let spin = drive.wheels.iter().map(|w| w.omega.abs() * 0.372).fold(0.0, f32::max) - linear.0.length();
    if spin < 1.2 {
        keys.press(KeyCode::KeyW);
    }
    let ahead = Vec3::new(road(at.0.z + 6.0), at.0.y, at.0.z + 6.0);
    let off = (turn.0.inverse() * (ahead - at.0)).x;
    if off > 0.3 {
        keys.press(KeyCode::KeyA);
    } else if off < -0.3 {
        keys.press(KeyCode::KeyD);
    }
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    jacks: ResMut<'w, JackState>,
    hands: Res<'w, HandsState>,
    suspension: Res<'w, SuspensionState>,
    van: Query<
        'w,
        's,
        (&'static mut Position, &'static mut Rotation, &'static mut LinearVelocity, &'static mut AngularVelocity),
        With<BukhankaRoot>,
    >,
    tyres: Query<'w, 's, &'static mut TireState>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
    drive: Res<'w, DrivetrainState>,
    mass: Res<'w, VehicleMassReadout>,
    com: Query<'w, 's, &'static CenterOfMass>,
}

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !game.registry.vehicle_ready || now < 22.0 {
        probe.since = now;
        return;
    }
    let Some(root) = game.registry.root else { return };
    let Ok((mut at, mut turn, mut linear, mut angular)) = game.van.single_mut() else { return };
    let waited = now - probe.since;
    let mount = |at: Vec3, turn: Quat, corner: usize| at + turn * WHEEL_SPECS[corner].mount_local;
    let pad = |corner: usize| {
        let m = WHEEL_SPECS[corner].mount_local;
        Vec3::new(m.x * 0.72, 0.34, m.z)
    };
    let wheel_part = |registry: &BukhankaRegistry, corner: usize| registry.parts_by_name[WHEEL_SPECS[corner].rim_part_name];
    probe.slowest = probe.slowest.min(linear.0.length());
    if probe.braking && probe.stopped_at.is_none() && linear.0.length() < 0.15 {
        probe.stopped_at = Some((at.0 - probe.mark.0).xz().length());
    }

    match probe.script[probe.step] {
        Step::Wait(seconds) => {
            if waited < seconds {
                return;
            }
        }
        Step::Van(place, handbrake) => {
            let yaw = (road(place.y + 0.5) - road(place.y - 0.5)).atan();
            turn.0 = Quat::from_rotation_y(yaw);
            at.0 = Vec3::new(place.x, terrain_height_at(place.x, place.y) + 0.2, place.y);
            (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
            game.sim.handbrake = handbrake;
            game.sim.driving_mode = false;
            game.sim.running = false;
            game.sim.gear = 0;
            probe.view = None;
            // Road hazards of the drive before must not carry into the next measurement.
            for mut tyre in &mut game.tyres {
                if tyre.installed {
                    (tyre.punctured, tyre.leak_rate_bar_s, tyre.pressure_bar) = (false, 0.0, 2.2);
                }
            }
        }
        Step::Mark => {
            probe.mark = (at.0, turn.0, mount(at.0, turn.0, 0).y, linear.0.length());
            probe.stopped_at = None;
            probe.slowest = f32::MAX;
        }
        Step::Report(what) => {
            let (from, was, mount_y, _) = probe.mark;
            let moved = was.inverse() * (at.0 - from);
            let yawed = (was.inverse() * turn.0).to_euler(EulerRot::YXZ).0.to_degrees();
            println!(
                "QA {what}: moved ahead {:.2} m, sideways {:+.3} m (+ is +X, the van's left), yaw {yawed:+.2} deg, speed {:.2} m/s, front-left mount {:+.3} m, wheel centre {:.3} m, stopped after {}",
                moved.z, moved.x, linear.0.length(), mount(at.0, turn.0, 0).y - mount_y, game.suspension.wheels[0].hub_local_y,
                probe.stopped_at.map_or("-".to_owned(), |d| format!("{d:.1} m")),
            );
            let com = game.com.get(root).map_or(Vec3::ZERO, |c| c.0);
            println!(
                "QA wheels grounded {:?}, load N {:?}, mass {:.0} kg, centre of mass {com:.3}",
                game.suspension.wheels.map(|w| w.grounded), game.suspension.wheels.map(|w| w.normal_force.round()), game.mass.total_mass_kg
            );
        }
        Step::Puncture(corner, flat) => {
            if let Ok(mut tyre) = game.tyres.get_mut(wheel_part(&game.registry, corner)) {
                tyre.punctured = flat;
                tyre.leak_rate_bar_s = if flat { 0.26 } else { 0.0 };
                tyre.pressure_bar = if flat { 0.0 } else { 2.2 };
            } else {
                println!("QA FAIL no tyre state on corner {corner}");
            }
        }
        Step::Launch(speed) => {
            linear.0 = turn.0 * Vec3::Z * speed;
            game.sim.driving_mode = true;
        }
        Step::Brake(on) => probe.braking = on,
        Step::Drive(to_z, seconds) => {
            if !probe.driving {
                probe.driving = true;
                game.sim.driving_mode = true;
                game.sim.ignition_on = true;
                game.sim.running = true;
                game.sim.rpm = 900.0;
                game.sim.throttle = 0.3;
                game.sim.gear = 1;
                game.sim.drive_mode = DriveMode::FourWdLow;
                game.sim.handbrake = false;
            }
            if !game.sim.running {
                game.sim.running = true;
                game.sim.rpm = 900.0;
            }
            if (waited % 2.0) < time.delta_secs() {
                println!(
                    "QA trace z {:.1} x {:.1} speed {:.2} gear {} rpm {:.0} throttle {:.2} wheel rad/s {:?}",
                    at.0.z, at.0.x, linear.0.length(), game.sim.gear, game.sim.rpm, game.sim.throttle,
                    game.drive.wheels.map(|w| (w.omega * 10.0).round() / 10.0)
                );
            }
            if at.0.z < to_z && waited < seconds {
                return;
            }
            println!("QA drive: reached z {:.1} in {waited:.1} s at {:.2} m/s", at.0.z, linear.0.length());
            probe.driving = false;
        }
        Step::Jack(which, corner) => {
            let kind = JACKS[which].0;
            let Some(jack) = game.jacks.jacks.iter_mut().find(|j| j.kind == kind) else {
                println!("QA FAIL no {}", JACKS[which].1);
                probe.step += 1;
                return;
            };
            let under = at.0 + turn.0 * pad(corner);
            let spot = Vec3::new(under.x, terrain_height_at(under.x, under.z) + 0.015, under.z);
            // Turned with the van and flat on the ground, as the placement preview sets it.
            let under = at.0 + turn.0 * pad(corner);
            let h = |x: f32, z: f32| terrain_height_at(x, z);
            let normal = Vec3::new(h(under.x - 0.2, under.z) - h(under.x + 0.2, under.z), 0.4, h(under.x, under.z - 0.2) - h(under.x, under.z + 0.2)).normalize();
            let level = my_golf_4_car::bukhanka::jacks::standing(normal, turn.0.to_euler(EulerRot::YXZ).0);
            commands.entity(jack.entity).remove::<Sensor>().insert((
                RigidBody::Static,
                Transform::from_translation(spot).with_rotation(level),
                Position(spot),
                Rotation(level),
                Visibility::Visible,
                loose_layers(),
            ));
            jack.placed_corner = Some(WHEEL_SPECS[corner].corner);
            jack.lift_axle_pair = None;
            jack.lift_target = kind.specs().0;
            probe.jack_rest = under.y - terrain_height_at(under.x, under.z);
        }
        Step::JackReport(site, which, corner) => {
            let under = at.0 + turn.0 * pad(corner);
            let above = under.y - terrain_height_at(under.x, under.z);
            let jack = game.jacks.jacks.iter().find(|j| j.kind == JACKS[which].0);
            let holding = jack.is_some_and(|j| j.placed_corner.is_some());
            println!(
                "QA jack {} on {site}: asked {:.2} m, point rose {:+.3} m, wheel {}, van moved {:.3} m, {}; last message: {}",
                JACKS[which].1, JACKS[which].0.specs().0, above - probe.jack_rest,
                if game.suspension.wheels[corner].grounded { "on the ground" } else { "in the air" },
                (at.0 - probe.mark.0).xz().length(),
                if holding { "still on the jack" } else { "off the jack" },
                en(game.hands.toast.as_ref()),
            );
        }
        Step::Unjack(which) => {
            if let Some(jack) = game.jacks.jacks.iter_mut().find(|j| j.kind == JACKS[which].0) {
                jack.lift_target = 0.0;
                jack.placed_corner = None;
                let far = Vec3::new(-10.0 - which as f32 * 1.5, 0.3, -3.0);
                let_go(&mut commands, jack.entity, Transform::from_translation(far));
            }
            probe.view = None;
        }
        Step::Pull(corner) => {
            let part = wheel_part(&game.registry, corner);
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            let far = Transform::from_xyz(-9.0, 0.8, 3.0);
            if detach_part(&mut commands, world, &game.hulls, part, far, true).is_none() {
                println!("QA FAIL could not pull the wheel");
            }
            let_go(&mut commands, part, far);
        }
        Step::Shot(name, corner) => {
            let look = mount(at.0, turn.0, corner) - Vec3::Y * 0.3;
            let eye = look + turn.0 * Vec3::new(-2.3, 0.45, 1.3);
            if probe.view.is_none() {
                probe.view = Some((eye, look));
                probe.since = now;
                return;
            }
            if waited < 1.0 {
                return;
            }
            let out = probe.out.clone();
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{out}/{name}.png")));
        }
        Step::Exit => {
            println!("QA done ({root})");
            exit.write(AppExit::Success);
            return;
        }
    }
    probe.step += 1;
    probe.since = now;
}
