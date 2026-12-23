//! Jacks as the van feels them. `inventory.rs` holds which jack stands where and how far it has
//! been pumped; this ramps the saddle, pushes the van up from where the jack really is, and lets go
//! when the van slides off it.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot, WheelCorner};
use super::engine_sim::EngineSimState;
use super::inventory::{HandsState, JackKind, JackState, MechanicSfx, SimLayer};
use super::wheels::WHEEL_SPECS;

/// Height of the van's jacking points in its own frame, m.
pub const SADDLE_HEIGHT: f32 = 0.34;
/// How long the saddle takes over one pump, s.
pub const PUMP_SECONDS: f32 = 0.3;
/// The van has left the jack once its jacking point is this far off it sideways, m.
pub const SLIDE_OFF_M: f32 = 0.30;
/// Ground steeper than this does not hold a jacked van, rad.
pub const MAX_JACK_SLOPE: f32 = 6.0 * std::f32::consts::PI / 180.0;

/// A jacking point higher than this above a jack's foot is out of its reach, m: a jack on the
/// floor of the inspection pit must not lift from there. Another jack can have the point 0.46 m up.
const REACH_M: f32 = 0.9;
/// Preload of the saddle, what the corner weighs as the jack takes it, N.
const PRELOAD_N: f32 = 5_200.0;
/// What the saddle's cup holds the van with sideways, N·s/m.
const SADDLE_GRIP: f32 = 16_000.0;

fn stiffness(kind: JackKind) -> (f32, f32) {
    match kind {
        JackKind::FloorTrolley => (95_000.0, 9_800.0),
        _ => (72_000.0, 7_600.0),
    }
}

/// How a jack stands on ground with this normal: flat on it. Stood level on a slope the long
/// trolley jack starts half buried, and the solver throws it out.
pub fn standing(normal: Vec3, yaw: f32) -> Quat {
    Quat::from_rotation_arc(Vec3::Y, normal) * Quat::from_rotation_y(yaw)
}

/// Which wheel a jack standing at `local`, in the van's frame, lifts: one corner, or for the
/// trolley jack under a differential the whole axle (`Some(true)` is the front one).
pub fn under(local: Vec3, kind: JackKind) -> Option<(Option<WheelCorner>, Option<bool>)> {
    if kind == JackKind::FloorTrolley && local.x.abs() < 0.38 && (0.78..=1.55).contains(&local.z.abs()) {
        return Some((None, Some(local.z >= 0.0)));
    }
    let off = |m: Vec3| Vec2::new(m.x - local.x, m.z - local.z).length();
    WHEEL_SPECS
        .iter()
        .min_by(|a, b| off(a.mount_local).total_cmp(&off(b.mount_local)))
        .filter(|s| off(s.mount_local) < 1.35)
        .map(|s| (Some(s.corner), None))
}

#[allow(clippy::too_many_arguments)]
pub fn step_jacks(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    registry: Res<BukhankaRegistry>,
    sim: Res<EngineSimState>,
    mut jacks: ResMut<JackState>,
    mut hands: ResMut<HandsState>,
    jack_tf: Query<&Transform, Without<BukhankaRoot>>,
    mut commands: Commands,
    mut body_q: Query<(&Position, &Rotation, Forces), With<BukhankaRoot>>,
) {
    let Some(root) = registry.root else { return };
    let Ok((pos, rot, mut forces)) = body_q.get_mut(root) else { return };
    let (pos, rot) = (pos.0, rot.0);
    let dt = time.delta_secs();

    for jack in &mut jacks.jacks {
        if jack.lift_target <= 0.0 && jack.lift_height <= 0.0 {
            jack.release();
            continue;
        }
        let rate = jack.step_lift / PUMP_SECONDS * dt;
        jack.lift_height += (jack.lift_target - jack.lift_height).clamp(-rate, rate);
        let Ok(at) = jack_tf.get(jack.entity).map(|t| t.translation) else { continue };

        let filter = SpatialQueryFilter::from_mask(SimLayer::World).with_excluded_entities([root, jack.entity]);
        let floor = spatial.cast_ray(at + Vec3::Y * 0.2, Dir3::NEG_Y, 1.0, true, &filter);
        let ground = floor.map_or(at.y, |hit| at.y + 0.2 - hit.distance);
        let slope = floor.map_or(0.0, |hit| hit.normal.angle_between(Vec3::Y));

        // The point of the van over the jack, and how high it stood when the saddle met it.
        let (saddle, rest) = *jack.saddle.get_or_insert_with(|| {
            let mut local = rot.inverse() * (Vec3::new(at.x, ground + SADDLE_HEIGHT, at.z) - pos);
            local.y = SADDLE_HEIGHT;
            (local, (pos + rot * local).y - ground)
        });
        let point = pos + rot * saddle;
        if rest > REACH_M {
            jack.release();
            commands.entity(jack.entity).insert(RigidBody::Dynamic);
            hands.notify("The jack cannot reach the van from down there.");
            hands.push_sfx(MechanicSfx::ErrorBuzz);
            continue;
        }
        if Vec2::new(point.x - at.x, point.z - at.z).length() > SLIDE_OFF_M {
            jack.release();
            // Nothing stands on it any more: it can be knocked over again.
            commands.entity(jack.entity).insert(RigidBody::Dynamic);
            hands.notify("The van slid off the jack!");
            hands.push_sfx(MechanicSfx::DoorSlam);
            continue;
        }

        let (k, d) = stiffness(jack.kind);
        let speed = forces.velocity_at_point(point);
        let error = ground + rest + jack.lift_height - point.y;
        let preload = PRELOAD_N * (jack.lift_height / 0.05).clamp(0.0, 1.0);
        let up = (preload + error * k - speed.y * d).clamp(0.0, jack.max_force);
        forces.apply_force_at_point(Vec3::Y * up, point);

        // The cup keeps the van on the saddle only while the van itself stands still.
        if sim.handbrake && slope <= MAX_JACK_SLOPE {
            let hold = -Vec3::new(speed.x, 0.0, speed.z) * SADDLE_GRIP;
            forces.apply_force_at_point(hold.clamp_length_max(up * 0.6), point);
        }
    }
}

/// What to say as a jack is pumped where the van may roll off it.
pub fn warning(handbrake: bool, slope: f32) -> Option<&'static str> {
    if !handbrake {
        Some("Handbrake is off: the van can roll off the jack!")
    } else if slope > MAX_JACK_SLOPE {
        Some("The ground is steeper than 6°: the van can roll off the jack!")
    } else {
        None
    }
}
