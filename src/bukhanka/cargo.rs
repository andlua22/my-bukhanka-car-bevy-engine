//! The cargo bay: floor, walls and closed leaves that hold loose things, and the lock that makes
//! what has come to rest there ride as part of the van.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart, HingePart};
use super::body_layout::{CARGO_DOORWAY_Z, DoorwayCollider, FLOOR_Y};
use super::detach::{ClearOfVehicle, Released, loose_layers};
use super::hands::Dragged;
use super::inventory::{PhysicalItem, SimLayer};
use super::vehicle_mass::VehicleMassReadout;

/// The room of the bay, in the van's frame: behind the partition, between the walls, under the roof.
pub const BAY: (Vec3, Vec3) = (Vec3::new(-0.86, FLOOR_Y, -2.04), Vec3::new(0.86, 1.91, 0.640));

/// How still a thing has to lie in the bay, and for how long, before it is locked.
/// Faster than this a thing is not at rest, wherever it has got to.
const REST_SPEED: f32 = 0.2;
/// How far a thing at rest may move in the van while the second it must lie still runs.
const REST_DRIFT_M: f32 = 0.01;
const REST_TIME_S: f32 = 1.0;
/// Past this lean an open door lets the cargo out.
const SPILL_TILT_DEG: f32 = 25.0;
const BAY_DOORS: [&str; 3] = ["Part_Body_CargoDoor_R", "Part_Body_RearDoor_L", "Part_Body_RearDoor_R"];

/// Cargo that rides as a child of the van, without a body of its own.
#[derive(Component, Debug, Clone, Copy)]
pub struct CargoLocked {
    pub local: Transform,
    pub mass_kg: f32,
    pub com: Vec3,
    pub inertia: Vec3,
}

/// How long a loose thing has lain still in the bay.
#[derive(Component, Debug)]
pub struct Settling {
    time: f32,
    at: Vec3,
}

impl Settling {
    /// Whether a thing now `at` in the van, moving at `speed` relative to it, has lain still long
    /// enough. Stillness is by where it is: the solver reports a small velocity for some things that
    /// do not move at all.
    fn rests(&mut self, at: Vec3, speed: f32, dt: f32) -> bool {
        if speed < REST_SPEED && at.distance(self.at) < REST_DRIFT_M {
            self.time += dt;
        } else {
            *self = Self { time: 0.0, at };
        }
        self.time >= REST_TIME_S
    }
}

fn slab(lo: Vec3, hi: Vec3) -> (Vec3, Quat, Collider) {
    let size = hi - lo;
    ((lo + hi) * 0.5, Quat::IDENTITY, Collider::cuboid(size.x, size.y, size.z))
}

/// Floor, both sides and the partition, then the leaf of each bay door.
fn bay_colliders() -> (Collider, [(&'static str, Collider); 3]) {
    let v = Vec3::new;
    let (lo, hi) = BAY;
    let (door_rear, door_front) = CARGO_DOORWAY_Z;
    let shell = Collider::compound(vec![
        slab(v(lo.x, FLOOR_Y - 0.1, lo.z), v(hi.x, FLOOR_Y, hi.z)),
        slab(v(hi.x, lo.y, lo.z), v(0.96, hi.y, hi.z)),
        // The -X side has the cargo doorway in it.
        slab(v(-0.96, lo.y, lo.z), v(lo.x, hi.y, door_rear)),
        slab(v(-0.96, lo.y, door_front), v(lo.x, hi.y, hi.z)),
        slab(v(lo.x, lo.y, hi.z), v(hi.x, 1.30, hi.z + 0.015)),
    ]);
    let leaf = |lo: Vec3, hi: Vec3| Collider::compound(vec![slab(lo, hi)]);
    let doors = [
        (BAY_DOORS[0], leaf(v(-0.96, FLOOR_Y, door_rear), v(-0.86, hi.y, door_front))),
        (BAY_DOORS[1], leaf(v(-0.75, FLOOR_Y, -2.10), v(0.0, hi.y, -2.04))),
        (BAY_DOORS[2], leaf(v(0.0, FLOOR_Y, -2.10), v(0.75, hi.y, -2.04))),
    ];
    (shell, doors)
}

/// Gives the van its cargo bay. Like the doorway colliders these weigh nothing; a door's leaf is
/// there only while the door is shut.
pub fn spawn_cargo_bay(commands: &mut Commands, root: Entity) {
    let solid = |name: &str, collider: Collider| {
        (
            Name::new(format!("CargoBay_{name}")),
            collider,
            ColliderDensity(0.0),
            CollisionLayers::new(SimLayer::CargoBay, [SimLayer::Item, SimLayer::Player]),
            Transform::IDENTITY,
            ChildOf(root),
        )
    };
    let (shell, doors) = bay_colliders();
    commands.spawn(solid("Shell", shell));
    // Two plates for loose things only. The roof holds what is put on it, and is not there for the
    // player, who stands taller than the van is inside. The cab floor stops what was let go against a
    // wall or a seat, and so is never clear of the van, from dropping out through the floor.
    let v = Vec3::new;
    let plates = Collider::compound(vec![
        slab(v(-0.96, BAY.1.y, -2.05), v(0.96, BAY.1.y + 0.11, 1.86)),
        slab(v(BAY.0.x, FLOOR_Y - 0.05, BAY.1.z), v(BAY.1.x, FLOOR_Y, 1.86)),
    ]);
    commands.spawn((
        Name::new("CargoBay_Plates"),
        plates,
        ColliderDensity(0.0),
        CollisionLayers::new(SimLayer::CargoBay, [SimLayer::Item]),
        Transform::IDENTITY,
        ChildOf(root),
    ));
    for (door, leaf) in doors {
        commands.spawn((solid(door, leaf), DoorwayCollider { door, when_open: false }, ColliderDisabled));
    }
}

/// The velocity of the van's body at a world point.
fn van_velocity_at(point: Vec3, at: Vec3, turn: Quat, com: Vec3, linear: Vec3, angular: Vec3) -> Vec3 {
    linear + angular.cross(point - (at + turn * com))
}

type Van<'a> = (&'a Position, &'a Rotation, &'a LinearVelocity, &'a AngularVelocity, &'a ComputedCenterOfMass);

/// Locks what lies still in the bay.
#[allow(clippy::type_complexity)]
pub fn lock_resting_cargo(
    mut commands: Commands,
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    lift: Option<Res<super::body_lift::BodyLift>>,
    mut readout: ResMut<VehicleMassReadout>,
    van_q: Query<Van, With<BukhankaRoot>>,
    mut items: Query<
        (
            Entity,
            &PhysicalItem,
            &RigidBody,
            Has<Sensor>,
            &Position,
            &Rotation,
            &LinearVelocity,
            &Mass,
            &CenterOfMass,
            &AngularInertia,
            Option<&mut Settling>,
        ),
        (Without<BukhankaRoot>, Without<Dragged>),
    >,
) {
    // With the body off there is no bay to lie in.
    if lift.is_some_and(|l| l.up()) {
        return;
    }
    let Some(root) = registry.root else { return };
    let Ok((van_at, van_turn, van_linear, van_angular, van_com)) = van_q.get(root) else { return };
    let upright = (van_turn.0 * Vec3::Y).y > SPILL_TILT_DEG.to_radians().cos();
    let into_van = van_turn.0.inverse();
    for (entity, item, body, sensor, at, turn, linear, mass, com, inertia, settling) in &mut items {
        let centre = at.0 + turn.0 * com.0;
        let local = into_van * (centre - van_at.0);
        let carried = van_velocity_at(centre, van_at.0, van_turn.0, van_com.0, van_linear.0, van_angular.0);
        let inside = upright
            && *body == RigidBody::Dynamic
            && !sensor
            && !item.kind.is_jack()
            && local.cmpgt(BAY.0 - Vec3::Y * 0.05).all()
            && local.cmplt(BAY.1).all();
        let speed = (linear.0 - carried).length();
        let Some(mut settling) = settling else {
            if inside && speed < REST_SPEED {
                commands.entity(entity).insert(Settling { time: 0.0, at: local });
            }
            continue;
        };
        if !inside {
            settling.time = 0.0;
            continue;
        }
        if !settling.rests(local, speed, time.delta_secs()) {
            continue;
        }
        let local = Transform::from_translation(into_van * (at.0 - van_at.0)).with_rotation(into_van * turn.0);
        let locked = CargoLocked { local, mass_kg: mass.0, com: com.0, inertia: inertia.principal };
        lock_cargo(&mut commands, entity, root, local, locked);
        readout.dirty_timer = 0.0;
    }
}

/// Makes a thing that has a body part of the van, lying where `local` has it in the van's frame.
pub fn lock_cargo(commands: &mut Commands, entity: Entity, root: Entity, local: Transform, locked: CargoLocked) {
    // The body goes first and only then does the collider join the van: the other way round
    // Avian loses which body it belongs to.
    commands
        .entity(entity)
        .remove::<(RigidBody, Position, Rotation, LinearVelocity, AngularVelocity)>()
        .remove::<(Mass, CenterOfMass, AngularInertia, NoAutoMass, NoAutoCenterOfMass, NoAutoAngularInertia)>()
        .remove::<(SweptCcd, Released, ClearOfVehicle, Settling)>()
        .insert((local, ChildOf(root), locked, loose_layers()));
}

/// Gives a locked thing its body back where it is now, moving at `velocity`.
pub fn unlock_cargo(commands: &mut Commands, entity: Entity, locked: &CargoLocked, at: &GlobalTransform, velocity: Vec3) {
    let at = at.compute_transform();
    let mut cargo = commands.entity(entity);
    cargo.remove::<(ChildOf, CargoLocked)>().insert((
        at,
        Position(at.translation),
        Rotation(at.rotation),
        LinearVelocity(velocity),
        AngularVelocity::ZERO,
        Mass(locked.mass_kg),
        CenterOfMass(locked.com),
        AngularInertia::new(locked.inertia),
        NoAutoMass,
        NoAutoCenterOfMass,
        NoAutoAngularInertia,
        RigidBody::Dynamic,
        loose_layers(),
    ));
    if locked.mass_kg < 1.0 {
        cargo.insert(SweptCcd::default());
    }
}

/// Lets the cargo go when the van leans far enough for it to leave by an open door.
pub fn spill_cargo(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut readout: ResMut<VehicleMassReadout>,
    van_q: Query<Van, With<BukhankaRoot>>,
    doors_q: Query<(&DetachablePart, &HingePart)>,
    cargo_q: Query<(Entity, &CargoLocked, &GlobalTransform)>,
) {
    let Some(root) = registry.root else { return };
    let Ok((van_at, van_turn, van_linear, van_angular, van_com)) = van_q.get(root) else { return };
    if (van_turn.0 * Vec3::Y).y > SPILL_TILT_DEG.to_radians().cos() {
        return;
    }
    let open = BAY_DOORS.iter().any(|name| {
        let door = registry.parts_by_name.get(*name);
        door.is_some_and(|&e| doors_q.get(e).map_or(true, |(part, hinge)| !part.installed || hinge.progress > 0.5))
    });
    if !open {
        return;
    }
    for (entity, locked, at) in &cargo_q {
        let velocity =
            van_velocity_at(at.translation(), van_at.0, van_turn.0, van_com.0, van_linear.0, van_angular.0);
        unlock_cargo(&mut commands, entity, locked, at, velocity);
        readout.dirty_timer = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::body_layout::chassis_collider;
    use crate::bukhanka::detach::{box_inertia, guard_released_items};
    use crate::bukhanka::inventory::{ItemSizeClass, WorkshopKind};

    /// A van with its bay, and a 20 kg crate let go of at `from`.
    fn van_and_crate(from: Vec3) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<BukhankaRegistry>()
        .init_resource::<VehicleMassReadout>()
        .add_systems(FixedUpdate, (guard_released_items, lock_resting_cargo, spill_cargo).chain());
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        let van = world
            .spawn((
                BukhankaRoot,
                RigidBody::Kinematic,
                chassis_collider(),
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::World, SimLayer::Item]),
                Transform::IDENTITY,
            ))
            .id();
        world.resource_mut::<BukhankaRegistry>().root = Some(van);
        spawn_cargo_bay(&mut world.commands(), van);
        world.flush();
        let size = Vec3::splat(0.4);
        let crate_ = world
            .spawn((
                PhysicalItem {
                    label: "Crate".to_owned(),
                    kind: WorkshopKind::VehiclePart,
                    weight_kg: 20.0,
                    volume_l: 20.0,
                    size: ItemSizeClass::Heavy,
                    stowed_in: None,
                    hung_on: None,
                },
                RigidBody::Dynamic,
                Collider::cuboid(size.x, size.y, size.z),
                Mass(20.0),
                CenterOfMass(Vec3::ZERO),
                AngularInertia::new(box_inertia(20.0, size)),
                loose_layers(),
                Transform::from_translation(from),
            ))
            .id();
        (app, van, crate_)
    }

    fn run(app: &mut App, steps: usize) {
        for _ in 0..steps {
            app.update();
        }
    }

    #[test]
    fn a_thing_is_at_rest_by_where_it_is_not_by_the_speed_it_reports() {
        let dt = 1.0 / 60.0;
        // What a full toolbox reports on the cargo floor without moving.
        let mut still = Settling { time: 0.0, at: Vec3::ZERO };
        assert!((0..61).any(|_| still.rests(Vec3::ZERO, 0.052, dt)));
        // Creeping at that speed, it is not.
        let mut creeping = Settling { time: 0.0, at: Vec3::ZERO };
        assert!(!(0..240).any(|i| creeping.rests(Vec3::X * 0.052 * dt * i as f32, 0.052, dt)));
        // Nor is what passes a spot it has been at, at speed.
        let mut passing = Settling { time: 0.0, at: Vec3::ZERO };
        assert!(!(0..120).any(|_| passing.rests(Vec3::ZERO, 0.5, dt)));
    }

    #[test]
    fn a_crate_that_rests_in_the_bay_rides_with_the_van() {
        let (mut app, van, crate_) = van_and_crate(Vec3::new(0.3, 1.1, -0.9));
        run(&mut app, 180);
        let locked = *app.world().get::<CargoLocked>(crate_).expect("not locked");
        assert!(app.world().get::<RigidBody>(crate_).is_none());
        assert_eq!(app.world().get::<ChildOf>(crate_).unwrap().parent(), van);
        assert!((locked.local.translation.y - (FLOOR_Y + 0.2)).abs() < 0.02, "{:?}", locked.local);
        assert_eq!(app.world().get::<ColliderOf>(crate_).unwrap().body, van);

        // Drive off: the crate does not move against the van at all.
        app.world_mut().get_mut::<LinearVelocity>(van).unwrap().0 = Vec3::new(0.0, 0.0, 8.0);
        run(&mut app, 120);
        let in_van = app.world().get::<GlobalTransform>(van).unwrap().affine().inverse()
            * app.world().get::<GlobalTransform>(crate_).unwrap().affine();
        assert!(Vec3::from(in_van.translation).abs_diff_eq(locked.local.translation, 1e-3), "{in_van:?}");
    }

    #[test]
    fn a_crate_put_on_the_roof_stays_there() {
        let (mut app, _, crate_) = van_and_crate(Vec3::new(0.0, 2.6, -0.6));
        run(&mut app, 180);
        let height = app.world().get::<Position>(crate_).unwrap().0.y;
        assert!((height - (BAY.1.y + 0.11 + 0.2)).abs() < 0.02, "crate at {height}");
        assert!(app.world().get::<CargoLocked>(crate_).is_none());
    }

    #[test]
    fn a_crate_let_go_against_the_nose_does_not_drop_through_the_cab_floor() {
        let (mut app, _, crate_) = van_and_crate(Vec3::new(0.3, 1.2, 1.7));
        run(&mut app, 180);
        assert!(app.world().get::<ClearOfVehicle>(crate_).is_none(), "it still overlaps the nose");
        let height = app.world().get::<Position>(crate_).unwrap().0.y;
        assert!((height - (FLOOR_Y + 0.2)).abs() < 0.02, "crate at {height}");
    }

    #[test]
    fn a_crate_outside_the_bay_is_left_loose() {
        let (mut app, _, crate_) = van_and_crate(Vec3::new(3.0, 1.0, -0.9));
        run(&mut app, 180);
        assert!(app.world().get::<CargoLocked>(crate_).is_none());
    }

    #[test]
    fn an_open_door_and_a_steep_lean_let_the_cargo_out() {
        let (mut app, van, crate_) = van_and_crate(Vec3::new(0.3, 1.1, -0.9));
        run(&mut app, 180);
        // A door that is off counts as open.
        let door = app
            .world_mut()
            .spawn_empty()
            .id();
        app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert(BAY_DOORS[0].to_owned(), door);
        let lean = Quat::from_rotation_z(0.6);
        app.world_mut().get_mut::<Rotation>(van).unwrap().0 = lean;
        app.world_mut().get_mut::<Transform>(van).unwrap().rotation = lean;
        run(&mut app, 2);
        assert!(app.world().get::<CargoLocked>(crate_).is_none());
        assert_eq!(app.world().get::<RigidBody>(crate_), Some(&RigidBody::Dynamic));
        assert!(app.world().get::<ChildOf>(crate_).is_none());
        assert_eq!(app.world().get::<Mass>(crate_).unwrap().0, 20.0);
    }
}
