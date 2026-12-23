//! The mechanic's own body: torso, legs that meet the floor, and arms that reach what the hands are
//! busy with. Every piece is a root entity posed in world space each frame, just before transforms
//! are propagated, so nothing lags behind the camera or the van.

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::detach::SOLID_LAYERS;
use super::engine_sim::EngineSimState;
use super::flexible_wiring::HeldCable;
use super::hands::{CarryClass, carry};
use super::inventory::{HandsState, ItemSizeClass, PhysicalItem, WorkshopKind};
use super::player::{CROUCH_FLOAT_M, FirstPersonPlayer, PlayerCamera};
use super::wrench::ToolAnchors;

pub const UPPER_ARM_M: f32 = 0.30;
pub const FOREARM_M: f32 = 0.27;
const THIGH_M: f32 = 0.43;
const SHIN_M: f32 = 0.42;
/// The ankle over the sole of the boot.
const ANKLE_M: f32 = 0.0425;
/// The hips under the middle of the player's body.
const HIP_DROP_M: f32 = 0.08;
/// Where what a hand holds sits, from its wrist: fingers run along -Z, the palm faces -Y.
pub const GRIP_IN_HAND: Vec3 = Vec3::new(0.0, -0.028, -0.065);
/// Past this from the shoulder the back leans after the hand, by no more than `LEAN_M`.
const REACH_M: f32 = 0.56;
const LEAN_M: f32 = 0.22;
/// How far a hand follows the rim round before the wheel slides through it, radians.
const RIM_TRAVEL: f32 = 1.2;
/// The knob of the gear lever, in the lever's own space.
const GEAR_KNOB: Vec3 = Vec3::new(0.013, 0.497, -0.025);
const GEAR_REACH_S: f32 = 0.45;
/// How long the hand stays out after a switch is clicked.
pub const TOUCH_S: f32 = 0.45;
/// A hand takes this long over a change of what it is doing; after that it follows exactly.
const BLEND_S: f32 = 0.15;

/// The faces of the pedal pads, in each pedal's own space.
const GAS_PAD: Vec3 = Vec3::new(0.0, -0.19, -0.12);
const PEDAL_PAD: Vec3 = Vec3::new(0.0, -0.175, -0.115);

/// A piece of the body, posed in world space.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpSegment {
    Torso,
    Thigh { left: bool },
    Shin { left: bool },
    Boot { left: bool },
    UpperArm { left: bool },
    Forearm { left: bool },
    Hand { left: bool },
}

/// A knuckle or middle joint of a hand. Finger 0 is beside the thumb.
#[derive(Component, Debug, Clone, Copy)]
pub struct FpFinger {
    left: bool,
    finger: u8,
    middle: bool,
}

/// How the fingers close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curl {
    #[default]
    Relaxed,
    Rim,
    Knob,
    Button,
    Handle,
    Tool,
}

impl Curl {
    /// Bend of the knuckle and of the middle joint, radians.
    fn joints(self, finger: u8) -> (f32, f32) {
        match self {
            Self::Relaxed => (0.35, 0.40),
            Self::Rim => (1.0, 1.1),
            Self::Knob => (0.6, 0.9),
            // The first finger points, the others are out of its way.
            Self::Button if finger == 0 => (0.05, 0.05),
            Self::Button => (1.3, 1.4),
            Self::Handle => (1.2, 1.3),
            Self::Tool => (1.35, 1.45),
        }
    }
}

/// What a hand is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aim {
    Rest,
    Wheel,
    Gear,
    Touch(Entity),
    Item(Entity),
    Cable,
}

struct HandTarget {
    aim: Aim,
    wrist: Vec3,
    rot: Quat,
    curl: Curl,
}

#[derive(Default)]
struct HandMemory {
    aim: Option<Aim>,
    /// Where the change of aim started from, and where the hand was last, both as the camera sees
    /// it, so that walking does not drag the hand behind.
    from: (Vec3, Quat),
    shown: (Vec3, Quat),
    blend: f32,
}

#[derive(Default)]
struct RigMemory {
    hands: [HandMemory; 2],
    crouch: f32,
    brake: f32,
    gear: i8,
    gear_s: f32,
}

pub struct PlayerCharacterPlugin;

impl Plugin for PlayerCharacterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (spawn_fp_character_rig, animate_fp_body_and_hands)
                .chain()
                // No body stands behind the main menu.
                .in_set(super::state::InWorld)
                // After whatever moves the eye and the tool this frame, before anything is drawn.
                .after(super::player::update_mouse_look_and_cab_cam)
                .after(super::wrench::work_the_tool)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// The middle joint of a limb of bones `a` and `b` reaching from `root` to `target`, bent toward
/// `pole`, and where the limb ends: at the target, or as near as the bones allow.
pub fn two_bone(root: Vec3, target: Vec3, pole: Vec3, a: f32, b: f32) -> (Vec3, Vec3) {
    let to = target - root;
    let reach = to.length().clamp((a - b).abs() + 1e-4, a + b - 1e-4);
    let dir = to.try_normalize().unwrap_or(Vec3::NEG_Y);
    let along = (a * a - b * b + reach * reach) / (2.0 * reach);
    let out = (a * a - along * along).max(0.0).sqrt();
    let side = (pole - dir * pole.dot(dir))
        .try_normalize()
        .unwrap_or_else(|| dir.any_orthonormal_vector());
    (root + dir * along + side * out, root + dir * reach)
}

/// A hand with its fingers along `fingers` and its palm facing `palm`.
fn hand_rot(fingers: Vec3, palm: Vec3) -> Quat {
    let z = -fingers.try_normalize().unwrap_or(Vec3::NEG_Z);
    let y = (-palm - z * (-palm).dot(z))
        .try_normalize()
        .unwrap_or_else(|| z.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
}

/// The hand that has `grip` in it.
fn holding(aim: Aim, grip: Vec3, rot: Quat, curl: Curl) -> HandTarget {
    HandTarget { aim, wrist: grip - rot * GRIP_IN_HAND, rot, curl }
}

/// The hand on the rim at `anchor`, the grip point in the wheel's own space. The wheel has turned
/// `turned` radians about its own Y; the hand goes with it up to `RIM_TRAVEL` and then lets it slide.
fn on_the_rim(wheel: &GlobalTransform, anchor: Vec3, turned: f32, left: bool) -> HandTarget {
    let back = Quat::from_rotation_y(turned.clamp(-RIM_TRAVEL, RIM_TRAVEL) - turned);
    let spoke = back * anchor;
    let grip = wheel.transform_point(spoke);
    let rot = wheel.rotation();
    // Outward along the rim's plane; the palm faces in and the thumb lies toward the top.
    let out = Vec3::new(spoke.x, 0.0, spoke.z).normalize_or_zero();
    let side = if left { 1.0 } else { -1.0 };
    let thumb = Vec3::new(-out.z, 0.0, out.x) * side;
    let (thumb, palm) = (rot * thumb, rot * -out);
    let fingers = if left { thumb.cross(palm) } else { palm.cross(thumb) };
    holding(Aim::Wheel, grip, hand_rot(fingers, palm), Curl::Rim)
}

fn spawn_fp_character_rig(
    mut commands: Commands,
    player_q: Query<(), With<FirstPersonPlayer>>,
    existing: Query<(), With<FpSegment>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if player_q.is_empty() || !existing.is_empty() {
        return;
    }
    // Matte work clothes, scuffed boots, bare hands.
    let mut cloth = |color: Color, roughness: f32| {
        mats.add(StandardMaterial { base_color: color, perceptual_roughness: roughness, ..default() })
    };
    let jacket = cloth(Color::srgb(0.24, 0.27, 0.20), 0.88);
    let pants = cloth(Color::srgb(0.16, 0.19, 0.24), 0.90);
    let boot = cloth(Color::srgb(0.10, 0.08, 0.06), 0.68);
    let skin = cloth(Color::srgb(0.76, 0.58, 0.46), 0.64);
    let cuff = cloth(Color::srgb(0.28, 0.24, 0.19), 0.86);

    // A capsule lies along Y, so a bone is set by pointing that along it.
    let mut bone = |segment: FpSegment, radius: f32, length: f32, mat: &Handle<StandardMaterial>| {
        let mesh = meshes.add(Capsule3d::new(radius, (length - radius).max(0.01)));
        commands
            .spawn((segment, Mesh3d(mesh), MeshMaterial3d(mat.clone()), NotShadowCaster, Transform::default()))
            .id()
    };
    bone(FpSegment::Torso, 0.17, 0.43, &jacket);
    let mut forearms = Vec::new();
    for left in [true, false] {
        bone(FpSegment::Thigh { left }, 0.075, THIGH_M, &pants);
        bone(FpSegment::Shin { left }, 0.060, SHIN_M, &pants);
        bone(FpSegment::UpperArm { left }, 0.047, UPPER_ARM_M, &jacket);
        forearms.push(bone(FpSegment::Forearm { left }, 0.039, FOREARM_M, &jacket));
    }
    let boot_m = meshes.add(Cuboid::new(0.105, 0.085, 0.24));
    let cuff_m = meshes.add(Cylinder::new(0.043, 0.04));
    for forearm in forearms {
        commands.entity(forearm).with_child((
            Mesh3d(cuff_m.clone()),
            MeshMaterial3d(cuff.clone()),
            NotShadowCaster,
            Transform::from_xyz(0.0, FOREARM_M * 0.5 - 0.03, 0.0),
        ));
    }
    let palm_m = meshes.add(Cuboid::new(0.072, 0.034, 0.090));
    let near_m = meshes.add(Capsule3d::new(0.0095, 0.020));
    let far_m = meshes.add(Capsule3d::new(0.0090, 0.014));
    let thumb_m = meshes.add(Capsule3d::new(0.011, 0.030));
    // A segment from its joint forward along -Z.
    let along = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for left in [true, false] {
        commands.spawn((
            FpSegment::Boot { left },
            Mesh3d(boot_m.clone()),
            MeshMaterial3d(boot.clone()),
            NotShadowCaster,
            Transform::default(),
        ));
        // The thumb is on the inner side: toward +X on the left hand.
        let inner = if left { 1.0 } else { -1.0 };
        commands
            .spawn((FpSegment::Hand { left }, Transform::default(), Visibility::Visible))
            .with_children(|hand| {
                hand.spawn((
                    Mesh3d(palm_m.clone()),
                    MeshMaterial3d(skin.clone()),
                    NotShadowCaster,
                    Transform::from_xyz(0.0, 0.0, -0.045),
                ));
                hand.spawn((
                    Mesh3d(thumb_m.clone()),
                    MeshMaterial3d(skin.clone()),
                    NotShadowCaster,
                    Transform::from_xyz(inner * 0.042, -0.006, -0.050)
                        .with_rotation(Quat::from_euler(EulerRot::XYZ, 0.85, 0.0, -inner * 0.45)),
                ));
                for finger in 0..4u8 {
                    // Finger 0 is next to the thumb.
                    let x = inner * (1.5 - f32::from(finger)) * 0.018;
                    hand.spawn((
                        FpFinger { left, finger, middle: false },
                        Transform::from_xyz(x, 0.0, -0.090),
                        Visibility::Visible,
                    ))
                    .with_children(|knuckle| {
                        knuckle.spawn((
                            Mesh3d(near_m.clone()),
                            MeshMaterial3d(skin.clone()),
                            NotShadowCaster,
                            Transform::from_xyz(0.0, 0.0, -0.016).with_rotation(along),
                        ));
                        knuckle
                            .spawn((
                                FpFinger { left, finger, middle: true },
                                Transform::from_xyz(0.0, 0.0, -0.032),
                                Visibility::Visible,
                            ))
                            .with_child((
                                Mesh3d(far_m.clone()),
                                MeshMaterial3d(skin.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, 0.0, -0.013).with_rotation(along),
                            ));
                    });
                }
            });
    }
}

/// What the rig reads of the world.
#[derive(SystemParam)]
struct RigWorld<'w, 's> {
    sim: Res<'w, EngineSimState>,
    hands: Res<'w, HandsState>,
    cable: Res<'w, HeldCable>,
    registry: Res<'w, BukhankaRegistry>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    items: Query<'w, 's, (&'static PhysicalItem, Option<&'static ToolAnchors>, Option<&'static Collider>)>,
    parts: Query<'w, 's, &'static DetachablePart>,
    spatial: SpatialQuery<'w, 's>,
    sensors: Query<'w, 's, (), With<Sensor>>,
}

impl RigWorld<'_, '_> {
    /// The pose of a part of the van that is on it.
    fn fitted(&self, helper: &TransformHelper, name: &str) -> Option<GlobalTransform> {
        let &e = self.registry.parts_by_name.get(name)?;
        self.parts.get(e).ok().filter(|p| p.installed)?;
        helper.compute_global_transform(e).ok()
    }
}

/// Both wrists and where the rest of the body is, in world space.
struct Body {
    camera: GlobalTransform,
    /// Turns "right, up, back" of the torso into the world.
    facing: Quat,
    shoulders: [Vec3; 2],
}

/// What one hand reaches for. `side` is -1 for the left, +1 for the right.
fn hand_target(
    w: &RigWorld,
    helper: &TransformHelper,
    body: &Body,
    mem: &RigMemory,
    left: bool,
    bob: f32,
) -> HandTarget {
    let side = if left { -1.0 } else { 1.0 };
    let cam_rot = body.camera.rotation();
    let (cam_right, cam_up, cam_fwd) = (cam_rot * Vec3::X, cam_rot * Vec3::Y, cam_rot * Vec3::NEG_Z);
    let shoulder = body.shoulders[usize::from(!left)];
    let driving = w.sim.driving_mode;
    let van = w.registry.root.and_then(|r| helper.compute_global_transform(r).ok());
    // A pose given as the eye sees it.
    let seen = |aim, at: Vec3, rot: Quat, curl| HandTarget {
        aim,
        wrist: body.camera.transform_point(at),
        rot: cam_rot * rot,
        curl,
    };

    // A switch just clicked: the nearer hand goes out to it.
    if let Some((control, _)) = w.hands.touch
        && let Ok(at) = helper.compute_global_transform(control)
    {
        // The window crank on the driver's door is the one thing left of the left shoulder.
        let by_left = van.is_some_and(|van| van.affine().inverse().transform_point3(at.translation()).x > 0.6);
        if by_left == left {
            let dir = (at.translation() - shoulder).normalize_or_zero();
            let rot = hand_rot(dir, body.facing * Vec3::NEG_Y);
            // The tip of the first finger is what arrives.
            let wrist = at.translation() - rot * Vec3::new(0.0, 0.0, -0.14);
            return HandTarget { aim: Aim::Touch(control), wrist, rot, curl: Curl::Button };
        }
    }
    if driving
        && !left
        && mem.gear_s > 0.0
        && let Some(lever) = w.fitted(helper, "Part_Drive_GearLever")
    {
        let fwd = van.map_or(cam_fwd, |van| van.rotation() * Vec3::Z);
        let knob = lever.transform_point(GEAR_KNOB);
        return holding(Aim::Gear, knob, hand_rot(fwd, body.facing * Vec3::NEG_Y), Curl::Knob);
    }

    // Bolts in the left hand: the hand is under them wherever they are drawn.
    if left
        && let Some(bolts) = w.hands.off_hand
        && let Ok(at) = helper.compute_global_transform(bolts)
    {
        let rot = cam_rot * Quat::from_euler(EulerRot::XYZ, -0.10, 0.20, 0.05);
        return holding(Aim::Item(bolts), at.translation(), rot, Curl::Handle);
    }

    // The thing held or dragged: a heavy one takes both hands, a light one the right. At the wheel
    // the left hand stays on it.
    if let Some(held) = w.hands.carried().filter(|_| !(driving && left))
        && let Ok((item, anchors, collider)) = w.items.get(held)
        && let Ok(at) = helper.compute_global_transform(held)
    {
        let heavy = w.hands.dragging == Some(held)
            || item.size == ItemSizeClass::Heavy
            || carry(item.weight_kg) != CarryClass::OneHand;
        let (center, half) = match collider {
            Some(c) => {
                let b = c.aabb(at.translation(), at.rotation(), 0.0);
                ((b.min + b.max) * 0.5, (b.max - b.min) * 0.5)
            }
            None => (at.translation(), Vec3::splat(0.1)),
        };
        if heavy {
            // Palms in on the two sides of it.
            let reach = half.dot(cam_right.abs());
            let grip = center + cam_right * (side * reach);
            let rot = hand_rot(cam_fwd, cam_right * -side);
            return holding(Aim::Item(held), grip, rot, Curl::Handle);
        }
        if !left {
            let Some(grip) = anchors.and_then(|a| a.grip) else {
                // Carried on the open hand from underneath.
                let under = center - Vec3::Y * half.y;
                return holding(Aim::Item(held), under, hand_rot(cam_fwd, Vec3::Y), Curl::Handle);
            };
            let point = at.transform_point(grip.translation);
            let turn = at.rotation() * grip.rotation;
            let handle = matches!(
                item.kind,
                WorkshopKind::Toolbox
                    | WorkshopKind::Jerrycan20L
                    | WorkshopKind::MotorOil5L
                    | WorkshopKind::Coolant5L
                    | WorkshopKind::OilDrainPan
            );
            // The anchor's Y runs through the fist. A handle says where the palm is; a long tool is
            // held with the palm turned in.
            let mut axis = turn * Vec3::Y;
            let want = if handle { turn * Vec3::Z } else { -cam_right * side };
            let palm = (want - axis * want.dot(axis)).try_normalize().unwrap_or(cam_up);
            let mut fingers = palm.cross(axis) * side;
            if fingers.dot(point - shoulder) < 0.0 {
                axis = -axis;
                fingers = palm.cross(axis) * side;
            }
            let curl = if handle { Curl::Handle } else { Curl::Tool };
            return holding(Aim::Item(held), point, hand_rot(fingers, palm), curl);
        }
        let rot = Quat::from_euler(EulerRot::XYZ, -0.35, 0.25, 0.10);
        return seen(Aim::Rest, Vec3::new(-0.32, -0.40, -0.34), rot, Curl::Relaxed);
    }

    if driving
        && let Some(wheel) = w.fitted(helper, "Part_Body_SteeringWheel")
        && let Some(anchor) = w.registry.anchors_by_name.get(if left {
            // `_L` is the one at +X, the driver's left.
            "Anchor_SteeringWheel_Grip_L"
        } else {
            "Anchor_SteeringWheel_Grip_R"
        })
    {
        return on_the_rim(&wheel, anchor.local, w.sim.steer_angle * 4.2, left);
    }
    if !left && w.cable.held.is_some() {
        let rot = Quat::from_euler(EulerRot::XYZ, -0.05, -0.22, 0.0);
        return seen(Aim::Cable, Vec3::new(0.24, -0.24, -0.52), rot, Curl::Knob);
    }
    // Low and ready, swinging with the steps.
    let rot = Quat::from_euler(EulerRot::XYZ, -0.32, -side * 0.22, side * 0.08);
    seen(Aim::Rest, Vec3::new(side * 0.31, -0.38, -0.32 + bob), rot, Curl::Relaxed)
}

/// Where a bone from `a` to `b` lies.
fn between(a: Vec3, b: Vec3) -> Transform {
    let dir = (b - a).try_normalize().unwrap_or(Vec3::Y);
    Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir))
}

#[allow(clippy::type_complexity)]
fn animate_fp_body_and_hands(
    time: Res<Time>,
    w: RigWorld,
    player_q: Query<(Entity, &FirstPersonPlayer, &LinearVelocity)>,
    cam_q: Query<Entity, With<PlayerCamera>>,
    mut space: ParamSet<(
        TransformHelper,
        Query<(&FpSegment, &mut Transform), Without<FpFinger>>,
        Query<(&FpFinger, &mut Transform), Without<FpSegment>>,
    )>,
    mut mem: Local<RigMemory>,
) {
    let dt = time.delta_secs().min(0.05);
    let breath = Vec3::new(
        (time.elapsed_secs() * 0.95).cos() * 0.003,
        (time.elapsed_secs() * 1.9).sin() * 0.0055,
        0.0,
    );
    let Ok((me, player, velocity)) = player_q.single() else {
        return;
    };
    let helper = space.p0();
    let (Ok(camera), Ok(body_at)) = (
        cam_q.single().map_err(|_| ()).and_then(|c| helper.compute_global_transform(c).map_err(|_| ())),
        helper.compute_global_transform(me),
    ) else {
        return;
    };
    let driving = w.sim.driving_mode;
    let walk = (Vec2::new(velocity.0.x, velocity.0.z).length() / 4.2).clamp(0.0, 1.0);
    let van = w.registry.root.and_then(|r| helper.compute_global_transform(r).ok());

    if w.sim.gear != mem.gear {
        mem.gear = w.sim.gear;
        mem.gear_s = GEAR_REACH_S;
    }
    mem.gear_s = (mem.gear_s - dt).max(0.0);
    mem.crouch += (f32::from(u8::from(player.crouching)) - mem.crouch) * (dt * 10.0).min(1.0);
    let braking = driving && (w.keys.pressed(KeyCode::KeyS) || w.keys.pressed(KeyCode::ArrowDown));
    mem.brake += (f32::from(u8::from(braking)) - mem.brake).clamp(-dt / 0.12, dt / 0.12);

    // Poses of the torso, legs and boots: thigh ends, knee and ankle per side.
    let mut legs = [(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY); 2];
    let (torso, facing, mut shoulders);
    match van.filter(|_| driving) {
        // Seated, the body is part of the van: looking round turns the head only.
        Some(van) => {
            let turn = van.rotation() * Quat::from_rotation_y(std::f32::consts::PI);
            let at = |x: f32, y: f32, z: f32| van.transform_point(Vec3::new(x, y, z));
            facing = turn;
            torso = Transform::from_translation(at(0.60, 1.17, 1.02)).with_rotation(turn);
            shoulders = [at(0.79, 1.30, 1.12), at(0.41, 1.30, 1.12)];
            for (leg, left) in legs.iter_mut().zip([true, false]) {
                let hip = at(if left { 0.71 } else { 0.51 }, 1.07, 0.90);
                let pad = |name: &str, on: Vec3| w.fitted(&helper, name).map(|p| p.transform_point(on));
                // The right foot goes from the gas to the brake; the left stands on the clutch
                // while it is down and beside it otherwise.
                let foot = if left {
                    pad("Part_Pedal_Clutch", PEDAL_PAD)
                        .map(|p| at(0.78, 0.82, 1.50).lerp(p + van.rotation() * Vec3::new(0.0, -0.02, -0.14), w.sim.clutch))
                        .unwrap_or_else(|| at(0.78, 0.82, 1.50))
                } else {
                    let rest = at(0.50, 0.82, 1.52);
                    let on = |p: Option<Vec3>| p.map_or(rest, |p| p + van.rotation() * Vec3::new(0.0, -0.02, -0.14));
                    on(pad("Part_Pedal_Gas", GAS_PAD)).lerp(on(pad("Part_Pedal_Brake", PEDAL_PAD)), mem.brake)
                };
                // Knees up and a little out, under the rim and clear of the door and the engine cover.
                let out: f32 = if left { 0.31 } else { -0.485 };
                let pole = Vec3::new(out, (1.0 - out * out).sqrt(), 0.0);
                let (knee, ankle) = two_bone(hip, foot, van.rotation() * pole, THIGH_M, SHIN_M);
                *leg = (hip, knee, ankle, turn * Quat::from_rotation_x(0.5));
            }
        }
        None => {
            let yaw = Quat::from_rotation_y(player.yaw);
            let middle = body_at.translation();
            facing = camera.rotation();
            torso = Transform::from_translation(middle + yaw * Vec3::new(0.0, 0.16 - 0.26 * mem.crouch, 0.11))
                .with_rotation(yaw);
            shoulders = [-1.0, 1.0].map(|s| camera.transform_point(Vec3::new(s * 0.19, -0.22, 0.05)));
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS).with_excluded_entities([me]);
            let solid = |e: Entity| !w.sensors.contains(e);
            for (leg, left) in legs.iter_mut().zip([true, false]) {
                let phase = player.bob_phase + if left { 0.0 } else { std::f32::consts::PI };
                let step = phase.sin() * 0.20 * walk;
                let lift = phase.cos().max(0.0) * 0.08 * walk;
                let x = if left { -0.11 } else { 0.11 };
                let hip = middle + yaw * Vec3::new(x, -HIP_DROP_M - 0.03 * walk, 0.08);
                let over = hip + yaw * Vec3::new(0.0, 0.0, -step);
                // The floor under this boot: a stair, a sill, the bottom of the pit.
                let floor = w
                    .spatial
                    .cast_ray_predicate(over, Dir3::NEG_Y, 1.2, true, &filter, &solid)
                    .map_or_else(
                        || middle.y - if player.crouching { CROUCH_FLOAT_M } else { 0.96 },
                        |hit| over.y - hit.distance,
                    );
                let foot = Vec3::new(over.x, floor + ANKLE_M + lift, over.z);
                let (knee, ankle) = two_bone(hip, foot, yaw * Vec3::NEG_Z, THIGH_M, SHIN_M);
                *leg = (hip, knee, ankle, yaw);
            }
        }
    }

    // The arms.
    let body = Body { camera, facing, shoulders };
    let view = camera.affine().inverse();
    let cam_rot = camera.rotation();
    let mut arms = [(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY, Curl::Relaxed); 2];
    for (i, left) in [true, false].into_iter().enumerate() {
        let side = if left { -1.0 } else { 1.0 };
        let bob = (player.bob_phase + if left { 0.0 } else { std::f32::consts::PI }).sin() * 0.024 * walk;
        let target = hand_target(&w, &helper, &body, &mem, left, bob);
        let (mut at, mut rot) = (view.transform_point3(target.wrist), cam_rot.inverse() * target.rot);
        if target.aim == Aim::Rest {
            at += breath;
        }
        let hand = &mut mem.hands[i];
        if hand.aim != Some(target.aim) {
            (hand.from, hand.blend) = (hand.shown, if hand.aim.is_some() { 0.0 } else { 1.0 });
            hand.aim = Some(target.aim);
        }
        hand.blend = (hand.blend + dt / BLEND_S).min(1.0);
        if hand.blend < 1.0 {
            at = hand.from.0.lerp(at, hand.blend);
            rot = hand.from.1.slerp(rot, hand.blend);
        }
        hand.shown = (at, rot);
        let wrist = camera.transform_point(at);

        let over = (wrist - shoulders[i]).length() - REACH_M;
        if over > 0.0 {
            shoulders[i] += (wrist - shoulders[i]).normalize_or_zero() * over.min(LEAN_M);
        }
        let pole = facing * Vec3::new(side * 0.6, -1.0, 0.3);
        let (elbow, end) = two_bone(shoulders[i], wrist, pole, UPPER_ARM_M, FOREARM_M);
        arms[i] = (shoulders[i], elbow, end, cam_rot * rot, target.curl);
    }

    for (segment, mut tf) in &mut space.p1() {
        let i = |left: bool| usize::from(!left);
        *tf = match *segment {
            FpSegment::Torso => torso.with_scale(Vec3::new(1.1, 1.0, 0.72)),
            FpSegment::Thigh { left } => between(legs[i(left)].0, legs[i(left)].1),
            FpSegment::Shin { left } => between(legs[i(left)].1, legs[i(left)].2),
            // The boot reaches forward of the ankle.
            FpSegment::Boot { left } => {
                let (_, _, ankle, turn) = legs[i(left)];
                Transform::from_translation(ankle + turn * Vec3::new(0.0, 0.0, -0.065)).with_rotation(turn)
            }
            FpSegment::UpperArm { left } => between(arms[i(left)].0, arms[i(left)].1),
            FpSegment::Forearm { left } => between(arms[i(left)].1, arms[i(left)].2),
            FpSegment::Hand { left } => {
                Transform::from_translation(arms[i(left)].2).with_rotation(arms[i(left)].3)
            }
        };
    }
    for (finger, mut tf) in &mut space.p2() {
        let (near, far) = arms[usize::from(!finger.left)].4.joints(finger.finger);
        // Toward the palm, which faces -Y.
        tf.rotation = Quat::from_rotation_x(-if finger.middle { far } else { near });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::assets::VehicleModule;
    use crate::bukhanka::inventory::SimLayer;
    use bevy::asset::AssetPlugin;
    use bevy::time::TimeUpdateStrategy;

    /// A floor at `floor_y` with the mechanic standing on it at x = 10.
    fn standing(floor_y: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
            PlayerCharacterPlugin,
        ))
        .init_asset::<StandardMaterial>()
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<EngineSimState>()
        .init_resource::<HandsState>()
        .init_resource::<HeldCable>()
        .init_resource::<BukhankaRegistry>()
        .init_resource::<ButtonInput<KeyCode>>();
        app.finish();
        app.cleanup();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(20.0, 1.0, 20.0),
            CollisionLayers::new(SimLayer::World, [SimLayer::Player]),
            Transform::from_xyz(10.0, floor_y - 0.5, 0.0),
        ));
        let me = FirstPersonPlayer { yaw: 0.0, pitch: 0.0, crouching: false, bob_phase: 0.0 };
        let player = app
            .world_mut()
            .spawn((me, LinearVelocity::ZERO, Transform::from_xyz(10.0, floor_y + 0.96, 0.0), Visibility::Visible))
            .with_child((PlayerCamera, Transform::from_xyz(0.0, 0.68, 0.0)))
            .id();
        for _ in 0..3 {
            app.update();
        }
        (app, player)
    }

    fn pose(app: &mut App, segment: FpSegment) -> GlobalTransform {
        let mut q = app.world_mut().query::<(&FpSegment, &GlobalTransform)>();
        *q.iter(app.world()).find(|(s, _)| **s == segment).expect("no such segment").1
    }

    /// The lowest corner of a boot.
    fn sole(app: &mut App, left: bool) -> f32 {
        let boot = pose(app, FpSegment::Boot { left });
        (0..8)
            .map(|i| {
                let sign = |bit: u8| if i & bit == 0 { -1.0 } else { 1.0 };
                boot.transform_point(Vec3::new(sign(1) * 0.0525, sign(2) * 0.0425, sign(4) * 0.12)).y
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn the_boots_meet_the_floor_standing_crouched_and_in_the_pit() {
        for floor_y in [0.0, -1.58] {
            let (mut app, player) = standing(floor_y);
            for crouched in [false, true, false] {
                app.world_mut().get_mut::<FirstPersonPlayer>(player).unwrap().crouching = crouched;
                let y = floor_y + if crouched { CROUCH_FLOAT_M } else { 0.96 };
                app.world_mut().get_mut::<Transform>(player).unwrap().translation.y = y;
                for _ in 0..3 {
                    app.update();
                }
                for left in [true, false] {
                    let over = sole(&mut app, left) - floor_y;
                    assert!((-0.01..0.02).contains(&over), "floor {floor_y}, crouched {crouched}: {over}");
                }
            }
        }
    }

    fn part(app: &mut App, name: &str, tf: Transform, parent: Entity) -> Entity {
        let e = app
            .world_mut()
            .spawn((
                DetachablePart {
                    name: name.to_owned(),
                    module: VehicleModule::BodyBukhanka,
                    installed: true,
                    required_bolts: Vec::new(),
                    mass_kg: 2.0,
                    mount_parent: None,
                    mount_local_tf: tf,
                },
                tf,
                Visibility::Visible,
                ChildOf(parent),
            ))
            .id();
        app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert(name.to_owned(), e);
        e
    }

    #[test]
    fn at_the_wheel_the_hands_turn_with_it_and_the_body_stays_put() {
        let (mut app, player) = standing(0.0);
        let root = app
            .world_mut()
            .spawn((Transform::from_xyz(3.0, 0.1, 2.0).with_rotation(Quat::from_rotation_y(0.7)), Visibility::Visible))
            .id();
        let rest = Transform::from_xyz(0.60, 1.278, 1.52).with_rotation(Quat::from_rotation_x(-52.0_f32.to_radians()));
        let wheel = part(&mut app, "Part_Body_SteeringWheel", rest, root);
        let grip = Vec3::new(0.185, 0.028, 0.0862);
        {
            let mut registry = app.world_mut().resource_mut::<BukhankaRegistry>();
            registry.root = Some(root);
            for (name, local) in [("Anchor_SteeringWheel_Grip_L", grip), ("Anchor_SteeringWheel_Grip_R", grip * Vec3::new(-1.0, 1.0, 1.0))] {
                let anchor = crate::bukhanka::assets::VehicleAnchor { entity: wheel, local, vehicle: Vec3::ZERO };
                registry.anchors_by_name.insert(name.to_owned(), anchor);
            }
        }
        app.world_mut().resource_mut::<EngineSimState>().driving_mode = true;
        // Long enough for the hands to have got to the wheel.
        for _ in 0..12 {
            app.update();
        }
        // One frame after the wheel turns, the left hand is already where its spoke went.
        app.world_mut().resource_mut::<EngineSimState>().steer_angle = 0.2;
        app.world_mut().get_mut::<Transform>(wheel).unwrap().rotation = rest.rotation * Quat::from_rotation_y(0.84);
        app.update();
        let want = app.world().get::<GlobalTransform>(wheel).unwrap().transform_point(grip);
        let hand = pose(&mut app, FpSegment::Hand { left: true });
        let got = hand.transform_point(GRIP_IN_HAND);
        assert!(got.distance(want) < 0.01, "{got} {want}");
        // A tool in the right hand leaves the left one on the wheel.
        let spanner = app
            .world_mut()
            .spawn((
                PhysicalItem {
                    label: "Spanner".to_owned(),
                    kind: WorkshopKind::Wrench(13),
                    weight_kg: 0.3,
                    volume_l: 0.2,
                    size: ItemSizeClass::Small,
                    stowed_in: None,
                    hung_on: None,
                },
                Transform::from_xyz(3.0, 1.2, 2.0),
                Visibility::Visible,
            ))
            .id();
        app.world_mut().resource_mut::<HandsState>().main_hand = Some(spanner);
        for _ in 0..12 {
            app.update();
        }
        let got = pose(&mut app, FpSegment::Hand { left: true }).transform_point(GRIP_IN_HAND);
        assert!(got.distance(want) < 0.01, "left hand left the wheel: {got} {want}");
        let right = pose(&mut app, FpSegment::Hand { left: false }).transform_point(GRIP_IN_HAND);
        let held = app.world().get::<Transform>(spanner).unwrap().translation;
        assert!(right.distance(held) < 0.45, "the right hand goes for the tool: {right}");
        // The head turns; the body does not.
        let torso = pose(&mut app, FpSegment::Torso).translation();
        let knee = pose(&mut app, FpSegment::Shin { left: false }).translation();
        app.world_mut().get_mut::<FirstPersonPlayer>(player).unwrap().yaw = 1.3;
        app.update();
        assert_eq!(pose(&mut app, FpSegment::Torso).translation(), torso);
        assert_eq!(pose(&mut app, FpSegment::Shin { left: false }).translation(), knee);
    }

    #[test]
    fn the_seated_legs_stay_clear_of_wheel_door_and_engine_cover() {
        let (mut app, _) = standing(0.0);
        let root = app.world_mut().spawn((Transform::default(), Visibility::Visible)).id();
        // Where the model has them.
        let wheel = Transform::from_xyz(0.60, 1.278, 1.52).with_rotation(Quat::from_xyzw(-0.4383711, 0.0, 0.0, 0.89879414));
        part(&mut app, "Part_Body_SteeringWheel", wheel, root);
        for (name, x) in [("Part_Pedal_Clutch", 0.74), ("Part_Pedal_Brake", 0.62), ("Part_Pedal_Gas", 0.50)] {
            part(&mut app, name, Transform::from_xyz(x, 1.03, 1.78), root);
        }
        app.world_mut().resource_mut::<BukhankaRegistry>().root = Some(root);
        app.world_mut().resource_mut::<EngineSimState>().driving_mode = true;
        let into_wheel = wheel.to_matrix().inverse();
        for (clutch, brake) in [(0.0, false), (1.0, false), (0.0, true), (1.0, true)] {
            app.world_mut().resource_mut::<EngineSimState>().clutch = clutch;
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if brake {
                keys.press(KeyCode::KeyS);
            }
            for _ in 0..20 {
                app.update();
            }
            for left in [true, false] {
                for (segment, length, thick) in
                    [(FpSegment::Thigh { left }, THIGH_M, 0.075), (FpSegment::Shin { left }, SHIN_M, 0.060)]
                {
                    let bone = pose(&mut app, segment);
                    for step in 0..=40 {
                        let at = bone.transform_point(Vec3::Y * length * (step as f32 / 40.0 - 0.5));
                        let local = into_wheel.transform_point3(at);
                        // The rim's tube ends 0.214 from the hub; the spokes are inside it.
                        let over = local.y.abs() < thick * 0.8 && Vec2::new(local.x, local.z).length() < 0.214 + thick * 0.8;
                        assert!(!over, "clutch {clutch}, brake {brake}: {segment:?} is in the wheel at {local}");
                        // Inside the door's skin, and outside the engine cover.
                        let room = if left { 0.935 - (at.x + thick * 0.8) } else { at.x - thick * 0.8 - 0.30 };
                        assert!(room > 0.0, "clutch {clutch}, brake {brake}: {segment:?} sticks out at {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_limb_reaches_what_it_can_and_points_at_what_it_cannot() {
        let root = Vec3::new(0.2, 1.3, -0.4);
        for target in [Vec3::new(0.4, 1.1, -0.1), Vec3::new(0.2, 1.3, 2.0), root, root + Vec3::X * 0.02] {
            let (mid, end) = two_bone(root, target, Vec3::NEG_Y, UPPER_ARM_M, FOREARM_M);
            assert!(mid.is_finite() && end.is_finite());
            assert!((mid.distance(root) - UPPER_ARM_M).abs() < 1e-4, "{target}");
            assert!((end.distance(mid) - FOREARM_M).abs() < 1e-4, "{target}");
            let d = target.distance(root);
            if (0.03..0.569).contains(&d) {
                assert!(end.distance(target) < 1e-4, "{target}: {end}");
            } else if d > 0.57 {
                assert!((end - root).normalize().dot((target - root).normalize()) > 0.999);
            }
        }
        // It bends toward the pole.
        let (mid, _) = two_bone(Vec3::ZERO, Vec3::X * 0.4, Vec3::NEG_Y, UPPER_ARM_M, FOREARM_M);
        assert!(mid.y < -0.1, "{mid}");
    }

    #[test]
    fn a_hand_faces_where_it_is_told() {
        for (fingers, palm) in [(Vec3::NEG_Z, Vec3::NEG_Y), (Vec3::Z, Vec3::X), (Vec3::Y, Vec3::Z)] {
            let rot = hand_rot(fingers, palm);
            assert!((rot * Vec3::NEG_Z).abs_diff_eq(fingers, 1e-5), "{fingers} {palm}");
            assert!((rot * Vec3::NEG_Y).abs_diff_eq(palm, 1e-5), "{fingers} {palm}");
        }
    }

    #[test]
    fn hands_stay_on_the_rim_through_full_lock_without_crossing() {
        // The wheel as the model has it: hub over the column, leaning back toward the driver.
        let rest = Transform::from_xyz(0.60, 1.278, 1.52).with_rotation(Quat::from_rotation_x(-52.0_f32.to_radians()));
        let anchors = [Vec3::new(0.185, 0.028, 0.0862), Vec3::new(-0.185, 0.028, 0.0862)];
        for step in -6..=6 {
            let turned = step as f32 * 0.1 * 4.2;
            let wheel = GlobalTransform::from(rest.with_rotation(rest.rotation * Quat::from_rotation_y(turned)));
            let [l, r] = [(anchors[0], true), (anchors[1], false)].map(|(anchor, left)| {
                let t = on_the_rim(&wheel, anchor, turned, left);
                let grip = t.wrist + t.rot * GRIP_IN_HAND;
                // On the rim: as far from the hub as the anchor, and in its plane.
                let local = wheel.affine().inverse().transform_point3(grip);
                assert!((Vec2::new(local.x, local.z).length() - 0.204).abs() < 0.002, "{turned}: {local}");
                assert!((local.y - 0.028).abs() < 0.002, "{turned}: {local}");
                let shoulder = Vec3::new(if left { 0.79 } else { 0.41 }, 1.30, 1.12);
                assert!(t.wrist.distance(shoulder) < REACH_M + LEAN_M, "{turned}: {}", t.wrist.distance(shoulder));
                grip
            });
            // The left hand stays the one on the driver's left, or above at the worst.
            assert!(l.x > r.x - 0.02, "crossed at {turned}: {l} {r}");
        }
    }
}
