//! The loose items Phase 0D adds to the workshop: the foot pump, the shelf spares and the chains.
//!
//! Unlike the older tools, their node origin is at the centre of the mesh bounds. The spares and
//! chains on the shelf are the shop's display: buying one gives a copy of it to carry off.

use avian3d::prelude::RigidBody;
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

use super::assets::WorkshopSpawnQueue;
use super::environment::{SHELF_HEIGHTS, SHELF_SIZE};
use super::inventory::{ItemSizeClass, PhysicalItem, WorkshopKind};
use super::orders::shop_price;

pub struct ShelfItem {
    pub node: &'static str,
    pub label: &'static str,
    pub kind: WorkshopKind,
    pub weight_kg: f32,
    pub volume_l: f32,
    pub size: ItemSizeClass,
    /// Box the mesh is expected to fill as it lies (x, up, z), in metres. The places below are
    /// laid out with it; the collider is made from the loaded mesh.
    pub expected: Vec3,
    /// Point of the floor or of a shelf top under its middle.
    pub rests_on: Vec3,
    pub yaw: f32,
}

/// How a centre-origin item sits on a surface.
#[derive(Component, Debug, Clone, Copy)]
pub struct RestPose {
    pub rotation: Quat,
    /// From the node origin down to the underside of its collider.
    pub half_height: f32,
}

/// Height of the top of a `Garage_PartsShelf` board, counted from the lowest.
const fn shelf_top(level: usize) -> f32 {
    SHELF_HEIGHTS[level] + SHELF_SIZE.y * 0.5
}

const fn spare(
    node: &'static str,
    label: &'static str,
    (weight_kg, volume_l, size): (f32, f32, ItemSizeClass),
    expected: [f32; 3],
    rests_on: [f32; 3],
) -> ShelfItem {
    ShelfItem {
        node,
        label,
        kind: WorkshopKind::Spare,
        weight_kg,
        volume_l,
        size,
        expected: Vec3::from_array(expected),
        rests_on: Vec3::from_array(rests_on),
        yaw: 0.0,
    }
}

use ItemSizeClass::{Heavy, Small};

/// Small parts on the second shelf, the chains on the lowest. A tyre is wider than the shelves are
/// deep and taller than the gap between them, so the tyres lie on the floor past the end.
pub const SHELF_ITEMS: [ShelfItem; 14] = [
    ShelfItem {
        node: "Item_FootPump",
        label: "Foot Tire Pump (with Patch Kit)",
        kind: WorkshopKind::FootPump,
        weight_kg: 1.8,
        volume_l: 2.2,
        size: ItemSizeClass::Medium,
        expected: Vec3::new(0.14, 0.15, 0.28),
        rests_on: Vec3::new(-3.55, 0.0, -3.55),
        yaw: 0.5,
    },
    spare("Item_Spare_AirFilter", "Spare Air Filter", (0.45, 3.7, Small), [0.25, 0.08, 0.25], [4.40, shelf_top(1), -2.55]),
    spare("Item_Spare_OilFilter", "Spare Oil Filter", (0.45, 0.5, Small), [0.08, 0.08, 0.08], [4.30, shelf_top(1), -2.20]),
    spare("Item_Spare_FuelFilter", "Spare Fuel Filter", (0.5, 0.3, Small), [0.09, 0.04, 0.04], [4.40, shelf_top(1), -1.82]),
    spare("Item_Spare_SparkPlug", "Spare Spark Plug", (0.07, 0.05, Small), [0.07, 0.03, 0.05], [4.28, shelf_top(1), -1.45]),
    spare("Item_Spare_Rotor", "Spare Distributor Rotor", (0.05, 0.05, Small), [0.05, 0.02, 0.05], [4.28, shelf_top(1), -0.72]),
    spare("Item_Spare_VBelt", "Spare V-Belt", (0.25, 1.2, Small), [0.35, 0.02, 0.35], [4.42, shelf_top(1), -0.36]),
    spare("Item_Spare_Piston", "Spare Piston", (0.55, 0.6, Small), [0.09, 0.07, 0.09], [4.35, shelf_top(1), 0.08]),
    spare("Item_Spare_ConRod", "Spare Connecting Rod", (0.85, 0.6, Small), [0.10, 0.03, 0.23], [4.35, shelf_top(1), 0.42]),
    spare("Item_Spare_Tire_Summer", "Summer Tyre", (19.0, 100.0, Heavy), [0.75, 0.24, 0.75], [4.40, 0.0, 1.40]),
    spare("Item_Spare_Tire_Winter", "Winter Tyre", (20.0, 100.0, Heavy), [0.75, 0.24, 0.75], [4.40, 0.0, 2.18]),
    spare("Item_Spare_Tire_Studded", "Studded Winter Tyre", (21.5, 100.0, Heavy), [0.75, 0.24, 0.75], [4.40, 0.0, 2.96]),
    spare("Item_Spare_Chains", "Tyre Chains", (9.0, 8.0, Heavy), [0.45, 0.20, 0.45], [4.42, shelf_top(0), -0.45]),
    spare(CODE_BUILT, "Spare Head Gasket", (0.3, 1.5, Small), [0.21, 0.04, 0.55], [4.38, shelf_top(1), -1.09]),
];

/// The one spare the workshop's model has no node for; it is cut out here instead.
pub const CODE_BUILT: &str = "Item_Spare_HeadGasket";

/// Lays the code-built spare out with the things the workshop loads.
fn cut_head_gasket(
    mut commands: Commands,
    meshes: Option<ResMut<Assets<Mesh>>>,
    mats: Option<ResMut<Assets<StandardMaterial>>>,
    queue: Option<ResMut<WorkshopSpawnQueue>>,
) {
    let (Some(mut meshes), Some(mut mats), Some(mut queue)) = (meshes, mats, queue) else {
        return;
    };
    let size = Vec3::new(0.204, 0.012, 0.544);
    let graphite = mats.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.16, 0.17),
        perceptual_roughness: 0.55,
        metallic: 0.3,
        ..default()
    });
    let spare = commands
        .spawn((Name::new(CODE_BUILT), Transform::IDENTITY, Visibility::default()))
        .with_child((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(graphite),
            Aabb::from_min_max(size * -0.5, size * 0.5),
            Transform::IDENTITY,
        ))
        .id();
    queue.entities.push((CODE_BUILT.to_owned(), spare));
}

pub fn shelf_item(node: &str) -> Option<&'static ShelfItem> {
    SHELF_ITEMS.iter().find(|i| i.node == node)
}

/// Turn that lays a mesh of this size (node axes) on its broad side. A mesh that is not much
/// thinner another way than it is high stays as it was made.
pub fn lay_flat(size: Vec3) -> Quat {
    let thinnest = size.min_element();
    if thinnest > size.y * 0.7 {
        Quat::IDENTITY
    } else if thinnest == size.x {
        Quat::from_rotation_z(FRAC_PI_2)
    } else {
        Quat::from_rotation_x(FRAC_PI_2)
    }
}

/// Collider of an item (full lengths, node axes) and how it rests. `mesh` is the size of its
/// loaded mesh; the foot pump stands as it was made, a spare lies down.
pub fn rest_pose(item: &ShelfItem, mesh: Option<Vec3>) -> (Vec3, RestPose) {
    // Thinner than this and the crosshair can hardly find it.
    const MIN_M: f32 = 0.04;
    let size = mesh.unwrap_or(item.expected).max(Vec3::splat(MIN_M));
    let rotation = match mesh {
        Some(mesh) if item.kind == WorkshopKind::Spare => lay_flat(mesh),
        _ => Quat::IDENTITY,
    };
    let half_height = (rotation * size).y.abs() * 0.5;
    (size, RestPose { rotation, half_height })
}

impl ShelfItem {
    pub fn spawn_transform(&self, rest: RestPose) -> Transform {
        // Set down a few millimetres high, so that it does not start inside the board.
        Transform::from_translation(self.rests_on + Vec3::Y * (rest.half_height + 0.005))
            .with_rotation(Quat::from_rotation_y(self.yaw) * rest.rotation)
    }
}

/// A thing on the shelf that is looked at and paid for, not carried.
#[derive(Component, Debug, Clone)]
pub struct ShopDisplay {
    pub node: String,
    pub label: String,
    pub price: i32,
}

/// Name a bought thing keeps in saves: `spawned:<kind>:<n>`.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SpawnedId(pub String);

/// How many things have been bought, so that no two share an id.
#[derive(Resource, Debug, Default)]
pub struct ShopState {
    pub bought: u32,
}

/// Turns the priced things on the shelf, as the workshop loads them, into displays.
pub(crate) fn stock_shelves(
    mut commands: Commands,
    loaded: Query<(Entity, &Name, &PhysicalItem), (Added<PhysicalItem>, Without<SpawnedId>)>,
) {
    for (entity, name, item) in &loaded {
        let Some(price) = shop_price(name) else {
            continue;
        };
        let display = ShopDisplay { node: name.to_string(), label: item.label.clone(), price };
        commands.entity(entity).remove::<PhysicalItem>().insert((display, RigidBody::Static));
    }
}

/// Puts a new copy of a displayed thing into the workshop queue, to fall at `at`.
pub fn deliver(
    commands: &mut Commands,
    queue: &mut WorkshopSpawnQueue,
    shop: &mut ShopState,
    display: &ShopDisplay,
    models: impl Iterator<Item = Entity>,
    at: Vec3,
) {
    shop.bought += 1;
    let kind = display.node.trim_start_matches("Item_Spare_").to_lowercase();
    let bought = commands
        .spawn((
            Name::new(display.node.clone()),
            SpawnedId(format!("spawned:{kind}:{}", shop.bought)),
            Transform::from_translation(at),
            Visibility::default(),
        ))
        .id();
    for model in models {
        let copy = commands
            .entity(model)
            .clone_and_spawn_with_opt_out(|cloner| {
                cloner.linked_cloning(true);
            })
            .id();
        commands.entity(copy).insert(ChildOf(bought));
    }
    queue.entities.push((display.node.clone(), bought));
}

pub struct ShopPlugin;

impl Plugin for ShopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShopState>()
            .add_systems(Startup, cut_head_gasket)
            .add_systems(Update, stock_shelves);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::environment::{
        RIGHT_WALL_FACE_X, SHELF_CENTRE_XZ, SHELF_POST_SIZE, SHELF_POST_X, SHELF_POST_Z,
    };

    fn boxed(centre: Vec3, size: Vec3) -> (Vec3, Vec3) {
        (centre - size * 0.5, centre + size * 0.5)
    }

    #[test]
    fn the_cut_head_gasket_is_a_sheet_about_its_own_origin() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<WorkshopSpawnQueue>()
            .add_systems(Startup, cut_head_gasket);
        app.update();
        // Set any lower, it lay inside the shelf board and only its price was seen.
        let mut sheets = app.world_mut().query_filtered::<&Transform, With<Mesh3d>>();
        let sheets: Vec<Vec3> = sheets.iter(app.world()).map(|t| t.translation).collect();
        assert_eq!(sheets, [Vec3::ZERO]);
    }

    fn overlap(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
        (a.1.min(b.1) - a.0.max(b.0)).min_element() > 1e-4
    }

    #[test]
    fn spares_stand_clear_of_the_shelves_the_wall_and_each_other() {
        let mut solid = Vec::new();
        for y in SHELF_HEIGHTS {
            solid.push(("shelf", boxed(Vec3::new(SHELF_CENTRE_XZ.x, y, SHELF_CENTRE_XZ.y), SHELF_SIZE)));
        }
        for x in SHELF_POST_X {
            for z in SHELF_POST_Z {
                solid.push(("post", boxed(Vec3::new(x, SHELF_POST_SIZE.y * 0.5, z), SHELF_POST_SIZE)));
            }
        }
        let placed: Vec<_> = SHELF_ITEMS
            .iter()
            .map(|i| {
                let (_, rest) = rest_pose(i, None);
                let at = i.spawn_transform(rest).translation;
                let turned = Mat3::from_rotation_y(i.yaw);
                let size = Mat3::from_cols(turned.x_axis.abs(), turned.y_axis.abs(), turned.z_axis.abs()) * i.expected;
                (i, boxed(at, size))
            })
            .collect();
        for (n, &(item, b)) in placed.iter().enumerate() {
            assert!(b.1.x < RIGHT_WALL_FACE_X, "{} is in the right wall", item.node);
            for &(what, s) in &solid {
                assert!(!overlap(b, s), "{} is in a {what} at {:?}", item.node, s);
            }
            for &(other, o) in &placed[n + 1..] {
                assert!(!overlap(b, o), "{} and {} overlap", item.node, other.node);
            }
            // On the floor, or wholly over the board it rests on.
            if item.rests_on.y > 0.0 {
                let half = Vec2::new(SHELF_SIZE.x, SHELF_SIZE.z) * 0.5;
                let (lo, hi) = (SHELF_CENTRE_XZ - half, SHELF_CENTRE_XZ + half);
                assert!(b.0.x > lo.x && b.1.x < hi.x && b.0.z > lo.y && b.1.z < hi.y, "{} overhangs", item.node);
            }
            // Nothing heavy above knee height.
            assert!(item.weight_kg < 8.0 || item.rests_on.y < 0.5, "{} is too high to lift", item.node);
        }
    }

    #[test]
    fn a_thin_mesh_is_laid_flat_and_a_tall_pump_is_not() {
        for thin in [Vec3::new(0.23, 0.74, 0.74), Vec3::new(0.35, 0.34, 0.014), Vec3::new(0.74, 0.23, 0.74)] {
            let up = (lay_flat(thin) * thin).y.abs();
            assert!((up - thin.min_element()).abs() < 1e-5, "{thin} rests {up} high");
        }
        let pump = shelf_item("Item_FootPump").unwrap();
        let (size, rest) = rest_pose(pump, Some(Vec3::new(0.10, 0.16, 0.30)));
        assert_eq!((rest.rotation, rest.half_height), (Quat::IDENTITY, 0.08));
        assert_eq!(size, Vec3::new(0.10, 0.16, 0.30));
    }
}
