//! Single source of truth for Bukhanka wheel corner geometry.
//!
//! Verified against `assets/models/01_frame_suspension.glb`:
//! `Part_Wheel_Rim_FL` sits at **x = -0.721** (front = +Z, up = +Y), so in this vehicle
//! **left = -X and right = +X** — exactly like the passports, leaf springs and mass table.
//! Every subsystem (suspension springs, tire wear/pressure, hazards, mass, fluids) must read
//! corner positions from here instead of keeping its own mirrored copy.

use bevy::prelude::*;

use super::assets::WheelCorner;

#[derive(Clone, Copy, Debug)]
pub struct WheelSpec {
    pub corner: WheelCorner,
    /// Anchor point in the vehicle frame where the leaf-spring raycast starts.
    pub mount_local: Vec3,
    pub radius: f32,
    pub is_front: bool,
    pub rim_part_name: &'static str,
    pub spring_part_name: &'static str,
    pub shock_part_name: &'static str,
}

pub const WHEEL_SPECS: [WheelSpec; 4] = [
    WheelSpec {
        corner: WheelCorner::FrontLeft,
        mount_local: Vec3::new(-0.721, 0.720, 1.150),
        radius: 0.372,
        is_front: true,
        rim_part_name: "Part_Wheel_Rim_FL",
        spring_part_name: "Part_Susp_LeafSpring_FL",
        shock_part_name: "Part_Susp_Shock_FL",
    },
    WheelSpec {
        corner: WheelCorner::FrontRight,
        mount_local: Vec3::new(0.721, 0.720, 1.150),
        radius: 0.372,
        is_front: true,
        rim_part_name: "Part_Wheel_Rim_FR",
        spring_part_name: "Part_Susp_LeafSpring_FR",
        shock_part_name: "Part_Susp_Shock_FR",
    },
    WheelSpec {
        corner: WheelCorner::RearLeft,
        mount_local: Vec3::new(-0.721, 0.720, -1.150),
        radius: 0.372,
        is_front: false,
        rim_part_name: "Part_Wheel_Rim_RL",
        spring_part_name: "Part_Susp_LeafSpring_RL",
        shock_part_name: "Part_Susp_Shock_RL",
    },
    WheelSpec {
        corner: WheelCorner::RearRight,
        mount_local: Vec3::new(0.721, 0.720, -1.150),
        radius: 0.372,
        is_front: false,
        rim_part_name: "Part_Wheel_Rim_RR",
        spring_part_name: "Part_Susp_LeafSpring_RR",
        shock_part_name: "Part_Susp_Shock_RR",
    },
];

/// Index into `WHEEL_SPECS`, tire telemetry arrays and suspension telemetry arrays.
pub fn index_of(corner: WheelCorner) -> usize {
    match corner {
        WheelCorner::FrontLeft => 0,
        WheelCorner::FrontRight => 1,
        WheelCorner::RearLeft => 2,
        WheelCorner::RearRight => 3,
    }
}

pub fn spec_for(corner: WheelCorner) -> &'static WheelSpec {
    &WHEEL_SPECS[index_of(corner)]
}

/// World-space position of a wheel mount for a vehicle pose (yaw-only rotation is enough here,
/// the pitch/roll offset of a few centimetres never moves a wheel out of a 0.52 m hazard radius).
pub fn mount_world(spec: &WheelSpec, veh_pos: Vec3, veh_yaw: f32) -> Vec3 {
    let rot = Quat::from_rotation_y(veh_yaw);
    veh_pos + rot * spec.mount_local
}
