//! Tyres, brakes and jacks, run through the game's own functions.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use my_golf_4_car::bukhanka::assets::{
    BukhankaRegistry, BukhankaRoot, DetachablePart, VehicleModule, WheelCorner,
};
use my_golf_4_car::bukhanka::environment::MudPatchZones;
use my_golf_4_car::bukhanka::inventory::{HandsState, JackKind, JackState, SimLayer};
use my_golf_4_car::bukhanka::jacks::under;
use my_golf_4_car::bukhanka::surface::SurfaceState;
use my_golf_4_car::bukhanka::suspension_physics::{SuspensionForcesPlugin, SuspensionState};
use my_golf_4_car::bukhanka::tire_physics::VehicleTiresState;
use my_golf_4_car::bukhanka::drivetrain::{
    self, Contact, DrivetrainState, EngineInputs, WheelDynamics,
};
use my_golf_4_car::bukhanka::engine_sim::{DriveMode, EngineSimState};
use my_golf_4_car::bukhanka::surface::Surface;
use my_golf_4_car::bukhanka::tire_physics::steering_pull;
use my_golf_4_car::bukhanka::wheels::WHEEL_SPECS;

const DT: f32 = 1.0 / 60.0;
const MASS: f32 = 1900.0;
const RADIUS: f32 = 0.372;
const PER_WHEEL_N: f32 = MASS * 9.81 / 4.0;

/// The van going straight on flat ground: four wheels, air drag and nothing else.
struct Straight {
    speed: f32,
    distance: f32,
    wheels: [WheelDynamics; 4],
}

impl Straight {
    fn rolling(speed: f32) -> Self {
        let wheel = WheelDynamics { omega: speed / RADIUS, ..default() };
        Self { speed, distance: 0.0, wheels: [wheel; 4] }
    }

    fn step(&mut self, mu: f32, rolling_resistance: f32, brake_torque: f32) {
        let mut force = drivetrain::aero_drag(self.speed);
        let contact = Contact { v_long: self.speed, v_lat: 0.0, mu, normal_force: PER_WHEEL_N, rolling_resistance };
        for wheel in &mut self.wheels {
            force += drivetrain::step_wheel(wheel, &contact, brake_torque, RADIUS, DT).0;
        }
        self.speed += force / MASS * DT;
        self.distance += self.speed * DT;
    }
}

/// Which way the van turns with these tyres flat: the sideways part of its steered nose.
fn pulls_to(flat: [f32; 4]) -> f32 {
    (Quat::from_rotation_y(steering_pull(flat, 8.0)) * Vec3::Z).x
}

#[test]
fn a_flat_tyre_pulls_the_van_to_its_own_side() {
    for (i, spec) in WHEEL_SPECS.iter().enumerate() {
        let mut flat = [0.0; 4];
        flat[i] = 1.0;
        let pull = pulls_to(flat);
        assert!(pull * spec.mount_local.x > 0.0, "{:?} flat pulls to x = {pull}", spec.corner);
    }
}

#[test]
fn coasting_against_300_n_a_wheel_loses_the_expected_speed() {
    let mut van = Straight::rolling(8.0);
    for _ in 0..300 {
        van.step(Surface::Asphalt.mu(), 300.0, 0.0);
    }
    println!("after 5 s: {:.2} m/s", van.speed);
    assert!((van.speed - 5.15).abs() < 0.25, "ends at {} m/s", van.speed);
}

fn braking_distance(surface: Surface) -> f32 {
    let mut van = Straight::rolling(60.0 / 3.6);
    for _ in 0..3600 {
        if van.speed < 0.1 {
            break;
        }
        van.step(surface.mu(), 0.0, 2_600.0);
    }
    println!("60-0 km/h on {surface:?}: {:.1} m", van.distance);
    van.distance
}

#[test]
fn braking_distances_follow_the_surface() {
    assert!((18.0..=24.0).contains(&braking_distance(Surface::Asphalt)));
    assert!(braking_distance(Surface::PackedSnow) >= 45.0);
    assert!(braking_distance(Surface::Ice) >= 90.0);
}

#[test]
fn flat_out_from_rest_reaches_40_kmh_in_4_to_7_seconds() {
    let mut van = Straight::rolling(0.0);
    let mut drive = DrivetrainState::default();
    let (mut gear, mut seconds) = (1_i8, 0.0);
    while van.speed < 40.0 / 3.6 && seconds < 20.0 {
        if drive.rpm > 3800.0 && gear < 4 {
            gear += 1;
        }
        let input = EngineInputs {
            running: true,
            throttle: 1.0,
            clutch_pedal: 0.0,
            gear,
            drive_mode: DriveMode::TwoWd,
            starter_cranking: false,
            choke: 0.0,
            filter_power: 1.0,
            seized: false,
        };
        let mu = Surface::Asphalt.mu();
        drive.wheels = van.wheels;
        drivetrain::step_engine_and_clutch(&mut drive, input, [PER_WHEEL_N; 4], [mu; 4], RADIUS, DT);
        van.wheels = drive.wheels;
        van.step(mu, drivetrain::rolling_resistance(PER_WHEEL_N, 1.0, 0.0, false), 0.0);
        drive.wheels = van.wheels;
        seconds += DT;
    }
    println!("0-40 km/h in {seconds:.1} s, gear {gear}");
    assert!((4.0..=7.0).contains(&seconds), "took {seconds} s");
}

#[test]
fn rolling_resistance_grows_with_soft_ground_a_flat_and_mud() {
    let dry = drivetrain::rolling_resistance(4_660.0, 1.0, 0.0, false);
    assert!((dry - 65.2).abs() < 0.5, "{dry}");
    assert!(drivetrain::rolling_resistance(4_660.0, 1.0, 1.0, false) > dry * 3.0);
    let mud = drivetrain::rolling_resistance(4_660.0, Surface::Mud.rolling_resistance(), 0.0, true);
    assert!((300.0..=320.0).contains(&mud), "{mud}");
}

#[test]
fn rolling_resistance_leaves_a_standing_wheel_alone() {
    let mut wheel = WheelDynamics { rolling_resistance: 300.0, ..default() };
    drivetrain::integrate_wheel(&mut wheel, 0.0, 0.0, RADIUS, DT);
    assert_eq!(wheel.omega, 0.0);
}

#[test]
fn a_wheel_in_the_air_obeys_its_brake_and_runs_down_on_its_own() {
    let spinning = WheelDynamics { omega: 30.0, ..default() };
    let mut braked = WheelDynamics { brake_torque: 2_600.0, ..spinning };
    drivetrain::heavy_air_spin(&mut braked, DT);
    drivetrain::heavy_air_spin(&mut braked, DT);
    assert_eq!(braked.omega, 0.0);

    let mut free = spinning;
    for _ in 0..260 {
        drivetrain::heavy_air_spin(&mut free, DT);
    }
    // 2.6 kg·m² against 0.6 N·m·s/rad: down to 1/e in 4.3 s.
    assert!((free.omega - 30.0 / std::f32::consts::E).abs() < 0.5, "{}", free.omega);
}

/// The van's body on a plain `height` above the world's zero, tilted by `grade` (0.12 is 12 %) and
/// turned by `yaw` on it, with the game's forces.
struct Yard {
    app: App,
    van: Entity,
    height: f32,
}

impl Yard {
    fn new(height: f32, grade: f32, yaw: f32) -> Self {
        let tilt = Quat::from_rotation_x(-grade.atan());
        let raise = Vec3::Y * height;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
            SuspensionForcesPlugin,
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<BukhankaRegistry>()
        .init_resource::<EngineSimState>()
        .init_resource::<VehicleTiresState>()
        .init_resource::<JackState>()
        .init_resource::<MudPatchZones>()
        .init_resource::<SurfaceState>()
        .init_resource::<HandsState>()
        .init_resource::<DrivetrainState>();
        app.finish();
        app.cleanup();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(200.0, 1.0, 200.0),
            Transform::from_translation(raise + tilt * Vec3::new(0.0, -0.5, 0.0)).with_rotation(tilt),
        ));
        let van = app
            .world_mut()
            .spawn((
                BukhankaRoot,
                RigidBody::Dynamic,
                Collider::compound(vec![(Vec3::new(0.0, 1.3, 0.0), Quat::IDENTITY, Collider::cuboid(1.8, 1.2, 4.0))]),
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::World]),
                Mass(MASS),
                CenterOfMass(Vec3::new(0.0, 0.88, 0.0)),
                AngularInertia::new(Vec3::new(2600.0, 3200.0, 1150.0)),
                NoAutoMass,
                NoAutoCenterOfMass,
                NoAutoAngularInertia,
                LinearDamping(0.08),
                AngularDamping(0.35),
                SleepingDisabled,
                Transform::from_translation(raise + tilt * Vec3::new(0.0, 0.02, 0.0))
                    .with_rotation(tilt * Quat::from_rotation_y(yaw)),
            ))
            .id();
        app.world_mut().resource_mut::<BukhankaRegistry>().root = Some(van);
        app.world_mut().resource_mut::<EngineSimState>().handbrake = true;
        Self { app, van, height }
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            self.app.update();
        }
    }

    fn position(&self) -> Vec3 {
        self.app.world().get::<Position>(self.van).unwrap().0
    }

    fn rotation(&self) -> Quat {
        self.app.world().get::<Rotation>(self.van).unwrap().0
    }

    /// Stands a 2 t bottle jack under the axle beside `corner`, pumped to `lift`.
    fn jack(&mut self, corner: WheelCorner, lift: f32) -> Vec3 {
        let spec = WHEEL_SPECS.iter().find(|s| s.corner == corner).unwrap();
        let pad = Vec3::new(spec.mount_local.x * 0.72, 0.34, spec.mount_local.z);
        let at = Vec3::new(pad.x, self.height + 0.015, pad.z);
        let jack = self.app.world_mut().spawn(Transform::from_translation(at)).id();
        let mut jacks = self.app.world_mut().resource_mut::<JackState>();
        jacks.register(jack, JackKind::Bottle2T);
        jacks.jacks[0].placed_corner = Some(corner);
        jacks.jacks[0].lift_target = lift;
        pad
    }

    /// Height above the ground of a point of the van.
    fn height_of(&self, local: Vec3) -> f32 {
        (self.position() + self.rotation() * local).y - self.height
    }

    fn jacks(&self) -> &JackState {
        self.app.world().resource::<JackState>()
    }

    /// How far the van gets in `seconds`, once it has settled on its springs.
    fn creep(mut self, seconds: f32) -> f32 {
        self.run(3.0);
        let from = self.position();
        self.run(seconds);
        self.position().distance(from)
    }
}

#[test]
fn the_handbrake_holds_a_12_percent_slope_with_nobody_in_the_seat() {
    // Nose up, nose down and across.
    for yaw in [0.0, std::f32::consts::PI, std::f32::consts::FRAC_PI_2] {
        let moved = Yard::new(0.0, 0.12, yaw).creep(10.0);
        println!("yaw {yaw:.2}: moved {moved:.3} m in 10 s");
        assert!(moved < 0.02, "yaw {yaw}: moved {moved} m");
    }
}

#[test]
fn without_the_handbrake_the_van_rolls_down_the_slope() {
    let mut yard = Yard::new(0.0, 0.12, 0.0);
    yard.app.world_mut().resource_mut::<EngineSimState>().handbrake = false;
    let moved = yard.creep(3.0);
    assert!(moved > 1.0, "moved {moved} m");
}

/// A rim without its tyre is 15 cm smaller and lets that corner down.
#[test]
fn a_bare_rim_lowers_its_corner() {
    let mount = WHEEL_SPECS[0].mount_local;
    let mut yard = Yard::new(0.0, 0.0, 0.0);
    yard.run(3.0);
    let tyred = yard.position() + yard.rotation() * mount;
    yard.app.world_mut().resource_mut::<VehicleTiresState>().tires[0].tyred = false;
    yard.run(4.0);
    let bare = yard.position() + yard.rotation() * mount;
    println!("front-left mount {:.3} -> {:.3} m", tyred.y, bare.y);
    assert!((0.07..0.16).contains(&(tyred.y - bare.y)), "dropped {}", tyred.y - bare.y);
}

#[test]
fn a_wheel_taken_off_with_nothing_under_it_drops_its_corner_on_the_drum() {
    let mount = WHEEL_SPECS[0].mount_local;
    let mut yard = Yard::new(0.0, 0.0, 0.0);
    yard.run(3.0);
    let before = yard.position() + yard.rotation() * mount;
    let rim = yard.app.world_mut().spawn(DetachablePart {
        name: "Part_Wheel_Rim_FL".to_owned(),
        module: VehicleModule::FrameSuspension,
        installed: false,
        required_bolts: Vec::new(),
        mass_kg: 13.0,
        mount_parent: None,
        mount_local_tf: Transform::IDENTITY,
    });
    let rim = rim.id();
    let mut registry = yard.app.world_mut().resource_mut::<BukhankaRegistry>();
    registry.parts_by_name.insert("Part_Wheel_Rim_FL".to_owned(), rim);
    yard.run(5.0);
    let after = yard.position() + yard.rotation() * mount;
    let drop = before.y - after.y;
    println!("front-left mount drops {drop:.3} m");
    assert!((0.11..0.21).contains(&drop), "dropped {drop}");
    let drum = yard.app.world().resource::<SuspensionState>().wheels[0];
    assert!(drum.grounded && drum.normal_force > 1_000.0, "{drum:?}");
}

#[test]
fn a_jack_lifts_by_its_height_above_the_ground_it_stands_on() {
    for height in [0.0, 3.0] {
        let mut yard = Yard::new(height, 0.0, 0.0);
        yard.run(3.0);
        let lift = 0.21;
        let pad = yard.jack(WheelCorner::FrontLeft, lift);
        let rest = yard.height_of(pad);
        yard.run(3.0);
        let now = yard.height_of(pad);
        println!("ground {height} m: pad {rest:.3} -> {now:.3} m above it");
        assert!((now - rest - lift).abs() < 0.05, "ground {height} m: pad rose {}", now - rest);
        let wheel = yard.app.world().resource::<SuspensionState>().wheels[0];
        assert!(!wheel.grounded, "ground {height} m: the jacked wheel still carries load");
    }
}

#[test]
fn a_pump_takes_three_tenths_of_a_second() {
    let mut yard = Yard::new(0.0, 0.0, 0.0);
    yard.run(3.0);
    yard.jack(WheelCorner::FrontLeft, 0.07);
    yard.run(0.15);
    let half = yard.jacks().jacks[0].lift_height;
    assert!((half - 0.035).abs() < 0.005, "{half}");
    yard.run(0.2);
    assert_eq!(yard.jacks().jacks[0].lift_height, 0.07);
}

#[test]
fn a_jacked_van_on_a_slope_with_the_handbrake_off_rolls_off_the_jack() {
    let mut yard = Yard::new(0.0, 0.12, 0.0);
    yard.app.world_mut().resource_mut::<EngineSimState>().handbrake = false;
    yard.run(0.5);
    yard.jack(WheelCorner::FrontLeft, 0.14);
    yard.run(4.0);
    let jack = &yard.jacks().jacks[0];
    assert!(jack.lift_height == 0.0 && jack.placed_corner.is_none(), "{jack:?}");
}

#[test]
fn a_jack_finds_its_wheel_on_a_turned_van() {
    // Beside the front left wheel of a van turned a quarter turn: front is +X, its left is -Z.
    let van = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let beside = van * Vec3::new(-0.6, 0.0, 1.15);
    let local = van.inverse() * beside;
    assert_eq!(under(local, JackKind::Bottle2T), Some((Some(WheelCorner::FrontLeft), None)));
    assert_eq!(under(Vec3::new(0.1, 0.0, -1.15), JackKind::FloorTrolley), Some((None, Some(false))));
    assert_eq!(under(Vec3::new(0.0, 0.0, 4.0), JackKind::Bottle5T), None);
}

#[test]
fn a_jack_far_below_the_van_does_not_reach_it() {
    let mut yard = Yard::new(0.0, 0.0, 0.0);
    yard.run(3.0);
    yard.jack(WheelCorner::FrontLeft, 0.21);
    let body = yard.jacks().jacks[0].entity;
    // Down where the floor of the inspection pit is.
    let at = yard.app.world().get::<Transform>(body).unwrap().translation - Vec3::Y * 1.6;
    yard.app.world_mut().entity_mut(body).insert(Transform::from_translation(at));
    let before = yard.position();
    yard.run(2.0);
    let jack = &yard.jacks().jacks[0];
    assert!(jack.lift_target == 0.0 && jack.placed_corner.is_none(), "{jack:?}");
    assert!(yard.position().distance(before) < 0.01);
}
