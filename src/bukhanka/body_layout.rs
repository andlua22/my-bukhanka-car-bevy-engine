//! Design positions of the 1:1 UAZ-452 body and the player collision built from them.
//!
//! The numbers are written in **Blender axes** (front = -Y, up = +Z, driver = +X), the same way
//! `scripts/blender/uaz_contours.py` and `PLAN.md` state them, and go through [`blender`] once.
//! Game code reads the `Anchor_*` empties exported with the body first; these are the fallbacks
//! for a GLB that has no anchors.

use avian3d::collision::collider::contact_query;
use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart, HingePart};
use super::inventory::SimLayer;
use super::player::FirstPersonPlayer;

/// Blender `(x, y, z)` to Bevy `(x, z, -y)`.
pub const fn blender(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, -y)
}

// Outer door handles. FL, CargoR and RearL are on the -X (passenger) side.
pub const HANDLE_FL: Vec3 = blender(-0.985, -0.97, 1.203);
pub const HANDLE_FR: Vec3 = blender(0.985, -0.97, 1.203);
pub const HANDLE_CARGO_R: Vec3 = blender(-0.985, 0.45, 1.203);
pub const HANDLE_REAR_L: Vec3 = blender(-0.08, 2.07, 1.2);
pub const HANDLE_REAR_R: Vec3 = blender(0.08, 2.07, 1.2);

// Headlight lenses. `_L` is on +X, the driver side.
pub const HEADLIGHT_L: Vec3 = blender(0.565, -2.064, 1.020);
pub const HEADLIGHT_R: Vec3 = blender(-0.565, -2.064, 1.020);

/// Tail lamp glow points, just behind the lenses.
pub const TAIL_LAMPS: [Vec3; 2] = [blender(0.845, 2.07, 0.945), blender(-0.845, 2.07, 0.945)];

/// Fuel filler flaps. The -X one sits on the pillar ahead of the cargo door.
pub const FUEL_FILLER_LEFT: Vec3 = blender(-0.95, -0.560, 0.905);
pub const FUEL_FILLER_RIGHT: Vec3 = blender(0.95, 0.047, 0.905);

pub const BUMPER_FRONT: Vec3 = blender(0.0, -2.145, 0.655);
pub const BUMPER_REAR: Vec3 = blender(0.0, 2.150, 0.589);

// Door leaf centres: cab y -1.80..-.833, cargo y -.345...59, rear leaves |x| 0...722.
pub const DOOR_FL: Vec3 = blender(-0.93, -1.316, 1.184);
pub const DOOR_FR: Vec3 = blender(0.93, -1.316, 1.184);
pub const CARGO_DOOR_R: Vec3 = blender(-0.94, 0.1225, 1.160);
pub const REAR_DOOR_L: Vec3 = blender(-0.361, 2.07, 1.280);
pub const REAR_DOOR_R: Vec3 = blender(0.361, 2.07, 1.280);

/// Cab doorway on both sides, as Bevy Z (rear edge, front edge).
pub const CAB_DOORWAY_Z: (f32, f32) = (0.833, 1.800);
/// Cargo doorway on the -X side, as Bevy Z (rear edge, front edge).
pub const CARGO_DOORWAY_Z: (f32, f32) = (-0.590, 0.345);
/// Top of the cab and cargo floor.
pub const FLOOR_Y: f32 = 0.73;

/// Low wall behind the front seats, as `(min, max)`: Blender y -0.655..-0.640, z .737..1.30, from
/// wall to wall. The player cannot step over it from the cargo floor.
const PARTITION: (Vec3, Vec3) = (blender(-0.86, -0.640, 0.737), blender(0.86, -0.655, 1.30));

/// Opening in the panel of the partition around the battery, as `(min x, max x, top y)` from the
/// floor up. The engine tunnel cover fills its own cut-out, so that one hides like the panel.
const BATTERY_NOTCH: (f32, f32, f32) = (0.428, 0.732, 1.008);

/// Distance along the unit `dir` at which a look from inside the cargo bay meets the panel of the
/// partition. All in vehicle space. `None` for an eye anywhere else, so that looking from the cab,
/// from outside and from under the van stays as it is.
pub fn partition_in_view(eye: Vec3, dir: Vec3) -> Option<f32> {
    let (lo, hi) = PARTITION;
    let in_cargo_bay = eye.x.abs() < OUTSIDE_X && eye.y > FLOOR_Y && eye.z > OUTSIDE_REAR_Z && eye.z < lo.z;
    if !in_cargo_bay || dir.z <= 0.0 {
        return None;
    }
    let distance = ((lo.z + hi.z) * 0.5 - eye.z) / dir.z;
    let at = eye + dir * distance;
    let in_panel = at.x >= lo.x && at.x <= hi.x && at.y >= lo.y && at.y <= hi.y;
    let (x0, x1, top) = BATTERY_NOTCH;
    let through_notch = at.x > x0 && at.x < x1 && at.y < top;
    (in_panel && !through_notch).then_some(distance)
}

/// Vehicle-space spindle axis of a wiper. The glass is bowed, so each side has its own axis:
/// measured on the model, the blade then stays 1 to 12 mm off the glass over the whole stroke
/// (`glb_contract_tests::the_wipers_stay_on_the_glass`).
pub fn wiper_axis(plus_x: bool) -> Vec3 {
    Vec3::new(if plus_x { 0.22 } else { -0.22 }, 0.31, 0.925).normalize()
}

/// How far a wiper swings from parked, radians.
pub const WIPER_SWEEP: f32 = 1.40;

/// Sign of the angle that lifts the parked, inward-pointing blade up the glass.
pub fn wiper_sign(plus_x: bool) -> f32 {
    if plus_x { -1.0 } else { 1.0 }
}

/// Whether a body standing here, in the van's own frame, is inside it.
pub fn inside_van(body: Vec3) -> bool {
    body.x.abs() < 0.92 && body.z.abs() < 2.06 && body.y > 0.95 && body.y < 2.25
}

/// The camera is outside a closed body beyond these planes (vehicle space).
pub const OUTSIDE_X: f32 = 1.02;
/// Just behind the base of the windscreen, further forward than anyone can stand in the cab.
pub const OUTSIDE_FRONT_Z: f32 = 1.92;
pub const OUTSIDE_REAR_Z: f32 = -2.02;

/// Axis-aligned box as `(min, max)` in vehicle space.
type Box3 = (Vec3, Vec3);

/// Box on one side of the van: `s` is the sign of X, `x0..x1` is |x|.
fn side_box(s: f32, (x0, x1): (f32, f32), (y0, y1): (f32, f32), (z0, z1): (f32, f32)) -> Box3 {
    let (a, b) = (s * x0, s * x1);
    (Vec3::new(a.min(b), y0, z0), Vec3::new(a.max(b), y1, z1))
}

fn compound(boxes: &[Box3]) -> Collider {
    let part = |&(lo, hi): &Box3| {
        let size = hi - lo;
        ((lo + hi) * 0.5, Quat::IDENTITY, Collider::cuboid(size.x, size.y, size.z))
    };
    Collider::compound(boxes.iter().map(part).collect())
}

/// The hollow cab and cargo collider of the chassis. All five doorways are open in it: what a
/// player meets there depends on the door and is added by [`doorways`].
fn chassis_boxes() -> Vec<Box3> {
    let v = Vec3::new;
    let (cab_rear, _) = CAB_DOORWAY_Z;
    let (cargo_rear, cargo_front) = CARGO_DOORWAY_Z;
    // Step trays: |x| .66-.826, y -1.790..-1.645, floor z .58, open towards the doorway.
    let (tray_rear, tray_front, tray_x) = (1.645, 1.790, 0.66);
    let wall = (0.86, 0.96);
    let mut b = vec![
        // Floor pan, with a notch in each front corner for the step tray.
        (v(-0.89, 0.55, -2.05), v(0.89, FLOOR_Y, tray_rear)),
        (v(-tray_x, 0.55, tray_rear), v(tray_x, FLOOR_Y, 2.05)),
        // Nose up to the blueprint front at y -2.10.
        (v(-0.88, FLOOR_Y, 1.86), v(0.88, 1.77, 2.10)),
        // +X wall behind the driver's doorway.
        side_box(1.0, wall, (FLOOR_Y, 1.91), (-2.04, cab_rear - 0.03)),
        // -X wall behind the cargo doorway, then the pillar between it and the cab doorway.
        side_box(-1.0, wall, (FLOOR_Y, 1.91), (-2.04, cargo_rear - 0.03)),
        side_box(-1.0, wall, (FLOOR_Y, 1.91), (cargo_front + 0.03, cab_rear - 0.03)),
    ];
    for s in [-1.0, 1.0] {
        b.push(side_box(s, (tray_x, 0.89), (0.55, FLOOR_Y), (tray_front, 2.05)));
        b.push(side_box(s, (tray_x, 0.90), (0.50, 0.58), (tray_rear, tray_front)));
        // Rear corner posts beside the barn doors.
        b.push(side_box(s, (0.75, 0.96), (FLOOR_Y, 1.91), (-2.10, -2.04)));
    }
    b
}

pub fn chassis_collider() -> Collider {
    compound(&chassis_boxes())
}

/// The chassis collider with the body up on the hoist: its boxes `lift` higher, and a slab left
/// where the frame is. One flat list, as a compound cannot hold another.
pub fn raised_chassis_collider(lift: f32) -> Collider {
    let up = Vec3::Y * lift;
    let mut boxes: Vec<Box3> = chassis_boxes().into_iter().map(|(lo, hi)| (lo + up, hi + up)).collect();
    boxes.push((Vec3::new(-0.45, 0.50, -2.0), Vec3::new(0.45, 0.60, 2.0)));
    compound(&boxes)
}

/// Player-only collider in a doorway. It never touches the ground, tools or the interaction ray.
#[derive(Component, Debug, Clone, Copy)]
pub struct DoorwayCollider {
    pub door: &'static str,
    /// Steps up to the floor while the door is open, or the closed leaf itself.
    pub when_open: bool,
}

/// Tops of the ledges that lead up to the floor. The capsule floats 0.235 m above what it stands
/// on, so anything higher in one go is a wall to it. The third ledge matches the real step tray,
/// the last one caps the edge of the floor pan.
const LEDGE_TOPS: [f32; 4] = [0.20, 0.40, 0.58, FLOOR_Y];

/// `(door part, steps, closed leaf)` of the five doorways.
fn doorways() -> [(&'static str, [Box3; 4], Box3); 5] {
    let y = |top: f32| (top - 0.08, top);
    let side = |s: f32, z: (f32, f32)| {
        let edges = [1.01, 0.95, 0.92, 0.90];
        let steps = std::array::from_fn(|i| side_box(s, (0.70, edges[i]), y(LEDGE_TOPS[i]), z));
        (steps, side_box(s, (0.86, 0.96), (0.50, 1.91), z))
    };
    let rear = |s: f32| {
        let edges = [-2.17, -2.11, -2.08, -2.06];
        let steps = std::array::from_fn(|i| side_box(s, (0.0, 0.722), y(LEDGE_TOPS[i]), (edges[i], -1.90)));
        (steps, side_box(s, (0.0, 0.75), (0.70, 1.91), (-2.10, -2.04)))
    };
    [
        ("Part_Body_Door_FL", side(-1.0, CAB_DOORWAY_Z)),
        ("Part_Body_Door_FR", side(1.0, CAB_DOORWAY_Z)),
        ("Part_Body_CargoDoor_R", side(-1.0, CARGO_DOORWAY_Z)),
        ("Part_Body_RearDoor_L", rear(-1.0)),
        ("Part_Body_RearDoor_R", rear(1.0)),
    ]
    .map(|(door, (steps, leaf))| (door, steps, leaf))
}

/// Bundles to spawn as children of the vehicle root. They weigh nothing, so mass and centre of
/// mass stay as the root sets them.
pub fn doorway_colliders() -> impl Iterator<Item = impl Bundle> {
    doorways().into_iter().flat_map(|(door, steps, leaf)| {
        [(true, compound(&steps)), (false, compound(&[leaf]))].map(|(when_open, collider)| {
            (
                Name::new(format!("Doorway_{door}_{}", if when_open { "Steps" } else { "Leaf" })),
                DoorwayCollider { door, when_open },
                collider,
                ColliderDensity(0.0),
                // Tnua moves the player, so friction here would only hold the capsule on an edge.
                Friction::new(0.0).with_combine_rule(CoefficientCombine::Min),
                CollisionLayers::new(SimLayer::Doorway, [SimLayer::Player]),
                ColliderDisabled,
                Transform::IDENTITY,
            )
        })
    })
}

/// The partition behind the front seats, for the player only. Spawn it as a child of the vehicle
/// root. Like the doorway colliders it weighs nothing and the crosshair ray ignores it.
pub fn partition_collider() -> impl Bundle {
    (
        Name::new("Partition_Player"),
        compound(&[PARTITION]),
        ColliderDensity(0.0),
        Friction::new(0.0).with_combine_rule(CoefficientCombine::Min),
        CollisionLayers::new(SimLayer::Doorway, [SimLayer::Player]),
        Transform::IDENTITY,
    )
}

/// Switches each doorway between its steps and its leaf as the door opens, closes or comes off.
/// A leaf that closes on the player waits until they are clear of it, with the steps still there:
/// a collider that appears around the capsule would throw it up.
pub fn sync_doorway_colliders(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    doors_q: Query<(&DetachablePart, &HingePart)>,
    colliders_q: Query<(Entity, &DoorwayCollider, &Collider, &GlobalTransform, Has<ColliderDisabled>)>,
    player_q: Query<(&Collider, &GlobalTransform), (With<FirstPersonPlayer>, Without<ColliderDisabled>)>,
) {
    let hits_player = |leaf: &Collider, at: &GlobalTransform| {
        player_q.iter().any(|(body, player)| {
            let (at, player) = (at.compute_transform(), player.compute_transform());
            contact_query::intersection_test(
                leaf,
                at.translation,
                at.rotation,
                body,
                player.translation,
                player.rotation,
            )
            .unwrap_or(false)
        })
    };
    let waiting: Vec<&str> = colliders_q
        .iter()
        .filter(|(_, d, leaf, at, disabled)| !d.when_open && *disabled && hits_player(leaf, at))
        .map(|(_, d, ..)| d.door)
        .collect();
    for (ent, doorway, _, _, disabled) in &colliders_q {
        let Some(&door) = registry.parts_by_name.get(doorway.door) else {
            continue;
        };
        let open = doors_q
            .get(door)
            .map_or(true, |(part, hinge)| !part.installed || hinge.progress > 0.5)
            || waiting.contains(&doorway.door);
        let enable = open == doorway.when_open;
        if enable && disabled {
            commands.entity(ent).remove::<ColliderDisabled>();
        } else if !enable && !disabled {
            commands.entity(ent).insert(ColliderDisabled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::assets::{HingeKind, VehicleModule};
    use crate::bukhanka::player::{FirstPersonPlayer, PlayerControlScheme, player_body, player_walk_config};
    use bevy::time::TimeUpdateStrategy;
    use bevy_tnua::builtins::TnuaBuiltinWalk;
    use bevy_tnua::prelude::*;
    use bevy_tnua_avian3d::TnuaAvian3dPlugin;

    /// The parked van with at most one door open and the real player body at `from`.
    fn van_and_player(open_door: Option<&str>, from: Vec3) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
            TnuaControllerPlugin::<PlayerControlScheme>::new(FixedUpdate),
            TnuaAvian3dPlugin::new(FixedUpdate),
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<BukhankaRegistry>()
        .add_systems(Update, sync_doorway_colliders);
        app.finish();
        app.cleanup();
        let config = app
            .world_mut()
            .resource_mut::<Assets<_>>()
            .add(player_walk_config());
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 1.0, 40.0),
            CollisionLayers::new(SimLayer::World, [SimLayer::Player]),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        let root = world
            .spawn((
                RigidBody::Static,
                chassis_collider(),
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                Transform::from_xyz(0.0, 0.02, 0.0),
            ))
            .id();
        for collider in doorway_colliders() {
            world.spawn((collider, ChildOf(root)));
        }
        world.spawn((partition_collider(), ChildOf(root)));
        for (door, ..) in doorways() {
            let part = DetachablePart {
                name: door.to_owned(),
                module: VehicleModule::BodyBukhanka,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg: 22.0,
                mount_parent: None,
                mount_local_tf: Transform::IDENTITY,
            };
            let hinge = HingePart {
                kind: HingeKind::DoorFL,
                axis: Vec3::Y,
                closed_rotation: Quat::IDENTITY,
                open_angle_rad: 1.2,
                progress: if open_door == Some(door) { 1.0 } else { 0.0 },
                is_open: open_door == Some(door),
            };
            let ent = world.spawn((part, hinge)).id();
            world
                .resource_mut::<BukhankaRegistry>()
                .parts_by_name
                .insert(door.to_owned(), ent);
        }
        let me = FirstPersonPlayer { yaw: 0.0, pitch: 0.0, crouching: false, bob_phase: 0.0 };
        let player = world.spawn((player_body(config, from), me)).id();
        (app, player)
    }

    /// Holds a walking direction for some steps. Returns the last position and the highest Y.
    fn steps(app: &mut App, player: Entity, desired_motion: Vec3, n: usize) -> (Vec3, f32) {
        let (mut at, mut top) = (Vec3::ZERO, f32::MIN);
        for _ in 0..n {
            let mut c = app
                .world_mut()
                .get_mut::<TnuaController<PlayerControlScheme>>(player)
                .unwrap();
            c.initiate_action_feeding();
            c.basis = TnuaBuiltinWalk { desired_motion, desired_forward: None };
            app.update();
            at = app.world().get::<Transform>(player).unwrap().translation;
            top = top.max(at.y);
        }
        (at, top)
    }

    /// Walks the real player body in a straight line at the parked van, without jumping, and
    /// returns where it ends. `speed` 1.0 is the normal pace, 0.54 is crouched.
    fn walk(open_door: Option<&str>, from: Vec3, dir: Vec3, speed: f32) -> Vec3 {
        let (mut app, player) = van_and_player(open_door, from);
        // Half a second to settle, then two seconds of holding the key.
        steps(&mut app, player, Vec3::ZERO, 31);
        steps(&mut app, player, dir * speed, 119).0
    }

    #[test]
    fn crouching_shrinks_the_body_and_a_low_roof_keeps_it_down() {
        use crate::bukhanka::engine_sim::EngineSimState;
        use crate::bukhanka::inventory::HandsState;
        use crate::bukhanka::player::{LookCaptureState, update_player_controls};
        let (mut app, player) = van_and_player(None, Vec3::new(10.0, 1.0, 0.0));
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<LookCaptureState>()
            .init_resource::<HandsState>()
            .init_resource::<EngineSimState>()
            .add_systems(Update, update_player_controls.in_set(TnuaUserControlsSystems));
        // Runs a second and returns the height of the capsule, its middle and the lowest it went.
        let second = |app: &mut App, crouch: bool| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            if crouch { keys.press(KeyCode::KeyC) } else { keys.release(KeyCode::KeyC) }
            let mut lowest = f32::MAX;
            for _ in 0..90 {
                app.update();
                lowest = lowest.min(app.world().get::<Transform>(player).unwrap().translation.y);
            }
            let collider = app.world().get::<Collider>(player).unwrap();
            let size = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0).size().y;
            (size, app.world().get::<Transform>(player).unwrap().translation.y, lowest)
        };
        let near = |(size, y, lowest): (f32, f32, f32), height: f32, middle: f32| {
            assert!((size - height).abs() < 0.01 && (y - middle).abs() < 0.04, "{size} {y}");
            assert!(lowest > CROUCH_LOWEST, "dipped to {lowest}");
        };
        const CROUCH_LOWEST: f32 = 0.66;
        near(second(&mut app, false), 1.45, 0.96);
        near(second(&mut app, true), 0.96, 0.715);
        near(second(&mut app, false), 1.45, 0.96);
        second(&mut app, true);
        // A roof 1.35 m over the floor: room to crouch, none to stand.
        let roof = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(4.0, 0.2, 4.0),
                CollisionLayers::new(SimLayer::World, [SimLayer::Player]),
                Transform::from_xyz(10.0, 1.45, 0.0),
            ))
            .id();
        near(second(&mut app, false), 0.96, 0.715);
        app.world_mut().despawn(roof);
        near(second(&mut app, false), 1.45, 0.96);
    }

    /// A door that closes on a player in the doorway must not throw them up. The leaf becomes solid
    /// once they have stepped clear of it.
    #[test]
    fn a_closing_door_leaves_the_player_on_the_sill() {
        let mid = |(a, b): (f32, f32)| (a + b) * 0.5;
        let (cab, cargo) = (mid(CAB_DOORWAY_Z), mid(CARGO_DOORWAY_Z));
        let mut bad = Vec::new();
        for (door, out) in [
            ("Part_Body_Door_FL", Vec3::NEG_X),
            ("Part_Body_Door_FR", Vec3::X),
            ("Part_Body_CargoDoor_R", Vec3::NEG_X),
            ("Part_Body_RearDoor_L", Vec3::NEG_Z),
            ("Part_Body_RearDoor_R", Vec3::NEG_Z),
        ] {
            for d in [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3] {
                let at = match door {
                    "Part_Body_CargoDoor_R" => out * d + Vec3::Z * cargo,
                    "Part_Body_RearDoor_L" => out * (d + 1.17) - Vec3::X * 0.36,
                    "Part_Body_RearDoor_R" => out * (d + 1.17) + Vec3::X * 0.36,
                    _ => out * d + Vec3::Z * cab,
                };
                let (mut app, player) = van_and_player(Some(door), at + Vec3::Y * 1.70);
                let (stood, _) = steps(&mut app, player, Vec3::ZERO, 60);
                for (part, mut hinge) in app.world_mut().query::<(&DetachablePart, &mut HingePart)>().iter_mut(app.world_mut()) {
                    if part.name == door {
                        (hinge.is_open, hinge.progress) = (false, 0.0);
                    }
                }
                let (after, top) = steps(&mut app, player, Vec3::ZERO, 120);
                // Out of the van and back against the door, which has to be solid by then.
                steps(&mut app, player, out, 90);
                let (back, _) = steps(&mut app, player, -out, 120);
                let shut_out = back.dot(out) > if out.x == 0.0 { 2.3 } else { 1.2 } && back.y < 1.0;
                let lift = top - stood.y;
                println!("{door} d {d:.1}: stood {stood:.2}, lift {lift:.3}, closed {after:.2}, back {back:.2}");
                let inside = d < 0.6;
                if lift > 0.05 || (!inside && !shut_out) {
                    bad.push(format!("{door} at {stood}: lifted {lift:.3} m, walked back to {back}"));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn player_walks_in_through_every_open_doorway() {
        let mid = |(a, b): (f32, f32)| (a + b) * 0.5;
        let (cab, cargo) = (mid(CAB_DOORWAY_Z), mid(CARGO_DOORWAY_Z));
        for (door, from, dir) in [
            ("Part_Body_Door_FL", Vec3::new(-2.1, 1.0, cab), Vec3::X),
            ("Part_Body_Door_FR", Vec3::new(2.1, 1.0, cab), Vec3::NEG_X),
            ("Part_Body_CargoDoor_R", Vec3::new(-2.1, 1.0, cargo), Vec3::X),
            // Close to the jambs: the opening is the full width of the new cargo door.
            ("Part_Body_CargoDoor_R", Vec3::new(-2.1, 1.0, CARGO_DOORWAY_Z.0 + 0.32), Vec3::X),
            ("Part_Body_CargoDoor_R", Vec3::new(-2.1, 1.0, CARGO_DOORWAY_Z.1 - 0.32), Vec3::X),
            ("Part_Body_RearDoor_L", Vec3::new(-0.36, 1.0, -3.2), Vec3::Z),
            ("Part_Body_RearDoor_R", Vec3::new(0.36, 1.0, -3.2), Vec3::Z),
        ] {
            for speed in [0.54, 1.0, 1.5] {
                let p = walk(Some(door), from, dir, speed);
                println!("{door} open, speed {speed}: ends at {p}");
                assert!(
                    p.x.abs() < 0.70 && p.z > -1.80,
                    "{door}: walking at {speed} from {from} stopped outside at {p}"
                );
                assert!(p.y > FLOOR_Y + 0.8, "{door}: not standing on the floor, {p}");
            }
        }
    }

    #[test]
    fn walls_nose_and_closed_doors_stop_the_player() {
        for z in [-1.4, -0.3, 0.3, 1.3] {
            for s in [-1.0, 1.0] {
                let p = walk(None, Vec3::new(2.1 * s, 1.0, z), Vec3::X * -s, 1.0);
                assert!(p.x * s > 1.2, "walked through the side at z {z}: {p}");
                assert!(p.y < 1.0, "climbed the closed side at z {z}: {p}");
            }
        }
        for x in [-0.36, 0.0, 0.36] {
            let p = walk(None, Vec3::new(x, 1.0, -3.2), Vec3::Z, 1.0);
            assert!(p.z < -2.3, "walked through the closed rear doors: {p}");
        }
        let p = walk(None, Vec3::new(0.0, 1.0, 3.2), Vec3::NEG_Z, 1.0);
        assert!(p.z > 2.35, "walked through the nose: {p}");
    }

    #[test]
    fn the_partition_keeps_the_cargo_bay_from_the_cab() {
        assert!(PARTITION.0.abs_diff_eq(Vec3::new(-0.86, 0.737, 0.640), 1e-6), "{PARTITION:?}");
        assert!(PARTITION.1.abs_diff_eq(Vec3::new(0.86, 1.30, 0.655), 1e-6), "{PARTITION:?}");
        // Forward from the cargo doorway and back from the cab, on both sides of the engine cover.
        for x in [-0.45, 0.45] {
            for (from, dir) in [(-0.4, Vec3::Z), (1.3, Vec3::NEG_Z)] {
                let p = walk(None, Vec3::new(x, 1.75, from), dir, 1.0);
                assert!((p.z > 0.655) == (from > 0.655), "crossed the partition from z {from} to {p}");
                assert!((p.z - 0.6475).abs() < 0.45, "never reached the partition: {p}");
            }
        }
    }

    #[test]
    fn the_partition_hides_the_cab_only_from_the_cargo_bay() {
        let meets = |eye: Vec3, at: Vec3| partition_in_view(eye, (at - eye).normalize()).is_some();
        let eye = Vec3::new(0.1, 1.6, -0.3);
        // The foot of the cab seats and a doghouse latch are behind the panel.
        assert!(meets(eye, Vec3::new(0.6, 0.8, 1.2)));
        assert!(meets(eye, Vec3::new(0.31, 0.75, 0.82)));
        // So is what lies beyond the engine tunnel cover.
        assert!(meets(Vec3::new(0.0, 1.2, 0.3), Vec3::new(0.0, 0.5, 1.0)));
        assert!(meets(Vec3::new(-0.3, 1.85, -0.4), Vec3::new(0.22, 0.9, 0.65)));
        // Over the top, through the battery notch and away from the cab the view is free.
        assert!(!meets(eye, Vec3::new(0.6, 1.5, 1.2)));
        assert!(!meets(Vec3::new(0.58, 1.1, 0.3), Vec3::new(0.58, 0.9, 1.0)));
        assert!(!meets(eye, Vec3::new(0.0, 1.0, -1.5)));
        // Nor is anything changed for an eye in the cab, outside the van or under it.
        for eye in [Vec3::new(0.6, 1.6, 1.05), Vec3::new(1.5, 1.6, 0.3), Vec3::new(0.3, 1.6, -2.6), Vec3::new(0.3, 0.3, 0.2)] {
            assert!(!meets(eye, Vec3::new(0.0, 1.0, 1.0)), "{eye}");
        }
    }

    #[test]
    fn chassis_leaves_the_doorways_free() {
        // Air from just above the floor to the roof, across the depth of the wall.
        for (z, s) in [(CAB_DOORWAY_Z, -1.0), (CAB_DOORWAY_Z, 1.0), (CARGO_DOORWAY_Z, -1.0)] {
            let (lo, hi) = side_box(s, (0.5, 1.1), (FLOOR_Y + 0.01, 1.9), z);
            for (a, b) in chassis_boxes() {
                assert!(
                    a.cmpge(hi).any() || b.cmple(lo).any(),
                    "box {a}..{b} stands in the doorway {lo}..{hi}"
                );
            }
        }
    }

    /// The root sets mass, centre of mass and inertia itself; no collider may change them.
    #[test]
    fn doorway_colliders_weigh_nothing() {
        let mass = |doorways: bool| {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                TransformPlugin,
                AssetPlugin::default(),
                bevy::mesh::MeshPlugin,
                PhysicsPlugins::default(),
            ));
            app.finish();
            app.cleanup();
            let world = app.world_mut();
            let com = CenterOfMass(Vec3::new(0.0, 0.88, 0.14));
            let inertia = AngularInertia::new(Vec3::new(2600.0, 3200.0, 1150.0));
            let root = world
                .spawn((RigidBody::Dynamic, chassis_collider(), Mass(1880.0), com, inertia))
                .id();
            if doorways {
                world.spawn((partition_collider(), ChildOf(root)));
                for collider in doorway_colliders() {
                    let child = world.spawn((collider, ChildOf(root))).id();
                    world.entity_mut(child).remove::<ColliderDisabled>();
                }
            }
            app.update();
            app.update();
            let e = app.world().entity(root);
            let com = e.get::<ComputedCenterOfMass>().unwrap().0;
            (e.get::<ComputedMass>().unwrap().value(), com)
        };
        let (m, com) = mass(true);
        assert_eq!((m, com), mass(false));
        assert!((m - 1880.0).abs() < 0.01 && com.abs_diff_eq(Vec3::new(0.0, 0.88, 0.14), 1e-4), "{m} {com}");
    }

    #[test]
    fn wipers_sweep_up_over_the_glass() {
        // Parked blade tips and pivots of the exported model, in vehicle space.
        for (left, s) in [(true, 1.0), (false, -1.0)] {
            let arm = Vec3::new(s * 0.05, 1.43, 1.85) - Vec3::new(s * 0.48, 1.364, 1.837);
            let up = Quat::from_axis_angle(wiper_axis(left), wiper_sign(left) * WIPER_SWEEP) * arm;
            assert!(up.y > arm.y + 0.2, "left {left}: {arm} -> {up}");
        }
    }
}
