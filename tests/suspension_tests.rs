//! The leaf springs under the van's weight: the game's spring and anti-roll functions on a
//! heave, pitch and roll model, loaded with the exported parts.

mod van;

use bevy::math::{EulerRot, Quat, Vec3};
use my_golf_4_car::bukhanka::part_spec::{MassGroup, PART_SPECS};
use my_golf_4_car::bukhanka::suspension_physics::{
    BUMP_STOP_START, MAX_TRAVEL, SPRING_FREE_LEN, SpringParams, anti_roll, spring_force,
};
use my_golf_4_car::bukhanka::vehicle_mass::mass_properties;
use my_golf_4_car::bukhanka::wheels::WHEEL_SPECS;

const DT: f32 = 1.0 / 60.0;

#[derive(Debug)]
struct Rest {
    pitch_deg: f32,
    roll_deg: f32,
    compression: [f32; 4],
    /// Heights of the front and rear wheel mounts above the ground.
    front_y: f32,
    rear_y: f32,
    speed: f32,
}

/// Drops the van from its spawn height and returns how it stands `seconds` later.
fn settle(without: &[&str], corners: [(bool, bool); 4], seconds: f32) -> Rest {
    let van = mass_properties(&van::points(without));
    let mut com = Vec3::new(0.0, 0.02, 0.0) + van.com;
    let (mut vy, mut pitch, mut roll, mut wx, mut wz) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    let mut previous = [None::<f32>; 4];
    let mut compression = [0.0_f32; 4];
    for _ in 0..(seconds / DT) as usize {
        let rotation = Quat::from_euler(EulerRot::XZY, pitch, roll, 0.0);
        let mount = |i: usize| com + rotation * (WHEEL_SPECS[i].mount_local - van.com);
        let mut load = [0.0_f32; 4];
        let mut grounded = [false; 4];
        for i in 0..4 {
            let length = (mount(i).y - WHEEL_SPECS[i].radius).min(SPRING_FREE_LEN);
            compression[i] = (SPRING_FREE_LEN - length).clamp(0.0, MAX_TRAVEL);
            grounded[i] = compression[i] > 0.0;
            let velocity = previous[i].map_or(0.0, |c| (compression[i] - c) / DT);
            previous[i] = grounded[i].then_some(compression[i]);
            let (leaf, shock) = corners[i];
            let params = SpringParams::corner(WHEEL_SPECS[i].is_front, leaf, shock);
            load[i] = spring_force(compression[i], velocity, &params);
        }
        let bar = anti_roll(compression, grounded);
        let (mut fy, mut tx, mut tz) = (-van.total_kg * 9.81, 0.0, 0.0);
        for i in 0..4 {
            if !grounded[i] {
                continue;
            }
            let f = (load[i] + bar[i]).clamp(0.0, 26_000.0);
            let arm = mount(i) - com;
            fy += f;
            tx -= arm.z * f;
            tz += arm.x * f;
        }
        vy += fy / van.total_kg * DT;
        wx += tx / van.inertia.x * DT;
        wz += tz / van.inertia.z * DT;
        com.y += vy * DT;
        pitch += wx * DT;
        roll += wz * DT;
    }
    let rotation = Quat::from_euler(EulerRot::XZY, pitch, roll, 0.0);
    let height = |z: f32| (com + rotation * (Vec3::new(0.0, 0.72, z) - van.com)).y;
    Rest {
        pitch_deg: pitch.to_degrees(),
        roll_deg: roll.to_degrees(),
        compression,
        front_y: height(1.15),
        rear_y: height(-1.15),
        speed: vy.abs() + wx.abs() + wz.abs(),
    }
}

const FITTED: [(bool, bool); 4] = [(true, true); 4];

#[test]
fn the_van_settles_level_within_three_seconds() {
    let rest = settle(&[], FITTED, 3.0);
    println!("{rest:?}");
    assert!(rest.speed < 0.02, "still moving: {}", rest.speed);
    assert!(rest.pitch_deg.abs() < 1.0 && rest.roll_deg.abs() < 1.0, "{rest:?}");
    for c in rest.compression {
        assert!((0.135..0.165).contains(&c), "{rest:?}");
    }
}

#[test]
fn taking_the_engine_out_lets_the_front_rise() {
    let engine: Vec<&str> = PART_SPECS.iter().filter(|s| s.group == MassGroup::Engine).map(|s| s.name).collect();
    let (full, empty) = (settle(&[], FITTED, 6.0), settle(&engine, FITTED, 6.0));
    let rise = empty.front_y - full.front_y;
    println!("front rises {rise:.4} m, rear {:.4} m", empty.rear_y - full.rear_y);
    assert!((0.020..=0.030).contains(&rise), "front rose {rise:.4} m");
}

#[test]
fn a_corner_without_its_leaf_spring_rides_the_bump_stop() {
    let mut corners = FITTED;
    corners[0].0 = false;
    let rest = settle(&[], corners, 6.0);
    assert!(rest.compression[0] > BUMP_STOP_START, "{rest:?}");
    assert!(rest.roll_deg.abs() > 0.5, "the corner should sag: {rest:?}");
}

#[test]
fn a_corner_without_its_shock_is_barely_damped() {
    let fitted = SpringParams::corner(true, true, true);
    let bare = SpringParams::corner(true, true, false);
    for velocity in [0.5, -0.5] {
        let damping = |p| spring_force(0.1, velocity, p) - spring_force(0.1, 0.0, p);
        assert!((damping(&bare) - damping(&fitted) * 0.15).abs() < 0.5);
    }
    assert_eq!(spring_force(0.1, 0.0, &bare), spring_force(0.1, 0.0, &fitted));
}

#[test]
fn the_anti_roll_bar_needs_both_wheels_on_the_ground() {
    let compression = [0.20, 0.10, 0.16, 0.14];
    assert_eq!(anti_roll(compression, [true; 4]).map(f32::round), [750.0, -750.0, 96.0, -96.0]);
    assert_eq!(anti_roll(compression, [true, false, false, true]), [0.0; 4]);
}

/// The leaf spring and shock a corner asks for are the ones on that side of the van.
#[test]
fn every_corner_names_its_own_spring_and_shock() {
    let parts = van::exported_parts();
    for spec in &WHEEL_SPECS {
        for name in [spec.spring_part_name, spec.shock_part_name] {
            let part = parts.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name}"));
            assert!(part.centre.x * spec.mount_local.x > 0.0, "{name} at {}", part.centre);
            assert!(part.centre.z * spec.mount_local.z > 0.0, "{name} at {}", part.centre);
        }
    }
}
