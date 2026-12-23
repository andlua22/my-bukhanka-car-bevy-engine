//! What the eye sees move with the live axles: wheels, leaf springs, shocks, tie rod, drag link
//! and driveshafts. The geometry is pure; one system applies it. All points are in the van's frame.

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use super::assets::{AnimDriveshaft, AnimWheel, BoltSocket, BukhankaRegistry, DetachablePart, WheelCorner};
use super::drivetrain::DrivetrainState;
use super::engine_sim::{DriveMode, EngineSimState};
use super::suspension_physics::SuspensionState;
use super::wheels::{WHEEL_SPECS, index_of};

/// Height of an axle's origin, and of its hubs, in the exported pose.
const HUB_Y: f32 = 0.372;
const TRACK: f32 = 1.442;
const FRONT_AXLE_Z: f32 = 1.150;
/// Final drive: turns of a driveshaft per turn of its wheels.
const FINAL_DRIVE: f32 = 4.11;

/// Where a solid axle is, as a rigid motion from the exported pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxlePose {
    pub z: f32,
    pub lift: f32,
    pub roll: f32,
}

impl AxlePose {
    pub fn rest(z: f32) -> Self {
        Self { z, lift: 0.0, roll: 0.0 }
    }

    /// The axle through two hubs; left is -X.
    pub fn from_hubs(z: f32, left_y: f32, right_y: f32) -> Self {
        Self { z, lift: 0.5 * (left_y + right_y) - HUB_Y, roll: (right_y - left_y).atan2(TRACK) }
    }

    pub fn centre(&self) -> Vec3 {
        Vec3::new(0.0, HUB_Y + self.lift, self.z)
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_z(self.roll)
    }

    /// Where a point fixed to the axle in the exported pose is now.
    pub fn carry(&self, point: Vec3) -> Vec3 {
        self.centre() + self.rotation() * (point - Vec3::new(0.0, HUB_Y, self.z))
    }
}

/// Where a point on a front knuckle goes when the wheels steer by `angle`.
pub fn steer_about_kingpin(point: Vec3, angle: f32) -> Vec3 {
    let pin = Vec3::new(point.x.signum() * WHEEL_SPECS[1].mount_local.x, point.y, FRONT_AXLE_Z);
    pin + Quat::from_rotation_y(angle) * (point - pin)
}

/// The pose of a rod whose ends were modelled at `joints` and are now at `now`. It is stretched
/// along its own axis, so both ends stay exactly on their joints. `rest` has unit scale.
pub fn rod_pose(rest: Transform, joints: [Vec3; 2], now: [Vec3; 2]) -> Transform {
    let to_local = rest.rotation.inverse();
    let rod = to_local * (joints[1] - joints[0]);
    let want = now[1] - now[0];
    let axis = rod.abs().max_position();
    let along = rod[axis];
    let squared = want.length_squared() - rod.length_squared() + along * along;
    let mut scale = Vec3::ONE;
    scale[axis] = squared.max(0.0).sqrt() / along.abs();
    let turn = Quat::from_rotation_arc((rest.rotation * (scale * rod)).normalize(), want.normalize());
    let rotation = turn * rest.rotation;
    Transform {
        translation: now[0] - rotation * (scale * (to_local * (joints[0] - rest.translation))),
        rotation,
        scale,
    }
}

/// How much of the axle's travel a leaf spring takes at `z`: all of it under the U-bolts, none
/// at the eyes.
pub fn leaf_weight(z: f32, axle_z: f32, front_eye_z: f32, rear_eye_z: f32) -> f32 {
    let eye = if z > axle_z { front_eye_z } else { rear_eye_z };
    let t = (((z - axle_z) / (eye - axle_z)).abs().min(1.0) - 0.1).max(0.0) / 0.9;
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// A leaf spring whose mesh and bolts can be bent: what they were as exported.
#[derive(Component)]
pub struct BentLeaf {
    meshes: Vec<(Handle<Mesh>, Vec<[f32; 3]>)>,
    sockets: Vec<(Entity, Vec3)>,
    bend: f32,
}

/// `(corner, Anchor_Shock top and bottom, Anchor_Spring front, rear and axle)` in the model.
struct CornerJoints {
    shock: [(&'static str, Vec3); 2],
    spring: [(&'static str, Vec3); 3],
}

macro_rules! corner {
    ($c:literal, $x:expr, $top:expr, $bot:expr, $eyes:expr, $seat:expr) => {
        CornerJoints {
            shock: [
                (concat!("Anchor_Shock_", $c, "_Top"), Vec3::new($x * $top.0, $top.1, $top.2)),
                (concat!("Anchor_Shock_", $c, "_Bot"), Vec3::new($x * $bot.0, $bot.1, $bot.2)),
            ],
            spring: [
                (concat!("Anchor_Spring_", $c, "_Front"), Vec3::new($x * $seat.0, 0.578, $eyes.0)),
                (concat!("Anchor_Spring_", $c, "_Rear"), Vec3::new($x * $seat.0, 0.578, $eyes.1)),
                (concat!("Anchor_Spring_", $c, "_Axle"), Vec3::new($x * $seat.0, 0.418, $seat.1)),
            ],
        }
    };
}

/// In `WHEEL_SPECS` order.
const CORNERS: [CornerJoints; 4] = [
    corner!("FL", -1.0, (0.435, 0.682, 1.070), (0.504, 0.340, 1.088), (1.730, 0.570), (0.403, 1.150)),
    corner!("FR", 1.0, (0.435, 0.682, 1.070), (0.504, 0.340, 1.088), (1.730, 0.570), (0.403, 1.150)),
    corner!("RL", -1.0, (0.562, 0.815, -1.150), (0.562, 0.537, -1.150), (-0.570, -1.730), (0.555, -1.150)),
    corner!("RR", 1.0, (0.562, 0.815, -1.150), (0.562, 0.537, -1.150), (-0.570, -1.730), (0.555, -1.150)),
];

/// The drag link's joints measured on the exported mesh: at the knuckle, then at the pitman arm.
const DRAG_LINK: [Vec3; 2] = [Vec3::new(0.460, 0.405, 1.231), Vec3::new(0.490, 0.435, 1.635)];

/// The joints of a driveshaft: the transfer-case yoke, then the pinion flange of its axle.
fn shaft_joints(registry: &BukhankaRegistry, is_front: bool) -> [Vec3; 2] {
    let joints = if is_front {
        [
            ("Anchor_Yoke_TC_Front", Vec3::new(0.110, 0.440, 0.340)),
            ("Anchor_Yoke_FrontAxle", Vec3::new(0.110, 0.388, 0.904)),
        ]
    } else {
        [
            ("Anchor_Yoke_TC_Rear", Vec3::new(0.060, 0.520, 0.025)),
            ("Anchor_Yoke_RearAxle", Vec3::new(0.060, 0.388, -0.904)),
        ]
    };
    joints.map(|j| anchor(registry, j))
}

/// The exported anchor, or the design position for a model without it.
fn anchor(registry: &BukhankaRegistry, (name, design): (&str, Vec3)) -> Vec3 {
    registry.anchors_by_name.get(name).map_or(design, |a| a.vehicle)
}

#[allow(clippy::too_many_arguments)]
pub fn animate_running_gear(
    mut commands: Commands,
    time: Res<Time>,
    susp: Res<SuspensionState>,
    registry: Res<BukhankaRegistry>,
    sim: Res<EngineSimState>,
    drive: Res<DrivetrainState>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts_q: Query<&DetachablePart>,
    wheels_q: Query<(Entity, &AnimWheel)>,
    mut shafts_q: Query<(Entity, &mut AnimDriveshaft)>,
    mut tfs: Query<&mut Transform>,
    mut leaves_q: Query<&mut BentLeaf>,
    children_q: Query<&Children>,
    mesh_q: Query<&Mesh3d>,
    sockets_q: Query<(), With<BoltSocket>>,
) {
    // A part by name with its exported transform, while it is on the van.
    let fitted = |name: &str| {
        let &ent = registry.parts_by_name.get(name)?;
        let part = parts_q.get(ent).ok()?;
        part.installed.then_some((ent, part.mount_local_tf))
    };
    let hub = |i: usize| susp.wheels[i].hub_local_y;
    let axles = [("Part_Axle_Front", FRONT_AXLE_Z, 0), ("Part_Axle_Rear", -FRONT_AXLE_Z, 2)].map(
        |(name, z, left)| match fitted(name) {
            Some((ent, rest)) => {
                let pose = AxlePose::from_hubs(z, hub(left), hub(left + 1));
                if let Ok(mut tf) = tfs.get_mut(ent) {
                    let moved = Transform {
                        translation: pose.carry(rest.translation),
                        rotation: pose.rotation() * rest.rotation,
                        scale: rest.scale,
                    };
                    tf.set_if_neq(moved);
                }
                pose
            }
            None => AxlePose::rest(z),
        },
    );
    let axle_of = |i: usize| axles[i / 2];

    // Wheels sit on their hubs, lean with the axle, steer and spin.
    for (ent, wheel) in &wheels_q {
        if parts_q.get(ent).is_ok_and(|p| !p.installed) {
            continue;
        }
        let Ok(mut tf) = tfs.get_mut(ent) else { continue };
        let i = index_of(wheel.corner);
        let front = matches!(wheel.corner, WheelCorner::FrontLeft | WheelCorner::FrontRight);
        let steer = if front { Quat::from_rotation_y(sim.steer_angle) } else { Quat::IDENTITY };
        tf.translation.y = hub(i);
        tf.rotation = axle_of(i).rotation()
            * wheel.rest_rotation
            * steer
            * Quat::from_rotation_x(drive.wheels[i].spin_angle);
    }

    // Shocks between their frame and axle eyes.
    for (i, (spec, corner)) in WHEEL_SPECS.iter().zip(&CORNERS).enumerate() {
        let Some((ent, rest)) = fitted(spec.shock_part_name) else { continue };
        let [top, bottom] = corner.shock.map(|j| anchor(&registry, j));
        if let Ok(mut tf) = tfs.get_mut(ent) {
            tf.set_if_neq(rod_pose(rest, [top, bottom], [top, axle_of(i).carry(bottom)]));
        }
    }

    // The tie rod rides the front axle.
    let front = axles[0];
    if let Some((ent, rest)) = fitted("Part_Susp_TieRod")
        && let Ok(mut tf) = tfs.get_mut(ent)
    {
        tf.set_if_neq(Transform {
            translation: front.carry(rest.translation),
            rotation: front.rotation() * rest.rotation,
            scale: rest.scale,
        });
    }
    // The drag link rides the knuckle at one end; the pitman arm swings the other fore and aft.
    if let Some((ent, rest)) = fitted("Part_Susp_DragLink")
        && let Ok(mut tf) = tfs.get_mut(ent)
    {
        let [knuckle, pitman] = DRAG_LINK;
        let steered = steer_about_kingpin(knuckle, sim.steer_angle);
        let now = [front.carry(steered), pitman + Vec3::Z * (steered.z - knuckle.z)];
        tf.set_if_neq(rod_pose(rest, DRAG_LINK, now));
    }

    // Driveshafts reach from the transfer case to the flanges and turn with their wheels.
    for (ent, mut shaft) in &mut shafts_q {
        if parts_q.get(ent).is_ok_and(|p| !p.installed) {
            continue;
        }
        let left = if shaft.is_front { 0 } else { 2 };
        // With the front hubs unlocked nothing turns the front shaft.
        if !(shaft.is_front && sim.drive_mode == DriveMode::TwoWd) {
            let omega = 0.5 * (drive.wheels[left].omega + drive.wheels[left + 1].omega);
            shaft.angle = (shaft.angle + omega * FINAL_DRIVE * time.delta_secs()) % std::f32::consts::TAU;
        }
        let Ok(mut tf) = tfs.get_mut(ent) else { continue };
        let Ok(part) = parts_q.get(ent) else { continue };
        let [case, flange] = shaft_joints(&registry, shaft.is_front);
        let mut pose = rod_pose(part.mount_local_tf, [case, flange], [case, axles[left / 2].carry(flange)]);
        pose.rotation *= Quat::from_rotation_z(shaft.angle);
        tf.set_if_neq(pose);
    }

    // Leaf springs bend between their eyes.
    for (i, (spec, corner)) in WHEEL_SPECS.iter().zip(&CORNERS).enumerate() {
        let Some(&ent) = registry.parts_by_name.get(spec.spring_part_name) else { continue };
        let Ok(part) = parts_q.get(ent) else { continue };
        let Ok(mut leaf) = leaves_q.get_mut(ent) else {
            if let Some(leaf) = take_spring(&mut commands, ent, &mut meshes, &children_q, &mesh_q, &sockets_q, &tfs) {
                commands.entity(ent).insert(leaf);
            }
            continue;
        };
        let [front_eye, rear_eye, seat] = corner.spring.map(|j| anchor(&registry, j));
        // Off the van the spring has its own shape again.
        let bend = if part.installed { axle_of(i).carry(seat).y - seat.y } else { 0.0 };
        if (bend - leaf.bend).abs() < 0.001 {
            continue;
        }
        leaf.bend = bend;
        let origin = part.mount_local_tf.translation.z;
        let weight = |z: f32| leaf_weight(z + origin, seat.z, front_eye.z, rear_eye.z);
        for (handle, rest) in &leaf.meshes {
            let Some(mut mesh) = meshes.get_mut(handle) else { continue };
            if let Some(VertexAttributeValues::Float32x3(points)) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
                for (point, rest) in points.iter_mut().zip(rest) {
                    point[1] = rest[1] + bend * weight(rest[2]);
                }
            }
        }
        for &(socket, rest) in &leaf.sockets {
            if let Ok(mut tf) = tfs.get_mut(socket) {
                tf.translation.y = rest.y + bend * weight(rest.z);
            }
        }
    }
}

/// Gives a spring its own copy of its mesh and notes the exported shape, once it has loaded.
fn take_spring(
    commands: &mut Commands,
    spring: Entity,
    meshes: &mut Assets<Mesh>,
    children_q: &Query<&Children>,
    mesh_q: &Query<&Mesh3d>,
    sockets_q: &Query<(), With<BoltSocket>>,
    tfs: &Query<&mut Transform>,
) -> Option<BentLeaf> {
    let children = children_q.get(spring).ok()?;
    let mut leaf = BentLeaf { meshes: Vec::new(), sockets: Vec::new(), bend: 0.0 };
    for &child in children {
        if sockets_q.contains(child) {
            leaf.sockets.push((child, tfs.get(child).ok()?.translation));
            continue;
        }
        let Ok(Mesh3d(shared)) = mesh_q.get(child) else { continue };
        let mesh = meshes.get(shared)?.clone();
        let Some(VertexAttributeValues::Float32x3(points)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            continue;
        };
        let rest = points.clone();
        let own = meshes.add(mesh);
        commands.entity(child).insert(Mesh3d(own.clone()));
        leaf.meshes.push((own, rest));
    }
    (!leaf.meshes.is_empty()).then_some(leaf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(pose: Transform, rest: Transform, point: Vec3) -> Vec3 {
        pose.transform_point(rest.compute_affine().inverse().transform_point3(point))
    }

    #[test]
    fn an_axle_carries_its_points_with_its_hubs() {
        let pose = AxlePose::from_hubs(FRONT_AXLE_Z, 0.30, 0.45);
        for (x, y) in [(-TRACK / 2.0, 0.30), (TRACK / 2.0, 0.45)] {
            let hub = pose.carry(Vec3::new(x, HUB_Y, FRONT_AXLE_Z));
            assert!((hub.y - y).abs() < 0.002, "{hub}");
        }
    }

    #[test]
    fn a_rod_keeps_both_ends_on_their_joints() {
        // The front shock, authored a few degrees off its own Y axis, and the reversed front shaft.
        let shock = Transform::from_xyz(-0.452, 0.559, 1.079)
            .with_rotation(Quat::from_xyzw(0.023, 0.853, -0.038, 0.520).normalize());
        let shaft = Transform::from_xyz(0.110, 0.440, 0.340)
            .with_rotation(Quat::from_xyzw(-0.999, 0.0, 0.0, 0.047).normalize());
        for (rest, joints) in [
            (shock, [CORNERS[0].shock[0].1, CORNERS[0].shock[1].1]),
            (shaft, shaft_joints(&BukhankaRegistry::default(), true)),
        ] {
            let still = rod_pose(rest, joints, joints);
            assert!(still.translation.abs_diff_eq(rest.translation, 1e-5), "{still:?}");
            assert!(still.scale.abs_diff_eq(Vec3::ONE, 1e-4), "{still:?}");
            for lift in [-0.12, 0.08] {
                let now = [joints[0], joints[1] + Vec3::new(0.01, lift, 0.0)];
                let pose = rod_pose(rest, joints, now);
                for (from, to) in joints.into_iter().zip(now) {
                    assert!(moved(pose, rest, from).abs_diff_eq(to, 1e-4), "{} not at {to}", moved(pose, rest, from));
                }
            }
        }
    }

    #[test]
    fn a_leaf_spring_bends_most_under_the_axle_and_not_at_its_eyes() {
        let at = |z| leaf_weight(z, 1.150, 1.730, 0.570);
        assert_eq!((at(1.150), at(1.19), at(1.730), at(0.570), at(1.755)), (1.0, 1.0, 0.0, 0.0, 0.0));
        assert!(at(1.44) > 0.3 && at(1.44) < 0.7 && (at(1.44) - at(0.86)).abs() < 1e-5);
    }

    #[test]
    fn steering_turns_knuckle_points_about_their_own_kingpin() {
        // The drag link's end, inboard of the +X kingpin, goes forward when the wheels turn left.
        let knuckle = DRAG_LINK[0];
        let turned = steer_about_kingpin(knuckle, 0.5);
        assert!(turned.z > knuckle.z + 0.08, "{knuckle} -> {turned}");
        // A point behind a kingpin goes right on either side.
        for x in [-0.7, 0.7] {
            let behind = Vec3::new(x, 0.35, FRONT_AXLE_Z - 0.18);
            assert!(steer_about_kingpin(behind, 0.5).x < x - 0.05);
        }
    }
}
