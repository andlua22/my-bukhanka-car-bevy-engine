//! Bolts out of their sockets: small loose bodies that can be dropped, lost, picked up by the
//! handful and put back into any socket of their size.

use avian3d::prelude::*;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use super::assets::{BoltSocket, FastenerLibrary};
use super::detach::{LooseBody, box_inertia, loose_layers};
use super::inventory::{ItemSizeClass, PhysicalItem, WorkshopKind};
use super::part_spec::ImpactMaterial;

/// Bolts of one size out of their sockets, in the hand or lying together.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LooseFastener {
    /// The wrench that fits, which is also which sockets take it.
    pub size: u8,
    pub count: u8,
}

/// As many as one hand holds.
pub const HANDFUL: u8 = 8;

/// The library prototype and the mass of one, by wrench size.
pub fn prototype(size: u8) -> Option<(&'static str, f32)> {
    match size {
        10 => Some(("Bolt_M6_10mm", 0.008)),
        13 => Some(("Bolt_M8_13mm", 0.02)),
        17 => Some(("Bolt_M10_17mm", 0.04)),
        19 => Some(("Bolt_M12_19mm", 0.07)),
        21 => Some(("Lug_Nut_M14", 0.12)),
        _ => None,
    }
}

/// Whether a socket's bolt can be drawn out. Hose clamps stay on their hose, and nothing else
/// would do for a U-bolt.
pub fn pullable(bolt: &BoltSocket) -> bool {
    bolt.occupied
        && !bolt.is_hose_clamp
        && !bolt.name.contains("UBolt")
        && bolt.bolt_entity.is_some()
        && prototype(bolt.size()).is_some()
}

impl LooseFastener {
    pub fn label(&self) -> String {
        let thing = if self.size == 21 { "lug nut".to_owned() } else { format!("{} mm bolt", self.size) };
        if self.count == 1 { thing } else { format!("{thing}s ×{}", self.count) }
    }

    pub fn mass_kg(&self) -> f32 {
        f32::from(self.count) * prototype(self.size).map_or(0.02, |p| p.1)
    }

    pub fn item(&self) -> PhysicalItem {
        PhysicalItem {
            label: self.label(),
            kind: WorkshopKind::Fastener,
            weight_kg: self.mass_kg(),
            volume_l: 0.02 * f32::from(self.count),
            size: ItemSizeClass::Small,
            stowed_in: None,
            hung_on: None,
        }
    }

    /// Moves as many of `other` into this handful as it has room for. Returns whether `other` is
    /// used up.
    pub fn gather(&mut self, other: &mut Self) -> bool {
        let moved = other.count.min(HANDFUL.saturating_sub(self.count));
        self.count += moved;
        other.count -= moved;
        other.count == 0
    }
}

/// A box round the prototype mesh, whose bolt axis is +Y: the flats of a hex head, on which a
/// bolt that is let go lies where it lands. A smooth cylinder rolled on for tens of seconds.
fn collider_of(mesh: &Mesh) -> Option<(Collider, Vec3)> {
    let VertexAttributeValues::Float32x3(points) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else { return None };
    let (lo, hi) = points
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p.into()), hi.max(p.into())));
    let size = hi - lo;
    let across = size.x.max(size.z);
    let flats = Collider::cuboid(across, size.y, across);
    Some((Collider::compound(vec![((lo + hi) * 0.5, Quat::IDENTITY, flats)]), size))
}

/// Puts one bolt of `size` into the world at `at`.
pub fn spawn_fastener(
    commands: &mut Commands,
    library: &FastenerLibrary,
    meshes: &Assets<Mesh>,
    size: u8,
    at: Transform,
    velocity: Vec3,
) -> Entity {
    let fastener = LooseFastener { size, count: 1 };
    // The library's primitives are named `<prototype>.<material>`.
    let proto = prototype(size).map_or("Bolt_M8_13mm", |p| p.0);
    let found = library.meshes.iter().find(|(name, _)| name.starts_with(proto));
    let shape = found.and_then(|(_, mesh)| meshes.get(mesh)).and_then(collider_of);
    let (collider, extent) = shape.unwrap_or_else(|| (Collider::cuboid(0.02, 0.035, 0.02), Vec3::new(0.02, 0.035, 0.02)));
    let body = LooseBody {
        collider,
        mass_kg: fastener.mass_kg(),
        com: Vec3::ZERO,
        inertia: box_inertia(fastener.mass_kg(), extent),
        material: ImpactMaterial::Steel,
    };
    let mut bolt = commands.spawn((
        Name::new(format!("Loose_{proto}")),
        fastener,
        fastener.item(),
        at,
        Visibility::default(),
        RigidBody::Dynamic,
        Position(at.translation),
        Rotation(at.rotation),
        LinearVelocity(velocity),
        loose_layers(),
    ));
    body.insert(&mut bolt);
    if let Some((name, mesh)) = found {
        bolt.insert(Mesh3d(mesh.clone()));
        if let Some(material) = library.materials.get(name) {
            bolt.insert(MeshMaterial3d(material.clone()));
        }
    }
    bolt.id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    #[test]
    fn a_bolt_that_rolls_on_a_flat_floor_soon_lies_still() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 64.0)));
        app.finish();
        app.cleanup();
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(40.0, 1.0, 40.0), Transform::from_xyz(0.0, -0.5, 0.0)));
        // On its side, rolling as fast as one does that is let go of carelessly.
        let at = Transform::from_xyz(0.0, 0.012, 0.0).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        // Round, as the prototype's mesh is seen from its axis: the collider is made from it as in
        // the game.
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cylinder::new(0.0085, 0.035));
        let bolt = app
            .world_mut()
            .run_system_once(move |mut commands: Commands, meshes: Res<Assets<Mesh>>| {
                let mut library = FastenerLibrary::default();
                library.meshes.insert("Bolt_M8_13mm.steel".into(), mesh.clone());
                let rolling = Vec3::Z * 0.6;
                spawn_fastener(&mut commands, &library, &meshes, 13, at, rolling)
            })
            .unwrap();
        for _ in 0..64 * 4 {
            app.update();
        }
        let after = app.world().get::<Position>(bolt).unwrap().0;
        for _ in 0..64 * 20 {
            app.update();
        }
        let at_last = app.world().get::<Position>(bolt).unwrap().0;
        assert!(after.xz().length() < 0.25, "rolled {after}");
        assert!(at_last.distance(after) < 0.005, "still going after four seconds: {after} to {at_last}");
    }

    #[test]
    fn a_handful_holds_eight_of_a_size() {
        let mut held = LooseFastener { size: 13, count: 6 };
        let mut lying = LooseFastener { size: 13, count: 5 };
        assert!(!held.gather(&mut lying));
        assert_eq!((held.count, lying.count), (8, 3));
        assert_eq!(held.label(), "13 mm bolts ×8");
        assert!((held.mass_kg() - 0.16).abs() < 1e-6);
        assert_eq!(LooseFastener { size: 21, count: 1 }.label(), "lug nut");
    }

    #[test]
    fn every_bolt_weighs_between_8_and_120_grams() {
        for size in [10, 13, 17, 19, 21] {
            let mass = prototype(size).unwrap().1;
            assert!((0.008..=0.12).contains(&mass), "{size}: {mass}");
        }
    }
}
