//! The tool at work on a bolt: its head anchor sits on the bolt's axis, sweeps and re-seats, and
//! the bolt turns with it. The tightness itself changes at once; this is what is seen.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;

use super::input::{Action, Actions};
use super::assets::BoltSocket;
use super::body_layout::DoorwayCollider;
use super::detach::{ClearOfVehicle, Released, SOLID_LAYERS, loose_layers, pulled_back, stops_items};
use super::inventory::{HandsState, PhysicalItem, WorkshopKind};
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

/// What a thing in the hand can do with a bolt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Yes,
    /// The right sort of tool for a head of another size.
    WrongSize,
    /// A ratchet with nothing on its drive.
    NoSocket,
    No,
}

pub fn tool_fits(held: Option<WorkshopKind>, bolt: &BoltSocket) -> Fit {
    if bolt.is_wheel_lug.is_some() {
        return if held == Some(WorkshopKind::LugWrench) { Fit::Yes } else { Fit::No };
    }
    if bolt.is_hose_clamp {
        return if held == Some(WorkshopKind::Screwdriver) { Fit::Yes } else { Fit::No };
    }
    match held {
        Some(WorkshopKind::Wrench(mm) | WorkshopKind::Socket(mm) | WorkshopKind::Ratchet(Some(mm))) => {
            if mm == bolt.wrench_mm { Fit::Yes } else { Fit::WrongSize }
        }
        Some(WorkshopKind::Ratchet(None)) => Fit::NoSocket,
        _ => Fit::No,
    }
}

/// The socket on a ratchet's drive, and the ratchet's own head from before it went on.
#[derive(Component, Debug, Clone, Copy)]
pub struct FittedSocket {
    pub socket: Entity,
    bare_head: Option<Transform>,
}

/// The underside of the ratchet's head, where the drive square comes out.
const DRIVE: Vec3 = Vec3::new(0.0, -0.010, -0.145);
const BARE_HEAD: Vec3 = Vec3::new(0.0, -0.024, -0.145);

/// Pushes a socket onto the ratchet's drive: one tool from then on, which carries it.
pub fn fit_socket(
    commands: &mut Commands,
    (ratchet, tool, anchors): (Entity, &mut PhysicalItem, &mut ToolAnchors),
    (socket, part, own): (Entity, &mut PhysicalItem, ToolAnchors),
) {
    let WorkshopKind::Socket(mm) = part.kind else { return };
    // How far the socket's mouth is from its middle.
    let reach = own.head.map_or(0.015, |head| head.translation.y);
    let bare_head = anchors.head;
    anchors.head = Some(Transform::from_translation(DRIVE - Vec3::Y * (2.0 * reach)));
    // The body goes first: a child with one of its own would be a second thing in the hand.
    // With it what it knew about the van: taken off again, it has to get clear of it anew.
    commands
        .entity(socket)
        .remove::<(RigidBody, Sensor, SleepingDisabled, LinearVelocity, AngularVelocity)>()
        .remove::<(Released, ClearOfVehicle)>();
    commands.entity(socket).insert_recursive::<Children>(ColliderDisabled).insert((
        ChildOf(ratchet),
        Transform::from_translation(DRIVE - Vec3::Y * reach).with_rotation(Quat::from_rotation_z(PI)),
        Visibility::Inherited,
    ));
    part.stowed_in = Some(ratchet);
    tool.kind = WorkshopKind::Ratchet(Some(mm));
    tool.label = format!("Ratchet + {mm} mm");
    tool.weight_kg += part.weight_kg;
    tool.volume_l += part.volume_l;
    commands.entity(ratchet).insert((FittedSocket { socket, bare_head }, Mass(tool.weight_kg)));
}

/// Pulls the socket off the drive and lays it at `at`, a thing of its own again.
pub fn drop_socket(
    commands: &mut Commands,
    (ratchet, tool, anchors, fitted): (Entity, &mut PhysicalItem, &mut ToolAnchors, FittedSocket),
    part: &mut PhysicalItem,
    at: Transform,
) {
    let socket = fitted.socket;
    anchors.head = fitted.bare_head.or(Some(Transform::from_translation(BARE_HEAD)));
    commands.entity(socket).remove::<ChildOf>();
    commands.entity(socket).remove_recursive::<Children, ColliderDisabled>().insert((
        at,
        Position(at.translation),
        Rotation(at.rotation),
        RigidBody::Dynamic,
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        loose_layers(),
        Visibility::Visible,
    ));
    part.stowed_in = None;
    tool.kind = WorkshopKind::Ratchet(None);
    tool.label = "Ratchet Handle".to_owned();
    tool.weight_kg -= part.weight_kg;
    tool.volume_l -= part.volume_l;
    commands.entity(ratchet).remove::<FittedSocket>().insert(Mass(tool.weight_kg));
}

/// `H` (or a pad's d-pad left on foot): the socket off the ratchet in the hand, to lie ahead of the player.
pub fn take_socket_off(
    mut commands: Commands,
    actions: Actions,
    hands: Res<HandsState>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    mut items: Query<&mut PhysicalItem>,
    mut fitted_q: Query<(&FittedSocket, &mut ToolAnchors)>,
    spatial: SpatialQuery,
    colliders_q: Query<&Collider>,
    sensors_q: Query<(), With<Sensor>>,
    doorways_q: Query<&DoorwayCollider>,
) {
    if !actions.just_pressed(Action::SocketOff) {
        return;
    }
    let Some(ratchet) = hands.main_hand else { return };
    let (Ok((fitted, mut anchors)), Ok(cam)) = (fitted_q.get_mut(ratchet), cam_q.single()) else { return };
    let Ok([mut tool, mut part]) = items.get_many_mut([ratchet, fitted.socket]) else { return };
    let mut at = Transform::from_translation(cam.transform_point(Vec3::new(0.1, -0.25, -0.45)));
    // Not on the far side of a wall.
    if let Ok(collider) = colliders_q.get(fitted.socket) {
        let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
        let solid = |e| stops_items(e, &sensors_q, &doorways_q);
        at.translation = pulled_back(&spatial, collider, cam.translation(), at.translation, at.rotation, &filter, &solid);
    }
    drop_socket(&mut commands, (ratchet, &mut tool, &mut anchors, *fitted), &mut part, at);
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

    fn bolt(wrench_mm: u8) -> BoltSocket {
        BoltSocket {
            name: "Socket_Bolt_M8_Door".to_owned(),
            wrench_mm,
            tightness: 0.75,
            occupied: true,
            bolt_entity: None,
            rest_local_pos: Vec3::ZERO,
            rest_local_rot: Quat::IDENTITY,
            parent_part: None,
            is_wheel_lug: None,
            is_hose_clamp: false,
        }
    }

    #[test]
    fn a_ratchet_needs_the_socket_of_the_bolts_size() {
        let held = |kind, mm| tool_fits(Some(kind), &bolt(mm));
        assert_eq!(held(WorkshopKind::Ratchet(None), 13), Fit::NoSocket);
        assert_eq!(held(WorkshopKind::Ratchet(Some(17)), 17), Fit::Yes);
        assert_eq!(held(WorkshopKind::Ratchet(Some(17)), 13), Fit::WrongSize);
        assert_eq!(held(WorkshopKind::Wrench(13), 17), Fit::WrongSize);
        assert_eq!(held(WorkshopKind::Screwdriver, 13), Fit::No);
        let clamp = BoltSocket { is_hose_clamp: true, ..bolt(10) };
        assert_eq!(tool_fits(Some(WorkshopKind::Ratchet(Some(10))), &clamp), Fit::No);
        assert_eq!(tool_fits(Some(WorkshopKind::Screwdriver), &clamp), Fit::Yes);
        assert_eq!(tool_fits(None, &bolt(10)), Fit::No);
    }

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
        let bolt = bolt(13);
        let out = bolt_mesh_pose(&bolt, 0.75);
        assert!((out.translation.y - 0.0055).abs() < 1e-6, "{}", out.translation);
        assert!((out.rotation.angle_between(Quat::IDENTITY) - 2.0 * SWING).abs() < 1e-3);
        let clamp = BoltSocket { is_hose_clamp: true, ..bolt };
        assert_eq!(bolt_mesh_pose(&clamp, 0.0), Transform::IDENTITY);
    }
}
