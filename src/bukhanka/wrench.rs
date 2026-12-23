//! The tool at work on a bolt: its head anchor sits on the bolt's axis, sweeps and re-seats, and
//! the bolt turns with it. The tightness itself changes at once; this is what is seen.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::BoltSocket;
use super::inventory::HandsState;
use super::player::PlayerCamera;

/// One stroke: the working sweep, then lifting back for the next.
pub const STROKE_S: f32 = 0.40;
const SWEEP_S: f32 = 0.28;
/// How long the tool stays on the bolt after a stroke, so that it does not jump between repeats.
const LINGER_S: f32 = 0.05;
/// Half the arc of a stroke.
const SWING: f32 = 35.0 * PI / 180.0;
/// A slack bolt stands this far out of its hole.
const BACKOUT_M: f32 = 0.022;
/// The bolt turns as far as the jaw does: one sweep for each quarter of its travel.
const FULL_TRAVEL: f32 = 4.0 * 2.0 * SWING;
/// Lift while the jaw goes back, and while it rides over a head of the wrong size.
const RESEAT_M: f32 = 0.006;
const SLIP_M: f32 = 0.008;

/// The points of a tool that code needs, in its own space.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ToolAnchors {
    /// Where it meets its work, +Y along the axis of the work.
    pub head: Option<Transform>,
    /// Where the fist closes.
    pub grip: Option<Transform>,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolStroke {
    pub tool: Entity,
    pub socket: Entity,
    pub t: f32,
    /// The bolt's tightness before and after.
    pub from: f32,
    pub to: f32,
    pub loosening: bool,
    /// The tool is the wrong size: it sweeps over the head and the bolt stays.
    pub slipped: bool,
}

impl ToolStroke {
    /// The tightness the bolt is seen at.
    pub fn shown(&self) -> f32 {
        let s = (self.t / SWEEP_S).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * s * s * (3.0 - 2.0 * s)
    }

    /// The angle of the tool about the bolt's axis, and how far off the head it is lifted.
    /// Loosening is anticlockwise seen from outside, a rising angle.
    pub fn swing(&self) -> (f32, f32) {
        let way = if self.loosening { 1.0 } else { -1.0 };
        if self.t <= SWEEP_S {
            let s = (self.t / SWEEP_S).clamp(0.0, 1.0);
            let s = s * s * (3.0 - 2.0 * s);
            let lift = if self.slipped { SLIP_M * (s * PI).sin() } else { 0.0 };
            (way * SWING * (2.0 * s - 1.0), lift)
        } else {
            let back = ((self.t - SWEEP_S) / (STROKE_S - SWEEP_S)).clamp(0.0, 1.0);
            (way * SWING * (1.0 - 2.0 * back), RESEAT_M * (back * PI).sin())
        }
    }
}

/// A clamp's screw and the nuts of a U-bolt are part of a mesh that does not move.
fn turns(bolt: &BoltSocket) -> bool {
    !bolt.is_hose_clamp && !bolt.name.contains("UBolt")
}

/// The bolt mesh in its socket at this tightness.
pub fn bolt_mesh_pose(bolt: &BoltSocket, tightness: f32) -> Transform {
    let loose = if turns(bolt) { (1.0 - tightness).clamp(0.0, 1.0) } else { 0.0 };
    Transform {
        translation: bolt.rest_local_pos + Vec3::Y * (loose * BACKOUT_M),
        rotation: bolt.rest_local_rot * Quat::from_rotation_y(loose * FULL_TRAVEL),
        ..default()
    }
}

/// Where on this bolt a tool's head goes, and the axis it turns about, in the world.
pub fn seat(bolt: &BoltSocket, socket: &Transform, tightness: f32) -> (Vec3, Vec3) {
    // The clamp's ring lies round the socket's +Y, the hose; its screw faces +X.
    if bolt.is_hose_clamp {
        return (socket.transform_point(Vec3::X * 0.035), socket.rotation * Vec3::X);
    }
    let axis = socket.rotation * Vec3::Y;
    if bolt.name.contains("UBolt") {
        return (socket.transform_point(Vec3::X * 0.048), axis);
    }
    // The middle of the hex head above the face it clamps.
    let head = if bolt.is_wheel_lug.is_some() {
        0.015
    } else {
        match bolt.wrench_mm {
            10 => 0.003,
            13 => 0.004,
            17 => 0.005,
            _ => 0.006,
        }
    };
    let out = (1.0 - tightness).clamp(0.0, 1.0) * BACKOUT_M;
    (socket.translation + axis * (head + out), axis)
}

/// The pose of a tool whose `head` anchor is on `point` along `axis`, its handle toward the eye and
/// then turned by `swing` about the axis.
pub fn tool_on_bolt(head: Transform, grip: Transform, point: Vec3, axis: Vec3, eye: Vec3, swing: f32) -> Transform {
    // The handle and the line to the eye, both square to the axis.
    let handle = head.rotation.inverse() * (grip.translation - head.translation);
    let handle = Vec3::new(handle.x, 0.0, handle.z).try_normalize().unwrap_or(Vec3::Z);
    let toward = (eye - point).reject_from_normalized(axis).try_normalize().unwrap_or_else(|| axis.any_orthonormal_vector());
    let in_head = Mat3::from_cols(Vec3::Y.cross(handle), Vec3::Y, handle);
    let in_world = Mat3::from_cols(axis.cross(toward), axis, toward);
    let seated = Quat::from_mat3(&(in_world * in_head.transpose()));
    let rotation = Quat::from_axis_angle(axis, swing) * seated * head.rotation.inverse();
    Transform { translation: point - rotation * head.translation, rotation, ..default() }
}

/// Puts the held tool on the bolt it is turning and turns the bolt with it. Runs after the tool has
/// been placed in the hand, and ends the stroke.
#[allow(clippy::type_complexity)]
pub fn work_the_tool(
    time: Res<Time>,
    mut hands: ResMut<HandsState>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    anchors_q: Query<&ToolAnchors>,
    bolts_q: Query<(&BoltSocket, &GlobalTransform)>,
    mut poses: Query<(&mut Transform, Option<&mut Position>, Option<&mut Rotation>)>,
) {
    let Some(mut stroke) = hands.stroke else { return };
    stroke.t += time.delta_secs().min(0.05);
    let held = hands.main_hand == Some(stroke.tool);
    let over = !held || stroke.t >= STROKE_S + LINGER_S;
    hands.stroke = (!over).then_some(stroke);

    let Ok((bolt, socket)) = bolts_q.get(stroke.socket) else { return };
    let shown = if over { bolt.tightness } else { stroke.shown() };
    if let Some(Ok((mut mesh, ..))) = bolt.bolt_entity.map(|e| poses.get_mut(e)) {
        let pose = bolt_mesh_pose(bolt, shown);
        (mesh.translation, mesh.rotation) = (pose.translation, pose.rotation);
    }
    if over {
        return;
    }
    let (Ok(cam), Ok(ToolAnchors { head: Some(head), grip })) = (cam_q.single(), anchors_q.get(stroke.tool)) else {
        return;
    };
    let (point, axis) = seat(bolt, &socket.compute_transform(), shown);
    let (swing, lift) = stroke.swing();
    let grip = grip.unwrap_or_default();
    let at = tool_on_bolt(*head, grip, point + axis * lift, axis, cam.translation(), swing);
    if let Ok((mut tf, position, rotation)) = poses.get_mut(stroke.tool) {
        (tf.translation, tf.rotation) = (at.translation, at.rotation);
        if let Some(mut position) = position {
            position.0 = at.translation;
        }
        if let Some(mut rotation) = rotation {
            rotation.0 = at.rotation;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(t: f32, loosening: bool, slipped: bool) -> ToolStroke {
        let me = Entity::PLACEHOLDER;
        ToolStroke { tool: me, socket: me, t, from: 0.5, to: if slipped { 0.5 } else { 0.25 }, loosening, slipped }
    }

    #[test]
    fn a_head_anchor_lands_on_the_bolt_whichever_way_it_points() {
        let axis = Vec3::new(1.0, 2.0, -0.5).normalize();
        let (point, eye) = (Vec3::new(0.3, 1.1, -2.0), Vec3::new(0.0, 1.7, -1.0));
        // A wrench, a socket on its ratchet (upside down) and a screwdriver (on its side).
        let heads = [
            Transform::from_xyz(0.0, 0.0, -0.1026),
            Transform::from_xyz(0.0, 0.014, 0.0).with_rotation(Quat::from_rotation_z(PI)),
            Transform::from_xyz(0.0, 0.0, -0.176).with_rotation(Quat::from_rotation_x(PI / 2.0)),
        ];
        for head in heads {
            let at = tool_on_bolt(head, Transform::IDENTITY, point, axis, eye, 0.0);
            assert!(at.transform_point(head.translation).abs_diff_eq(point, 1e-5), "{head:?}");
            assert!((at.rotation * head.rotation * Vec3::Y).abs_diff_eq(axis, 1e-5), "{head:?}");
            // A swing turns it about the axis through the same point.
            let swung = tool_on_bolt(head, Transform::IDENTITY, point, axis, eye, SWING);
            assert!(swung.transform_point(head.translation).abs_diff_eq(point, 1e-5), "{head:?}");
            assert!((swung.rotation.angle_between(at.rotation) - SWING).abs() < 1e-3, "{head:?}");
        }
        // The wrench's handle comes toward the eye.
        let at = tool_on_bolt(heads[0], Transform::IDENTITY, point, axis, eye, 0.0);
        let handle = (at.translation - point).normalize();
        assert!(handle.dot((eye - point).reject_from_normalized(axis).normalize()) > 0.999);
    }

    #[test]
    fn a_stroke_sweeps_seventy_degrees_and_comes_back_lifted() {
        assert_eq!(stroke(0.0, true, false).swing(), (-SWING, 0.0));
        assert_eq!(stroke(SWEEP_S, true, false).swing().0, SWING);
        assert_eq!(stroke(SWEEP_S, false, false).swing().0, -SWING);
        let (back, lift) = stroke(f32::midpoint(SWEEP_S, STROKE_S), true, false).swing();
        assert!(back.abs() < 1e-5 && (lift - RESEAT_M).abs() < 1e-5, "{back} {lift}");
        assert_eq!((stroke(0.0, true, false).shown(), stroke(STROKE_S, true, false).shown()), (0.5, 0.25));
        // Slipping, it rides over the head and the bolt stays where it is.
        assert!(stroke(SWEEP_S / 2.0, true, true).swing().1 > 0.007);
        assert_eq!(stroke(SWEEP_S, true, true).shown(), 0.5);
    }

    #[test]
    fn a_quarter_of_the_travel_turns_the_bolt_one_sweep() {
        let bolt = BoltSocket {
            name: "Socket_Bolt_M8_Door".to_owned(),
            wrench_mm: 13,
            tightness: 0.75,
            occupied: true,
            bolt_entity: None,
            rest_local_pos: Vec3::ZERO,
            rest_local_rot: Quat::IDENTITY,
            parent_part: None,
            is_wheel_lug: None,
            is_hose_clamp: false,
        };
        let out = bolt_mesh_pose(&bolt, 0.75);
        assert!((out.translation.y - 0.0055).abs() < 1e-6, "{}", out.translation);
        assert!((out.rotation.angle_between(Quat::IDENTITY) - 2.0 * SWING).abs() < 1e-3);
        let clamp = BoltSocket { is_hose_clamp: true, ..bolt };
        assert_eq!(bolt_mesh_pose(&clamp, 0.0), Transform::IDENTITY);
    }
}
