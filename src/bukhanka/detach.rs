//! Turning something into a loose body, the same way every time: its hull from the `Col_*` proxies
//! it was exported with, its weight from the spec table.

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::body_layout::DoorwayCollider;
use super::inventory::{PhysicalItem, SimLayer, WorkshopKind};
use super::cargo::CargoLocked;
use super::messages::{PartDetached, PartInstalled};
use super::wheels::{is_tyre, rim_of};
use super::part_spec::{ImpactMaterial, carry_class, part_spec};

/// A thing lying loose: it rests on the world, on other items and in the cargo bay.
pub fn loose_layers() -> CollisionLayers {
    CollisionLayers::new(SimLayer::Item, [SimLayer::World, SimLayer::Item, SimLayer::CargoBay])
}

/// What a loose thing sounds like when it lands.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropMaterial(pub ImpactMaterial);

/// A thing let go of less than half a second ago, or not yet seen clear of the van.
#[derive(Component, Debug, Default)]
pub struct Released {
    clear_steps: u8,
    age_s: f32,
}

/// Has been outside the van's collider since it was let go, so it may lean on the van.
#[derive(Component, Debug)]
pub struct ClearOfVehicle;

/// What a released thing may not exceed while it is still settling, m/s.
/// The layers a thing in the hand or being set down may not go into.
pub const SOLID_LAYERS: [SimLayer; 4] = [SimLayer::World, SimLayer::Vehicle, SimLayer::CargoBay, SimLayer::Doorway];

/// Whether a collider on those layers stops a thing: the sensors parts and bolts are picked by do
/// not, nor the steps that stand in an open doorway for the player's feet.
pub fn stops_items(collider: Entity, sensors: &Query<(), With<Sensor>>, doorways: &Query<&DoorwayCollider>) -> bool {
    !sensors.contains(collider) && !doorways.get(collider).is_ok_and(|d| d.when_open)
}

/// What the middle of a carried thing keeps off a wall, however the rest of it lies: the bounds of
/// the ball that stands for it. The player's capsule keeps the eye 0.30 off a wall.
const CORE_M: (f32, f32) = (0.06, 0.25);
/// How far under the eye the rays to a carried thing set out: more than the head bobs.
const CHIN_M: f32 = 0.08;
/// Air left between a thing and what stopped it.
const GAP_M: f32 = 0.01;

/// Where a thing meant to be at `want` ends up on its way there from the eye: short of the first
/// solid in the way, and then off any face that still stands between the eye and a part of it. A
/// thing longer than the wall is far comes to lie past the eye, behind it; one wider than the room
/// beside the eye slides off the wall there.
pub fn pulled_back(
    spatial: &SpatialQuery,
    collider: &Collider,
    eye: Vec3,
    want: Vec3,
    turn: Quat,
    filter: &SpatialQueryFilter,
    solid: &dyn Fn(Entity) -> bool,
) -> Vec3 {
    // An item's origin is rarely its middle.
    let around = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
    let middle = turn * around.center();
    // As thick as its second smallest side.
    let mut half = ((around.max - around.min) / 2.0).to_array();
    half.sort_by(f32::total_cmp);
    let core = Collider::sphere(half[1].clamp(CORE_M.0, CORE_M.1));
    let Ok((dir, len)) = Dir3::new_and_length(want + middle - eye) else { return want };
    let config = ShapeCastConfig { max_distance: len, ignore_origin_penetration: true, ..ShapeCastConfig::DEFAULT };
    // What a shape already overlaps at the eye is left out of its cast: it would stop it there, at
    // the face. A wide thing overlaps a wall beside the player, a tall one the roof of the van.
    let cast = |shape: &Collider, from: Vec3, turn: Quat| {
        let mut clear = filter.clone();
        clear.excluded_entities.extend(spatial.shape_intersections(shape, from, turn, filter));
        spatial.cast_shape_predicate(shape, from, turn, dir, &config, &clear, solid)
    };
    let stop = [cast(collider, eye - middle, turn), cast(&core, eye, Quat::IDENTITY)]
        .into_iter()
        .flatten()
        .map(|hit| (hit.distance - GAP_M).max(0.0))
        .fold(len, f32::min);
    let mut at = eye - middle + *dir * stop;
    // The cast passes over what was left out of it, and the van's walls are few colliders of many
    // boxes: what still lies between the eye and a corner, edge or face of the thing is found by ray.
    // The rays set out from under the eye. A standing eye in the van bobs in and out of its roof, and
    // from the eye itself a tall thing would jump through it and back with every step.
    let chin = eye - Vec3::Y * CHIN_M;
    let seen = seen_from(spatial, chin, filter);
    let (centre, half) = (around.center(), (around.max - around.min) / 2.0);
    for i in 0..27 {
        if i == 13 {
            continue;
        }
        let point = at + turn * (centre + half * (Vec3::new((i % 3) as f32, (i / 3 % 3) as f32, (i / 9) as f32) - Vec3::ONE));
        let Ok((ray, far)) = Dir3::new_and_length(point - chin) else { continue };
        if let Some(hit) = spatial.cast_ray_predicate(chin, ray, far, true, &seen, solid) {
            at += hit.normal * ((chin + *ray * hit.distance - point).dot(hit.normal) + GAP_M).max(0.0);
        }
    }
    at
}

/// The same filter without what the eye is inside of: it stops no ray from there. A standing eye in
/// the van is within the slab of its roof.
pub fn seen_from(spatial: &SpatialQuery, eye: Vec3, filter: &SpatialQueryFilter) -> SpatialQueryFilter {
    let mut out = filter.clone();
    out.excluded_entities.extend(spatial.point_intersections(eye, filter));
    out
}

/// Where a thing set down on the point `on`, turned by `turn`, comes to rest: lowered onto it from
/// just above. The flag says whether there is room for it there.
pub fn resting_at(
    spatial: &SpatialQuery,
    collider: &Collider,
    on: Vec3,
    turn: Quat,
    filter: &SpatialQueryFilter,
    solid: &dyn Fn(Entity) -> bool,
) -> (Vec3, bool) {
    let around = collider.aabb(Vec3::ZERO, turn, 0.0);
    let middle = around.center();
    let mut at = on;
    // A second, higher start for slopes: the low one is for what has little room above it.
    for lift in [0.04, 0.25] {
        let from = on - Vec3::new(middle.x, around.min.y - lift, middle.z);
        let config = ShapeCastConfig { max_distance: lift * 2.0, ..ShapeCastConfig::DEFAULT };
        let fall = spatial
            .cast_shape_predicate(collider, from, turn, Dir3::NEG_Y, &config, filter, solid)
            .map_or(lift, |hit| (hit.distance - GAP_M).max(0.0));
        at = from - Vec3::Y * fall;
        if !spatial.shape_intersections(collider, at, turn, filter).into_iter().any(solid) {
            return (at, true);
        }
    }
    (at, false)
}

const RELEASE_SPEED: f32 = 12.0;
const RELEASE_TIME_S: f32 = 0.5;
/// Fixed steps without the van around it before the two may touch.
const CLEAR_STEPS: u8 = 3;

/// A part taken off inside the van, or through it, starts without the van in its filters: a solid
/// overlapping a solid is thrown out at speed. It gets the van back once it has left it.
pub fn guard_released_items(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    registry: Res<BukhankaRegistry>,
    mut items: Query<(
        Entity,
        &PhysicalItem,
        &RigidBody,
        Has<Sensor>,
        &Collider,
        &Position,
        &Rotation,
        &CollisionLayers,
        &mut LinearVelocity,
        Option<&mut Released>,
        Has<ClearOfVehicle>,
    )>,
) {
    let Some(van) = registry.root else { return };
    let vehicles = SpatialQueryFilter::from_mask(SimLayer::Vehicle);
    for (entity, item, body, sensor, collider, at, turn, &(mut layers), mut velocity, released, clear) in &mut items {
        // In a hand, a bag or on a hook it collides with nothing and starts over when let go.
        if *body != RigidBody::Dynamic || sensor {
            if released.is_some() || clear {
                commands.entity(entity).remove::<(Released, ClearOfVehicle)>();
            }
            continue;
        }
        let Some(mut released) = released else {
            if !clear {
                commands.entity(entity).insert(Released::default());
            }
            continue;
        };
        released.age_s += time.delta_secs();
        if released.age_s <= RELEASE_TIME_S && velocity.0.length() > RELEASE_SPEED {
            velocity.0 = velocity.0.clamp_length_max(RELEASE_SPEED);
        }
        // A jack stands under the van and pushes it by its own force, never by touching it.
        if !clear && !item.kind.is_jack() {
            // Pick sensors share the layer: only the van's own collider counts.
            let inside = spatial.shape_intersections(collider, at.0, turn.0, &vehicles).contains(&van);
            released.clear_steps = if inside { 0 } else { released.clear_steps + 1 };
            if released.clear_steps >= CLEAR_STEPS {
                layers.filters.add(SimLayer::Vehicle);
                commands.entity(entity).insert((ClearOfVehicle, layers)).remove::<Released>();
                continue;
            }
        }
        if released.age_s > RELEASE_TIME_S && (clear || item.kind.is_jack()) {
            commands.entity(entity).remove::<Released>();
        }
    }
}

/// Lighter things than this are swept, so they do not tunnel through the floor.
const SWEPT_UNDER_KG: f32 = 1.0;

/// Everything that makes a loose body, apart from where it is.
#[derive(Debug, Clone)]
pub struct LooseBody {
    pub collider: Collider,
    pub mass_kg: f32,
    pub com: Vec3,
    pub inertia: Vec3,
    pub material: ImpactMaterial,
}

/// Components a loose body has and a mounted part does not.
pub type LooseComponents = (
    PhysicalItem,
    RigidBody,
    SleepingDisabled,
    LinearVelocity,
    AngularVelocity,
    Friction,
    Restitution,
    LinearDamping,
    AngularDamping,
    SweptCcd,
    DropMaterial,
    CollisionEventsEnabled,
    Released,
    ClearOfVehicle,
    (Mass, CenterOfMass, AngularInertia, NoAutoMass, NoAutoCenterOfMass, NoAutoAngularInertia),
);

impl LooseBody {
    pub fn insert(&self, entity: &mut EntityCommands) {
        entity.insert((
            self.collider.clone(),
            Mass(self.mass_kg),
            CenterOfMass(self.com),
            AngularInertia::new(self.inertia),
            NoAutoMass,
            NoAutoCenterOfMass,
            NoAutoAngularInertia,
            Friction::new(0.85),
            Restitution::new(0.05),
            LinearDamping(0.2),
            AngularDamping(0.8),
            DropMaterial(self.material),
            CollisionEventsEnabled,
        ));
        if self.mass_kg < SWEPT_UNDER_KG {
            entity.insert(SweptCcd::default());
        }
    }
}

/// Inertia of a solid box of this size and mass, about its centre.
pub fn box_inertia(mass_kg: f32, size: Vec3) -> Vec3 {
    let s = size.max(Vec3::splat(0.01));
    mass_kg / 12.0 * Vec3::new(s.y * s.y + s.z * s.z, s.x * s.x + s.z * s.z, s.x * s.x + s.y * s.y)
}

/// The meshes and names a hull is built from.
#[derive(SystemParam)]
pub struct HullSources<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    mesh_q: Query<'w, 's, &'static Mesh3d>,
    meshes: Res<'w, Assets<Mesh>>,
}

#[derive(Default)]
struct Gathered {
    hulls: Vec<Collider>,
    points: Vec<Vec3>,
    moment: Vec3,
    mass_kg: f32,
}

fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)))
}

impl HullSources<'_, '_> {
    /// Vertices of the primitives that hang directly on `node`, moved by `at`.
    fn points_of(&self, node: Entity, at: Transform, out: &mut Vec<Vec3>) {
        for child in self.children.get(node).into_iter().flatten() {
            let points = self
                .mesh_q
                .get(*child)
                .ok()
                .and_then(|m| self.meshes.get(&m.0))
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
                .and_then(|a| a.as_float3());
            out.extend(points.into_iter().flatten().map(|&p| at.transform_point(Vec3::from(p))));
        }
    }

    /// Adds `node`, weighing `mass_kg`, and every part fixed to it, which `sub` names with its pose
    /// on `node` and its mass.
    fn gather(
        &self,
        node: Entity,
        at: Transform,
        mass_kg: f32,
        sub: &dyn Fn(Entity) -> Option<(Transform, f32)>,
        out: &mut Gathered,
    ) {
        let (mut own, mut proxy) = (Vec::new(), Vec::new());
        self.points_of(node, at, &mut own);
        let children: Vec<Entity> = self.children.get(node).into_iter().flatten().copied().collect();
        for &child in &children {
            // A `Col_*` proxy sits on its part's origin.
            if self.names.get(child).is_ok_and(|n| n.as_str().starts_with("Col_")) {
                self.points_of(child, at, &mut proxy);
            }
        }
        let shape = if proxy.is_empty() { &own } else { &proxy };
        if !shape.is_empty() {
            let (lo, hi) = bounds(shape);
            let hull = Collider::convex_hull(shape).unwrap_or_else(|| {
                // A flat sheet has no hull; give it a thin box.
                let size = (hi - lo).max(Vec3::splat(0.01));
                Collider::compound(vec![((lo + hi) * 0.5, Quat::IDENTITY, Collider::cuboid(size.x, size.y, size.z))])
            });
            out.hulls.push(hull);
        }
        let (lo, hi) = bounds(if own.is_empty() { shape } else { &own });
        let centre = if lo.x <= hi.x { (lo + hi) * 0.5 } else { at.translation };
        out.moment += centre * mass_kg;
        out.mass_kg += mass_kg;
        out.points.extend(shape.iter().copied());
        for &child in &children {
            if let Some((pose, mass_kg)) = sub(child) {
                self.gather(child, at * pose, mass_kg, sub, out);
            }
        }
    }

    fn finish(&self, gathered: Gathered, material: ImpactMaterial) -> LooseBody {
        let Gathered { mut hulls, points, moment, mass_kg } = gathered;
        let (lo, hi) = if points.is_empty() { (Vec3::splat(-0.05), Vec3::splat(0.05)) } else { bounds(&points) };
        let collider = match hulls.len() {
            0 => Collider::cuboid(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z),
            1 => hulls.remove(0),
            _ => Collider::compound(flatten(hulls)),
        };
        let mass_kg = mass_kg.max(0.02);
        LooseBody { collider, mass_kg, com: moment / mass_kg, inertia: box_inertia(mass_kg, hi - lo), material }
    }

    /// A detached vehicle part with whatever is still mounted on it.
    pub fn part(&self, part: Entity, parts: &Query<&DetachablePart>) -> Option<LooseBody> {
        let top = parts.get(part).ok()?;
        let spec = part_spec(&top.name);
        let sub = |e: Entity| {
            let p = parts.get(e).ok().filter(|p| p.installed)?;
            Some((p.mount_local_tf, p.mass_kg))
        };
        let mut gathered = Gathered::default();
        self.gather(part, Transform::IDENTITY, top.mass_kg, &sub, &mut gathered);
        // A wheel with its tyre on lands on the tyre, whatever the rim is made of.
        let tyred = top.name.starts_with("Part_Wheel_")
            && self.children.get(part).into_iter().flatten().any(|&c| {
                parts.get(c).is_ok_and(|p| p.installed && p.name.starts_with("Part_Wheel_Tire"))
            });
        let material = if tyred { ImpactMaterial::Rubber } else { spec.map_or(ImpactMaterial::Steel, |s| s.material) };
        Some(self.finish(gathered, material))
    }

    /// A workshop item: its own proxy and the proxies of its lid, flap or piston.
    pub fn item(&self, item: Entity, mass_kg: f32, material: ImpactMaterial, poses: &dyn Fn(Entity) -> Option<Transform>) -> Option<LooseBody> {
        let sub = |e: Entity| {
            let name = self.names.get(e).ok()?.as_str();
            let is_stage = name.starts_with("Part_") && !name.starts_with("Part_FluidLevel_");
            is_stage.then(|| poses(e)).flatten().map(|pose| (pose, 0.0))
        };
        let mut gathered = Gathered::default();
        self.gather(item, Transform::IDENTITY, mass_kg, &sub, &mut gathered);
        (!gathered.points.is_empty()).then(|| self.finish(gathered, material))
    }
}

/// A compound may not hold another one: a flat part's thin box comes out of its wrapper.
fn flatten(hulls: Vec<Collider>) -> Vec<(Vec3, Quat, Collider)> {
    let mut shapes = Vec::new();
    for hull in hulls {
        match hull.shape_scaled().as_compound() {
            Some(compound) => shapes.extend(compound.shapes().iter().map(|(pose, shape)| {
                (pose.translation, pose.rotation, Collider::from(shape.clone()))
            })),
            None => shapes.push((Vec3::ZERO, Quat::IDENTITY, hull)),
        }
    }
    shapes
}

/// What a workshop item is made of.
pub fn item_material(name: &str, kind: WorkshopKind) -> ImpactMaterial {
    use ImpactMaterial::*;
    match kind {
        WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L | WorkshopKind::Funnel => Plastic,
        WorkshopKind::OilDrainPan | WorkshopKind::WorkLamp => Plastic,
        WorkshopKind::Rag | WorkshopKind::Backpack => Fabric,
        WorkshopKind::Spare if name.contains("Tire") || name.contains("VBelt") => Rubber,
        WorkshopKind::Spare if name.contains("AirFilter") => Fabric,
        WorkshopKind::Spare if name.contains("FuelFilter") || name.contains("Rotor") => Plastic,
        _ => Steel,
    }
}

/// Where the pieces of a detach go.
pub struct DetachWorld<'a, 'w, 's> {
    pub parts: &'a mut Query<'w, 's, &'static mut DetachablePart>,
    pub detached: &'a mut MessageWriter<'w, PartDetached>,
}

/// Takes a part off the van as a loose body at `at`, held: it collides with nothing until it is
/// put or thrown somewhere. Returns what it weighs with all that is mounted on it.
pub fn detach_part(
    commands: &mut Commands,
    world: DetachWorld,
    hulls: &HullSources,
    part: Entity,
    at: Transform,
    hide_bolts: bool,
) -> Option<LooseBody> {
    let body = hulls.part(part, &world.parts.as_readonly())?;
    let mut fitted = world.parts.get_mut(part).ok()?;
    fitted.installed = false;
    let (name, bolts) = (fitted.name.clone(), fitted.required_bolts.clone());
    world.detached.write(PartDetached { part, name: name.clone() });
    if hide_bolts {
        for bolt in bolts {
            commands.entity(bolt).insert((Visibility::Hidden, ColliderDisabled));
        }
    }
    let mut entity = commands.entity(part);
    entity.remove::<ChildOf>().insert((
        at,
        Position(at.translation),
        Rotation(at.rotation),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        PhysicalItem {
            label: name,
            kind: WorkshopKind::VehiclePart,
            weight_kg: body.mass_kg,
            volume_l: (body.mass_kg * 0.55).clamp(0.15, 24.0),
            size: carry_class(body.mass_kg),
            stowed_in: None,
            hung_on: None,
        },
        RigidBody::Kinematic,
        Sensor,
        SleepingDisabled,
        CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
        Visibility::Visible,
    ));
    body.insert(&mut entity);
    Some(body)
}

/// A loose wheel is shaped and weighed again when its tyre comes off or goes on.
pub fn refit_loose_wheels(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut detached: MessageReader<PartDetached>,
    mut installed: MessageReader<PartInstalled>,
    hulls: HullSources,
    parts: Query<&DetachablePart>,
    mut items: Query<&mut PhysicalItem, Without<CargoLocked>>,
) {
    let changed = detached.read().map(|m| &m.name).chain(installed.read().map(|m| &m.name));
    for name in changed.filter(|n| is_tyre(n)) {
        let Some(&rim) = registry.parts_by_name.get(&rim_of(name)) else { continue };
        if parts.get(rim).is_ok_and(|p| p.installed) {
            continue;
        }
        let Ok(mut item) = items.get_mut(rim) else { continue };
        let Some(body) = hulls.part(rim, &parts) else { continue };
        item.weight_kg = body.mass_kg;
        item.size = carry_class(body.mass_kg);
        body.insert(&mut commands.entity(rim));
    }
}

/// Lets a held body go at `at`, to fall and collide with the world and other items.
pub fn let_go(commands: &mut Commands, entity: Entity, at: Transform) {
    // Whatever it was clear of before, it has to clear the van again from here.
    commands.entity(entity).remove::<(Sensor, SleepingDisabled, Released, ClearOfVehicle)>().insert((
        RigidBody::Dynamic,
        at,
        Position(at.translation),
        Rotation(at.rotation),
        loose_layers(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::assets::VehicleModule;
    use bevy::ecs::system::RunSystemOnce;

    /// A floor, a wall one metre ahead on -Z and a pick sensor halfway to it.
    fn room() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin, PhysicsPlugins::default()))
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(1));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.spawn((RigidBody::Static, Collider::cuboid(20.0, 1.0, 20.0), Transform::from_xyz(0.0, -0.5, 0.0)));
        world.spawn((RigidBody::Static, Collider::cuboid(4.0, 3.0, 0.2), Transform::from_xyz(0.0, 1.5, -1.1)));
        world.spawn((RigidBody::Static, Sensor, Collider::cuboid(4.0, 3.0, 0.05), Transform::from_xyz(0.0, 1.5, -0.5)));
        for _ in 0..3 {
            app.update();
        }
        app
    }

    /// A box 0.4 long, standing to one side of its own origin as a door does.
    fn lopsided() -> Collider {
        Collider::compound(vec![(Vec3::new(0.3, 0.1, 0.0), Quat::IDENTITY, Collider::cuboid(0.2, 0.2, 0.4))])
    }

    #[test]
    fn a_carried_thing_stops_at_a_wall_and_passes_the_pick_sensors() {
        let mut app = room();
        let carry = |spatial: SpatialQuery, sensors: Query<(), With<Sensor>>, doorways: Query<&DoorwayCollider>| {
            let solid = |e| stops_items(e, &sensors, &doorways);
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            let eye = Vec3::new(0.0, 1.5, 0.0);
            let near = pulled_back(&spatial, &lopsided(), eye, Vec3::new(-0.3, 1.4, -0.4), Quat::IDENTITY, &filter, &solid);
            let past = pulled_back(&spatial, &lopsided(), eye, Vec3::new(-0.3, 1.4, -2.0), Quat::IDENTITY, &filter, &solid);
            (near, past)
        };
        let (near, past) = app.world_mut().run_system_once(carry).unwrap();
        // A rod longer than the eye is from the wall, pointed at it: its end stays on this side.
        let pointed = |spatial: SpatialQuery, sensors: Query<(), With<Sensor>>, doorways: Query<&DoorwayCollider>| {
            let solid = |e| stops_items(e, &sensors, &doorways);
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            let eye = Vec3::new(0.0, 1.5, -0.6);
            let rod = Collider::cuboid(0.1, 0.1, 1.0);
            pulled_back(&spatial, &rod, eye, eye - Vec3::Z * 0.5, Quat::IDENTITY, &filter, &solid)
        };
        let rod = app.world_mut().run_system_once(pointed).unwrap();
        assert!(rod.z - 0.5 > -1.0 && rod.z - 0.5 < -0.97, "its end is at z {}", rod.z - 0.5);
        assert!(near.abs_diff_eq(Vec3::new(-0.3, 1.4, -0.4), 1e-4), "nothing in the way: {near}");
        // The wall's face is at -1.0 and the box reaches 0.2 ahead of its middle.
        assert!((past.z - (-0.79)).abs() < 0.02, "{past}");
    }

    /// The van's roof slab holds a standing player's eye: nothing carried is drawn into the face for it.
    #[test]
    fn what_the_eye_is_inside_of_stops_nothing_and_a_wide_thing_beside_a_wall_stays_out() {
        let mut app = room();
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(2.0, 0.11, 2.0), Transform::from_xyz(5.0, 1.965, 0.0)));
        // A wall close on the right of an eye at x 8.
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(0.2, 3.0, 4.0), Transform::from_xyz(8.4, 1.5, 0.0)));
        for _ in 0..3 {
            app.update();
        }
        let carry = |spatial: SpatialQuery, sensors: Query<(), With<Sensor>>, doorways: Query<&DoorwayCollider>| {
            let solid = |e| stops_items(e, &sensors, &doorways);
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            let under_roof = Vec3::new(5.0, 1.92, 0.0);
            let want = under_roof + Vec3::new(0.0, 0.1, -0.8);
            let held = pulled_back(&spatial, &Collider::cuboid(0.2, 0.2, 0.2), under_roof, want, Quat::IDENTITY, &filter, &solid);
            // A wheel wider than the gap, held ahead and turned a little toward the wall.
            let wheel = Collider::cuboid(1.0, 0.2, 1.0);
            let want = Vec3::new(8.05, 1.5, 0.9);
            let beside = pulled_back(&spatial, &wheel, Vec3::new(8.0, 1.5, 1.8), want, Quat::IDENTITY, &filter, &solid);
            let inside = seen_from(&spatial, under_roof, &filter).excluded_entities.len();
            (held.distance(under_roof), beside, inside)
        };
        let (held, beside, inside) = app.world_mut().run_system_once(carry).unwrap();
        assert!(held > 0.75, "drawn to {held} m of the eye");
        assert!((beside.z - 0.9).abs() < 0.05, "a wide thing by a wall came back to z {}", beside.z);
        assert!(beside.x + 0.5 < 8.3, "its side is in the wall at x {}", beside.x + 0.5);
        assert_eq!(inside, 1);
    }

    /// Both happen in the van: the eye is in the roof slab, and a side wall is an arm away.
    #[test]
    fn a_held_thing_never_goes_over_the_roof_nor_behind_the_player_at_a_side_wall() {
        let mut app = room();
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(3.0, 0.11, 3.0), Transform::from_xyz(5.0, 1.965, 0.0)));
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(0.2, 3.0, 4.0), Transform::from_xyz(8.6, 1.5, 0.0)));
        for _ in 0..3 {
            app.update();
        }
        let carry = |spatial: SpatialQuery, sensors: Query<(), With<Sensor>>, doorways: Query<&DoorwayCollider>| {
            let solid = |e| stops_items(e, &sensors, &doorways);
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            // Looking down at a slant, so that the box the thing turns through is wider than the thing.
            let under_roof = Vec3::new(5.0, 1.92, 0.0);
            let turn = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.5);
            let low = under_roof + turn * Vec3::NEG_Z * 1.2;
            let held = pulled_back(&spatial, &Collider::cuboid(0.8, 0.4, 0.3), under_roof, low, turn, &filter, &solid);
            // A bumper, the wall 0.5 to the right, the player turned 30 degrees toward it.
            let eye = Vec3::new(8.0, 1.5, 1.0);
            let turn = Quat::from_rotation_y(-30f32.to_radians());
            let want = eye + turn * Vec3::NEG_Z * 1.18;
            let bumper = pulled_back(&spatial, &Collider::cuboid(1.9, 0.12, 0.15), eye, want, turn, &filter, &solid);
            // A thing taller than what is over the eye, as the head bobs under and into the roof.
            let tall = Collider::cuboid(0.4, 1.2, 0.2);
            let bob = [1.89, 1.93].map(|y| {
                let eye = Vec3::new(5.0, y, 0.0);
                pulled_back(&spatial, &tall, eye, eye + Vec3::new(0.0, -0.3, -0.8), Quat::IDENTITY, &filter, &solid).y
            });
            (held, bumper, turn, eye, bob)
        };
        let (held, bumper, turn, eye, bob) = app.world_mut().run_system_once(carry).unwrap();
        assert!((bob[0] - bob[1]).abs() < 0.05, "it jumped {} m with the bob", (bob[0] - bob[1]).abs());
        assert!(bob.iter().all(|y| y + 0.6 < 1.91), "through the roof: middles at {bob:?}");
        assert!(held.y < 1.7, "over the roof at y {}", held.y);
        let ahead = (bumper - eye).dot(turn * Vec3::NEG_Z);
        assert!(ahead > 0.4, "it came {ahead} m ahead of the eye");
        let end = bumper + turn * Vec3::X * 0.95;
        assert!(end.x < 8.5, "its end is in the wall at x {}", end.x);
    }

    #[test]
    fn a_thing_set_down_rests_its_box_on_the_floor_and_knows_when_it_has_no_room() {
        let mut app = room();
        let set = |spatial: SpatialQuery, sensors: Query<(), With<Sensor>>, doorways: Query<&DoorwayCollider>| {
            let solid = |e| stops_items(e, &sensors, &doorways);
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            let open = resting_at(&spatial, &lopsided(), Vec3::new(0.0, 0.0, -0.3), Quat::IDENTITY, &filter, &solid);
            let walled = resting_at(&spatial, &lopsided(), Vec3::new(0.0, 0.0, -0.95), Quat::IDENTITY, &filter, &solid);
            (open, walled)
        };
        let ((at, room), (_, walled_room)) = app.world_mut().run_system_once(set).unwrap();
        // The box runs from 0.0 to 0.2 above its origin and sits 0.3 to its side.
        assert!(room && at.abs_diff_eq(Vec3::new(-0.3, 0.01, -0.3), 0.012), "{at} {room}");
        assert!(!walled_room, "half in the wall");
    }

    /// A part as the loader leaves it: its primitive, a `Col_*` node with a primitive of its own.
    fn part(world: &mut World, name: &str, mass_kg: f32, shown: Vec3, proxy: Vec3, mount: Vec3) -> Entity {
        let mesh = |world: &mut World, size: Vec3| Mesh3d(world.resource_mut::<Assets<Mesh>>().add(Cuboid::from_size(size)));
        let (shown, proxy) = (mesh(world, shown), mesh(world, proxy));
        let part = world
            .spawn(DetachablePart {
                name: name.to_owned(),
                module: VehicleModule::FrameSuspension,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg,
                mount_parent: None,
                mount_local_tf: Transform::from_translation(mount),
            })
            .id();
        world.spawn((shown, ChildOf(part)));
        let col = world.spawn((Name::new(format!("Col_{name}")), ChildOf(part))).id();
        world.spawn((proxy, ChildOf(col)));
        part
    }

    #[test]
    fn a_loose_part_is_the_hull_of_its_proxy_and_of_what_is_mounted_on_it() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        let rim = part(&mut world, "Part_Wheel_Rim_FL", 13.0, Vec3::splat(0.4), Vec3::splat(0.5), Vec3::ZERO);
        let tyre = part(&mut world, "Part_Wheel_Tire_FL", 15.0, Vec3::splat(0.6), Vec3::splat(0.7), Vec3::X * 0.1);
        world.entity_mut(tyre).insert(ChildOf(rim));
        let weigh = move |sources: HullSources, parts: Query<&DetachablePart>| sources.part(rim, &parts);
        let body = world.run_system_once(weigh).unwrap().unwrap();
        assert_eq!((body.mass_kg, body.material), (28.0, ImpactMaterial::Rubber));
        assert!(body.com.abs_diff_eq(Vec3::X * (1.5 / 28.0), 1e-5), "{}", body.com);
        let around = body.collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        assert!(around.min.abs_diff_eq(Vec3::new(-0.25, -0.35, -0.35), 1e-3), "{}", around.min);
        assert!(around.max.abs_diff_eq(Vec3::new(0.45, 0.35, 0.35), 1e-3), "{}", around.max);

        world.get_mut::<DetachablePart>(tyre).unwrap().installed = false;
        let body = world.run_system_once(weigh).unwrap().unwrap();
        assert_eq!(body.mass_kg, 13.0, "the tyre is off");
    }

    #[test]
    fn a_longer_box_resists_turning_about_its_short_axes_most() {
        let i = box_inertia(12.0, Vec3::new(2.0, 0.2, 0.1));
        assert!((i.x - 0.05).abs() < 1e-5 && (i.y - 4.01).abs() < 1e-5 && (i.z - 4.04).abs() < 1e-5, "{i}");
        assert!(box_inertia(1.0, Vec3::ZERO).min_element() > 0.0);
    }

    /// A van that cannot move itself, and a crate let go of with its centre at `from`.
    fn van_and_crate(from: Vec3) -> (App, Entity) {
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
        .add_systems(FixedUpdate, guard_released_items);
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        let van = world
            .spawn((
                RigidBody::Static,
                crate::bukhanka::body_layout::chassis_collider(),
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::World, SimLayer::Player, SimLayer::Item]),
                Transform::IDENTITY,
            ))
            .id();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 1.0, 40.0),
            CollisionLayers::new(SimLayer::World, [SimLayer::Item]),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        world.resource_mut::<BukhankaRegistry>().root = Some(van);
        let crate_ = world
            .spawn((
                PhysicalItem {
                    label: "Crate".to_owned(),
                    kind: WorkshopKind::VehiclePart,
                    weight_kg: 20.0,
                    volume_l: 20.0,
                    size: carry_class(20.0),
                    stowed_in: None,
                    hung_on: None,
                },
                RigidBody::Dynamic,
                Collider::cuboid(0.4, 0.4, 0.4),
                Mass(20.0),
                CollisionLayers::new(SimLayer::Item, [SimLayer::World, SimLayer::Item]),
                Transform::from_translation(from),
            ))
            .id();
        (app, crate_)
    }

    fn fly(app: &mut App, crate_: Entity, steps: usize) -> (Vec3, f32) {
        let mut fastest: f32 = 0.0;
        for _ in 0..steps {
            app.update();
            fastest = fastest.max(app.world().get::<LinearVelocity>(crate_).unwrap().0.length());
        }
        (app.world().get::<Position>(crate_).unwrap().0, fastest)
    }

    /// Half in the cab floor, as a part held through it is: it falls out and nothing throws it.
    #[test]
    fn a_part_let_go_inside_the_van_is_not_launched() {
        let (mut app, crate_) = van_and_crate(Vec3::new(0.0, 0.70, 0.0));
        let (at, fastest) = fly(&mut app, crate_, 120);
        // Free fall from 0.70 m onto the ground is under 3.5 m/s.
        assert!(fastest < 3.5, "thrown at {fastest:.1} m/s");
        assert!((at.y - 0.2).abs() < 0.05, "came to rest at {at}");
    }

    #[test]
    fn a_part_clear_of_the_van_may_lean_on_it() {
        let (mut app, crate_) = van_and_crate(Vec3::new(3.0, 1.0, 0.0));
        fly(&mut app, crate_, 10);
        assert!(app.world().get::<ClearOfVehicle>(crate_).is_some());
        let layers = app.world().get::<CollisionLayers>(crate_).unwrap();
        assert!(layers.filters.has_all(SimLayer::Vehicle));
        // Onto the roof: now it stays there.
        app.world_mut().get_mut::<Position>(crate_).unwrap().0 = Vec3::new(0.0, 2.6, 1.95);
        app.world_mut().get_mut::<LinearVelocity>(crate_).unwrap().0 = Vec3::ZERO;
        let (at, _) = fly(&mut app, crate_, 120);
        assert!(at.y > 1.8, "fell through the van to {at}");
    }

    #[test]
    fn a_thin_box_and_a_hull_make_one_compound() {
        let sheet = Collider::compound(vec![(Vec3::X, Quat::IDENTITY, Collider::cuboid(1.0, 0.01, 1.0))]);
        let shapes = flatten(vec![sheet, Collider::cuboid(1.0, 1.0, 1.0)]);
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].0, Vec3::X);
        let _ = Collider::compound(shapes);
    }
}
