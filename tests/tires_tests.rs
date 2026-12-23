//! Tyres, brakes and jacks, run through the game's own functions.

use bevy::prelude::*;
use my_golf_4_car::bukhanka::tire_physics::steering_pull;
use my_golf_4_car::bukhanka::wheels::WHEEL_SPECS;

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
