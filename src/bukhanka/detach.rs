//! Turning something into a loose body, the same way every time: its hull from the `Col_*` proxies
//! it was exported with, its weight from the spec table.

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::assets::DetachablePart;
use super::inventory::{PhysicalItem, SimLayer, WorkshopKind};
use super::messages::PartDetached;
use super::part_spec::{ImpactMaterial, carry_class, part_spec};

/// What a loose thing sounds like when it lands.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropMaterial(pub ImpactMaterial);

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
        Some(self.finish(gathered, spec.map_or(ImpactMaterial::Steel, |s| s.material)))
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

/// Lets a held body go at `at`, to fall and collide with the world and other items.
pub fn let_go(commands: &mut Commands, entity: Entity, at: Transform) {
    commands.entity(entity).remove::<(Sensor, SleepingDisabled)>().insert((
        RigidBody::Dynamic,
        at,
        Position(at.translation),
        Rotation(at.rotation),
        CollisionLayers::new(SimLayer::Item, [SimLayer::World, SimLayer::Item]),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::assets::VehicleModule;
    use bevy::ecs::system::RunSystemOnce;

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
        assert_eq!((body.mass_kg, body.material), (28.0, ImpactMaterial::Steel));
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

    #[test]
    fn a_thin_box_and_a_hull_make_one_compound() {
        let sheet = Collider::compound(vec![(Vec3::X, Quat::IDENTITY, Collider::cuboid(1.0, 0.01, 1.0))]);
        let shapes = flatten(vec![sheet, Collider::cuboid(1.0, 1.0, 1.0)]);
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].0, Vec3::X);
        let _ = Collider::compound(shapes);
    }
}
