use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use std::collections::HashMap;

use super::atmos_weather::RainReactiveSurface;
use super::cab_controls::{AnimPedal, AnimWiper, CabControl, CabControlKind, PedalKind};
use super::gearbox_sim::PartCondition;

/// All 7 modular UAZ-452 + Workshop glTF assets exported from Blender (`assets/models/`).
pub const BUKHANKA_GLBS: &[(VehicleModule, &str)] = &[
    (VehicleModule::Fasteners, "models/fasteners.glb#Scene0"),
    (
        VehicleModule::FrameSuspension,
        "models/01_frame_suspension.glb#Scene0",
    ),
    (
        VehicleModule::EngineUmz417,
        "models/02_engine_umz417.glb#Scene0",
    ),
    (
        VehicleModule::TransmissionDrivetrain,
        "models/03_transmission_drivetrain.glb#Scene0",
    ),
    (
        VehicleModule::BodyBukhanka,
        "models/04_body_bukhanka.glb#Scene0",
    ),
    (
        VehicleModule::WiringElectrical,
        "models/05_wiring_electrical.glb#Scene0",
    ),
    (
        VehicleModule::ToolsWorkshop,
        "models/06_tools_backpack_workshop.glb#Scene0",
    ),
    (
        VehicleModule::JackBottle5T,
        "models/jack_bottle_5t.glb#Scene0",
    ),
    (
        VehicleModule::JackFloorTrolley,
        "models/jack_floor_trolley.glb#Scene0",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum VehicleModule {
    Fasteners,
    FrameSuspension,
    EngineUmz417,
    TransmissionDrivetrain,
    BodyBukhanka,
    WiringElectrical,
    ToolsWorkshop,
    JackBottle5T,
    JackFloorTrolley,
}

impl VehicleModule {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fasteners => "Fasteners Library",
            Self::FrameSuspension => "Frame & Suspension",
            Self::EngineUmz417 => "UMZ-4178 Engine",
            Self::TransmissionDrivetrain => "Gearbox & Drivetrain",
            Self::BodyBukhanka => "Bukhanka Body & Cab",
            Self::WiringElectrical => "Wiring & Electrical",
            Self::ToolsWorkshop => "Workshop Tools & Gear",
            Self::JackBottle5T => "5T Heavy Bottle Jack",
            Self::JackFloorTrolley => "Rolling Floor Trolley Jack",
        }
    }
}

/// Root entity carrying the assembled UAZ-452 Bukhanka inside the garage bay.
#[derive(Component)]
pub struct BukhankaRoot;

/// Tag linking a spawned GLB root entity to its module identifier.
#[derive(Component, Debug, Clone, Copy)]
pub struct ModuleSceneRoot {
    pub module: VehicleModule,
    pub parsed: bool,
}

/// Detachable mechanical or body component parsed from `Part_*`.
#[derive(Component, Debug, Clone)]
pub struct DetachablePart {
    pub name: String,
    pub module: VehicleModule,
    pub installed: bool,
    pub required_bolts: Vec<Entity>,
    pub mass_kg: f32,
    pub mount_parent: Option<Entity>,
    pub mount_local_tf: Transform,
}

/// Individual bolt mounting socket parsed from `Socket_Bolt_*`.
#[derive(Component, Debug, Clone)]
pub struct BoltSocket {
    pub name: String,
    /// Metric hex wrench size in mm (`10` M6, `13` M8, `17` M10, `19` M12/U-Bolt, `21` Lug).
    pub wrench_mm: u8,
    /// Normalized torque progress `0.0` (removed) .. `1.0` (torqued down).
    pub tightness: f32,
    pub bolt_entity: Option<Entity>,
    pub rest_local_pos: Vec3,
    pub rest_local_rot: Quat,
    pub parent_part: Option<Entity>,
    pub is_wheel_lug: Option<WheelCorner>,
    pub is_hose_clamp: bool,
}

/// Electrical connector / plug parsed from `Conn_*`.
#[derive(Component, Debug, Clone)]
pub struct WiringConnector {
    pub name: String,
    pub circuit: &'static str,
    pub connected: bool,
}

/// Wire harness bundle parsed from `Harness_*`.
#[derive(Component, Debug, Clone)]
pub struct WireHarness {
    pub name: String,
    pub circuit: &'static str,
}

/// Marker on hidden convex physics proxy entities parsed from `Col_*`.
#[derive(Component, Debug, Clone)]
pub struct ParsedColliderProxy {
    pub source_name: String,
}

/// Animated dashboard needle marker parsed from `Part_Needle_*`.
#[derive(Component, Debug, Clone, Copy)]
pub struct AnimGaugeNeedle {
    pub kind: GaugeKind,
    pub rest_rotation: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeKind {
    Speedo,
    Temp,
    Oil,
    Ammeter,
    Fuel,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimWheel {
    pub corner: WheelCorner,
    pub rest_rotation: Quat,
    pub rest_pos: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WheelCorner {
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimDriveshaft {
    pub is_front: bool,
    pub rest_rotation: Quat,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimCoolingFan {
    pub rest_rotation: Quat,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimSteeringWheel {
    pub rest_rotation: Quat,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimLever {
    pub kind: LeverKind,
    pub rest_rotation: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeverKind {
    MainGear,
    Transfer4wd,
    TransferLowRange,
    Handbrake,
}

/// Hinged door, engine doghouse, toolbox lid, or backpack flap marker.
#[derive(Component, Debug, Clone, Copy)]
pub struct HingePart {
    pub kind: HingeKind,
    pub axis: Vec3,
    pub closed_rotation: Quat,
    pub open_angle_rad: f32,
    pub progress: f32,
    pub is_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HingeKind {
    DoorFL,
    DoorFR,
    CargoDoorR,
    RearDoorL,
    RearDoorR,
    EngineDoghouse,
    GloveboxLid,
    ToolboxLid,
    BackpackFlap,
}

/// Extending hydraulic piston child on `Tool_BottleJack` (2T) and `Tool_BottleJack_5T` (5T).
#[derive(Component, Debug, Clone, Copy)]
pub struct JackPiston {
    pub base_y: f32,
    pub jack_kind: super::inventory::JackKind,
}

/// Pivoting steel lifting arm child on `Tool_FloorJack_Trolley`.
#[derive(Component, Debug, Clone, Copy)]
pub struct JackArmPivot {
    pub closed_rotation: Quat,
    pub max_angle_rad: f32,
}

/// Headlight emitter tag populated for working `L` key headlights.
#[derive(Component)]
pub struct VehicleHeadlightSpot;

/// Shared fastener mesh handles extracted from `fasteners.glb`.
#[derive(Resource, Default)]
pub struct FastenerLibrary {
    pub meshes: HashMap<String, Handle<Mesh>>,
    pub materials: HashMap<String, Handle<StandardMaterial>>,
}

/// Workshop root objects discovered in `06_tools_backpack_workshop.glb` for `PhysicalInventoryPlugin`.
#[derive(Resource, Default)]
pub struct WorkshopSpawnQueue {
    pub entities: Vec<(String, Entity)>,
}

/// Global live registry of the loaded UAZ-452 Bukhanka ECS assembly.
#[derive(Resource, Default)]
pub struct BukhankaRegistry {
    pub root: Option<Entity>,
    pub modules_loaded: usize,
    pub parts_count: usize,
    pub sockets_count: usize,
    pub colliders_count: usize,
    pub connectors_count: usize,
    pub harnesses_count: usize,
    pub animated_tags: usize,
    pub parts_by_name: HashMap<String, Entity>,
    pub sockets_by_name: HashMap<String, Entity>,
    pub connectors_by_name: HashMap<String, Entity>,
    pub vehicle_ready: bool,
    pub tools_ready: bool,
    pub oil_pan_world_hint: Option<Entity>,
    pub radiator_entity: Option<Entity>,
    pub fuel_tank_l: Option<Entity>,
    pub fuel_tank_r: Option<Entity>,
    pub engine_block: Option<Entity>,
    pub doghouse: Option<Entity>,
    pub tailpipe: Option<Entity>,
    pub battery: Option<Entity>,
}

/// Plugin that loads all 7 `.glb` files (`00`..`06`) and parses Blender node names into Bevy ECS.
pub struct BukhankaAssetPlugin;

impl Plugin for BukhankaAssetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FastenerLibrary>()
            .init_resource::<BukhankaRegistry>()
            .init_resource::<WorkshopSpawnQueue>()
            .add_systems(Startup, spawn_bukhanka_modules)
            .add_systems(Update, make_vehicle_skins_double_sided)
            .add_observer(on_module_scene_ready);
    }
}

/// The Bukhanka body/doors/dashboard are thin single-surface panels. Without double-sided shading
/// the cab reads as a hollow see-through shell from the driver seat: skylight and brick walls leak
/// straight through the roof and door cards. Runs once, right after the GLB parse finishes.
fn make_vehicle_skins_double_sided(
    registry: Res<BukhankaRegistry>,
    parents_q: Query<&ChildOf>,
    mats_q: Query<(Entity, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    let Some(root) = registry.root else {
        return;
    };
    *done = true;

    let mut handles: Vec<Handle<StandardMaterial>> = Vec::new();
    for (ent, mat) in &mats_q {
        let mut cur = ent;
        let mut on_vehicle = false;
        for _ in 0..12 {
            if cur == root {
                on_vehicle = true;
                break;
            }
            match parents_q.get(cur) {
                Ok(p) => cur = p.parent(),
                Err(_) => break,
            }
        }
        if on_vehicle {
            handles.push(mat.0.clone());
        }
    }

    handles.sort_by_key(|h| h.id());
    handles.dedup_by_key(|h| h.id());
    let mut patched = 0usize;
    let mut glass = 0usize;
    for h in handles {
        let Some(mut m) = materials.get_mut(&h) else {
            continue;
        };
        let alpha = m.base_color.alpha();
        if alpha < 0.95 {
            // Windshields / side glass / headlight lenses: keep them single sided and clearer.
            // Double-siding a blend material stacks two tint layers and fogs the whole cab view.
            m.double_sided = false;
            m.cull_mode = Some(bevy::render::render_resource::Face::Back);
            m.base_color = m.base_color.with_alpha((alpha * 0.65).clamp(0.06, 0.55));
            m.perceptual_roughness = m.perceptual_roughness.min(0.08);
            m.metallic = 0.0;
            glass += 1;
        } else if !m.double_sided {
            m.double_sided = true;
            m.cull_mode = None;
            patched += 1;
        }
    }
    info!("Cleared {glass} Bukhanka glass materials for interior visibility.");
    info!("Double-sided interior shading applied to {patched} Bukhanka materials.");
}

fn spawn_bukhanka_modules(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut registry: ResMut<BukhankaRegistry>,
) {
    // Bukhanka centered directly over the inspection pit, facing +Z toward the open double gates.
    // TRUE 100% Dynamic RigidBody with a HOLLOW cab & cargo collider so the player can physically
    // walk/climb straight inside through open front doors, side cargo door, or rear barn doors!
    let chassis_compound = Collider::compound(vec![
        // Floor pan (top surface y = 0.73 m, flush with seats, mats, doghouse & shift levers).
        (Vec3::new(0.0, 0.64, 0.0), Quat::IDENTITY, Collider::cuboid(1.78, 0.18, 4.10)),
        // Front nose bulkhead (clears dashboard at z = 1.86 m).
        (Vec3::new(0.0, 1.25, 1.98), Quat::IDENTITY, Collider::cuboid(1.76, 1.04, 0.24)),
        // Driver-side (+X) rear wall strictly behind front door opening (z = -2.04 .. +0.62).
        (Vec3::new(0.91, 1.32, -0.71), Quat::IDENTITY, Collider::cuboid(0.10, 1.18, 2.66)),
        // Passenger-side (-X) rear wall strictly behind front + side cargo doors (z = -2.04 .. -0.06).
        (Vec3::new(-0.91, 1.32, -1.05), Quat::IDENTITY, Collider::cuboid(0.10, 1.18, 1.98)),
        // Subtle doorway step-well ledges (y = 0.36 m) for smooth step-in / jump into cab & cargo bay.
        (Vec3::new(0.90, 0.36, 1.16), Quat::IDENTITY, Collider::cuboid(0.22, 0.08, 0.90)),
        (Vec3::new(-0.90, 0.36, 1.16), Quat::IDENTITY, Collider::cuboid(0.22, 0.08, 0.90)),
        (Vec3::new(-0.90, 0.36, 0.28), Quat::IDENTITY, Collider::cuboid(0.22, 0.08, 0.58)),
        (Vec3::new(0.0, 0.36, -2.06), Quat::IDENTITY, Collider::cuboid(1.30, 0.08, 0.20)),
    ]);
    let root = commands
        .spawn((
            Name::new("UAZ452_Bukhanka_Root"),
            BukhankaRoot,
            Transform::from_xyz(0.0, 0.02, 0.0),
            Visibility::Visible,
            RigidBody::Dynamic,
            chassis_compound,
            CollisionLayers::new(
                super::inventory::SimLayer::Vehicle,
                [super::inventory::SimLayer::World, super::inventory::SimLayer::Player],
            ),
            Mass(1880.0),
            CenterOfMass(Vec3::new(0.0, 0.88, 0.14)),
            AngularInertia::new(Vec3::new(2600.0, 3200.0, 1150.0)),
            LinearDamping(0.08),
            AngularDamping(0.35),
            SleepingDisabled,
        ))
        .id();
    registry.root = Some(root);

    for (module, path) in BUKHANKA_GLBS {
        let scene_handle: Handle<WorldAsset> = asset_server.load(*path);
        let vis = if *module == VehicleModule::Fasteners {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        let child = commands
            .spawn((
                Name::new(format!("Module_{module:?}")),
                ModuleSceneRoot {
                    module: *module,
                    parsed: false,
                },
                WorldAssetRoot(scene_handle),
                Transform::IDENTITY,
                vis,
            ))
            .id();
        if *module != VehicleModule::ToolsWorkshop
            && *module != VehicleModule::JackBottle5T
            && *module != VehicleModule::JackFloorTrolley
        {
            commands.entity(root).add_child(child);
        }
    }

    // Two working headlights mounted on the front face of the Bukhanka (+Z = +2.18 m).
    for (name, hx) in [("Headlight_Spot_L", -0.68_f32), ("Headlight_Spot_R", 0.68_f32)] {
        let lamp = commands
            .spawn((
                Name::new(name),
                VehicleHeadlightSpot,
                SpotLight {
                    color: Color::srgb(1.0, 0.90, 0.70),
                    intensity: 0.0,
                    range: 62.0,
                    radius: 0.14,
                    inner_angle: 0.28,
                    outer_angle: 0.62,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(hx, 0.98, 2.22).looking_at(Vec3::new(hx * 0.9, 0.35, 16.0), Vec3::Y),
            ))
            .id();
        commands.entity(root).add_child(lamp);
    }
}

fn on_module_scene_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    mut modules: Query<&mut ModuleSceneRoot>,
    children_q: Query<&Children>,
    names_q: Query<&Name>,
    parents_q: Query<&ChildOf>,
    transforms_q: Query<&Transform>,
    mesh_q: Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    meshes: Res<Assets<Mesh>>,
    std_mats: Res<Assets<StandardMaterial>>,
    mut fasteners: ResMut<FastenerLibrary>,
    mut registry: ResMut<BukhankaRegistry>,
    mut spawn_queue: ResMut<WorkshopSpawnQueue>,
) {
    let root_entity = ready.entity;
    let Ok(mut module_root) = modules.get_mut(root_entity) else {
        return;
    };
    if module_root.parsed {
        return;
    }
    let module = module_root.module;
    module_root.parsed = true;
    registry.modules_loaded += 1;

    let mut stack = vec![root_entity];
    let mut all_entities = Vec::new();
    while let Some(ent) = stack.pop() {
        all_entities.push(ent);
        if let Ok(children) = children_q.get(ent) {
            stack.extend(children.iter());
        }
    }

    if module == VehicleModule::Fasteners {
        for &ent in &all_entities {
            let Ok(name) = names_q.get(ent) else {
                continue;
            };
            if let Ok((mesh_h, mat_opt)) = mesh_q.get(ent) {
                fasteners
                    .meshes
                    .insert(name.as_str().to_owned(), mesh_h.0.clone());
                if let Some(mat_h) = mat_opt {
                    fasteners
                        .materials
                        .insert(name.as_str().to_owned(), mat_h.0.clone());
                }
            }
        }
        info!("FastenerLibrary indexed {} prototypes", fasteners.meshes.len());
        return;
    }

    // Workshop & extra Jack GLBs: route top-level Tool_*/Item_* objects (not child material primitives!)
    // to PhysicalInventoryPlugin, hide Col_* proxies, and tag articulated lid/flap/piston/arm children.
    if matches!(
        module,
        VehicleModule::ToolsWorkshop | VehicleModule::JackBottle5T | VehicleModule::JackFloorTrolley
    ) {
        for &ent in &all_entities {
            let Ok(name) = names_q.get(ent) else {
                continue;
            };
            let n = name.as_str();
            let parent_name = parents_q
                .get(ent)
                .ok()
                .and_then(|p| names_q.get(p.parent()).ok())
                .map(|pn| pn.as_str());
            let is_gltf_prim_child = parent_name
                .is_some_and(|pn| n.starts_with(pn) && n.len() > pn.len());

            if n.starts_with("Col_") {
                commands.entity(ent).insert((
                    Visibility::Hidden,
                    ParsedColliderProxy {
                        source_name: n.to_owned(),
                    },
                ));
                continue;
            }
            if is_gltf_prim_child {
                continue;
            }
            if n == "Part_Toolbox_Lid" {
                let local_rot = transforms_q.get(ent).map(|t| t.rotation).unwrap_or(Quat::IDENTITY);
                commands.entity(ent).insert(HingePart {
                    kind: HingeKind::ToolboxLid,
                    axis: Vec3::X,
                    closed_rotation: local_rot,
                    open_angle_rad: -1.65,
                    progress: 0.0,
                    is_open: false,
                });
            } else if n == "Part_Backpack_Flap" {
                let local_rot = transforms_q.get(ent).map(|t| t.rotation).unwrap_or(Quat::IDENTITY);
                commands.entity(ent).insert(HingePart {
                    kind: HingeKind::BackpackFlap,
                    axis: Vec3::X,
                    closed_rotation: local_rot,
                    open_angle_rad: -1.85,
                    progress: 0.0,
                    is_open: false,
                });
            } else if n == "Part_Jack_Piston" {
                let base_y = transforms_q.get(ent).map(|t| t.translation.y).unwrap_or(0.12);
                commands.entity(ent).insert(JackPiston {
                    base_y,
                    jack_kind: super::inventory::JackKind::Bottle2T,
                });
            } else if n == "Part_Jack_Piston_5T" {
                let base_y = transforms_q.get(ent).map(|t| t.translation.y).unwrap_or(0.225);
                commands.entity(ent).insert(JackPiston {
                    base_y,
                    jack_kind: super::inventory::JackKind::Bottle5T,
                });
            } else if n == "Part_Jack_Arm_Trolley" {
                let closed_rotation = transforms_q.get(ent).map(|t| t.rotation).unwrap_or(Quat::IDENTITY);
                commands.entity(ent).insert(JackArmPivot {
                    closed_rotation,
                    max_angle_rad: -0.68,
                });
            } else if (n.starts_with("Tool_") || n.starts_with("Item_"))
                && !n.contains("_Mesh")
                && parent_name.is_none_or(|pn| pn.starts_with("Module_") || !pn.starts_with("Tool_") && !pn.starts_with("Item_"))
            {
                spawn_queue.entities.push((n.to_owned(), ent));
            }
        }
        registry.tools_ready = true;
        info!("ToolsWorkshop queued {} physical items", spawn_queue.entities.len());
        return;
    }

    // Pass 1: Tag vehicle Part_*, Col_*, Conn_*, Harness_*, rain-reactive paint & animation markers.
    for &ent in &all_entities {
        let Ok(name) = names_q.get(ent) else {
            continue;
        };
        let n = name.as_str();
        let parent_name = parents_q
            .get(ent)
            .ok()
            .and_then(|p| names_q.get(p.parent()).ok())
            .map(|pn| pn.as_str());
        let is_gltf_prim_child = parent_name
            .is_some_and(|pn| n.starts_with(pn) && n.len() > pn.len());

        if n.starts_with("Col_") && !is_gltf_prim_child {
            commands.entity(ent).insert((
                Visibility::Hidden,
                ParsedColliderProxy {
                    source_name: n.to_owned(),
                },
            ));
            // CRITICAL: Hollow exterior shell & main engine/gearbox housings must NEVER become solid convex
            // bricks blocking interior clicks — interior seats/dash/doghouse now have tight rebuilt Col_* boxes!
            let is_hollow_blocker = n == "Col_Body_MainShell"
                || n == "Col_Drive_Gearbox_4Spd"
                || n == "Col_UMZ417_Block";
            if !is_hollow_blocker {
                if let Some(collider) = build_convex_collider(ent, &children_q, &mesh_q, &meshes) {
                    // Sensor without nested RigidBody so child Col_* move rigidly with dynamic BukhankaRoot
                    // for raycast picking WITHOUT dragging on the floor or fighting parent physics!
                    commands.entity(ent).insert((
                        Sensor,
                        CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player, super::inventory::SimLayer::Item]),
                        collider,
                    ));
                    registry.colliders_count += 1;
                }
            }
            continue;
        }

        // Tag exterior painted body meshes so rain wets them dynamically via bevy_atmos.
        if module == VehicleModule::BodyBukhanka
            && let Ok((_, Some(mat_h))) = mesh_q.get(ent)
            && let Some(mat) = std_mats.get(&mat_h.0)
            && !n.contains("Windshield")
            && !n.contains("Glass")
            && !n.contains("Needle")
            && !n.contains("FloorMat")
            && !n.contains("Seat")
        {
            commands.entity(ent).insert(RainReactiveSurface {
                base_roughness: mat.perceptual_roughness,
                base_clearcoat: mat.clearcoat,
                base_clearcoat_rough: mat.clearcoat_perceptual_roughness,
                base_color: mat.base_color.to_linear(),
            });
        }

        if is_gltf_prim_child {
            continue;
        }

        if n.starts_with("Part_") {
            let local_tf = transforms_q.get(ent).copied().unwrap_or(Transform::IDENTITY);
            let mount_parent = parents_q.get(ent).ok().map(|p| p.parent());
            commands.entity(ent).insert(DetachablePart {
                name: n.to_owned(),
                module,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg: estimate_part_mass_kg(n),
                mount_parent,
                mount_local_tf: local_tf,
            });
            registry.parts_by_name.insert(n.to_owned(), ent);
            registry.parts_count += 1;

            match n {
                "Part_UMZ417_OilPan" => registry.oil_pan_world_hint = Some(ent),
                "Part_UMZ417_Radiator" => registry.radiator_entity = Some(ent),
                "Part_Frame_FuelTank_L" => registry.fuel_tank_l = Some(ent),
                "Part_Frame_FuelTank_R" => registry.fuel_tank_r = Some(ent),
                "Part_UMZ417_Block" => registry.engine_block = Some(ent),
                "Part_Body_EngineDoghouse" => registry.doghouse = Some(ent),
                "Part_Drive_Tailpipe" => registry.tailpipe = Some(ent),
                "Part_Elec_Battery_12V" => registry.battery = Some(ent),
                _ => {}
            }

            if tag_animated_or_hinged(&mut commands, ent, n, local_tf) {
                registry.animated_tags += 1;
            }
            // Dedicated generous clickable sensor on driver seat & trim parts lacking Col_* proxies
            // (strictly on Vehicle layer, NEVER World!).
            if n == "Part_Body_Seat_Driver" {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.42, 0.55, 0.42),
                ));
            } else if n.starts_with("Part_Body_Wiper_") {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.28, 0.24, 0.14),
                ));
            } else if n.starts_with("Part_Body_Mirror_") {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.26, 0.30, 0.22),
                ));
            } else if n.starts_with("Part_Body_Headlight_") || n.starts_with("Part_Body_TurnSignal_") || n.starts_with("Part_Body_Taillight_") {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::sphere(0.14),
                ));
            } else if n == "Part_Body_GrabHandle" {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.32, 0.10, 0.10),
                ));
            } else if n.starts_with("Part_Body_FloorMat_") {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.28, 0.04, 0.56),
                ));
            } else if n.starts_with("Part_Body_SunVisor_") {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.42, 0.14, 0.08),
                ));
            } else if n == "Part_Body_RearViewMirror" || n == "Part_Elec_CabinLamp" {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::sphere(0.11),
                ));
            } else if n == "Part_Body_GloveboxLid" {
                commands.entity(ent).insert((
                    Sensor,
                    CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                    Collider::cuboid(0.48, 0.16, 0.06),
                ));
            }
            if let Some(cond_label) = consumable_condition_label(n) {
                commands.entity(ent).insert(PartCondition {
                    label: cond_label,
                    condition: 1.0,
                });
            }
        } else if n.starts_with("Conn_") {
            commands.entity(ent).insert((
                WiringConnector {
                    name: n.to_owned(),
                    circuit: classify_circuit(n),
                    connected: true,
                },
                Sensor,
                CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                Collider::sphere(0.055),
            ));
            registry.connectors_by_name.insert(n.to_owned(), ent);
            registry.connectors_count += 1;
        } else if n.starts_with("Harness_") {
            commands.entity(ent).insert(WireHarness {
                name: n.to_owned(),
                circuit: classify_circuit(n),
            });
            registry.harnesses_count += 1;
        }
    }

    // Pass 2: Parse Socket_Bolt_* and bind them to their parent DetachablePart + child bolt mesh.
    let mut part_bolts: HashMap<Entity, Vec<Entity>> = HashMap::new();
    for &ent in &all_entities {
        let Ok(name) = names_q.get(ent) else {
            continue;
        };
        let n = name.as_str();
        if !n.starts_with("Socket_Bolt_") {
            continue;
        }
        let wrench_mm = parse_wrench_mm(n);
        let parent_part = find_ancestor_part(ent, &parents_q, &names_q);
        let bolt_entity = children_q.get(ent).ok().and_then(|chs| chs.iter().next());
        let bolt_rest_tf = bolt_entity
            .and_then(|be| transforms_q.get(be).ok())
            .copied()
            .unwrap_or(Transform::IDENTITY);
        let is_wheel_lug = parse_wheel_corner(n);
        let is_hose_clamp = n.contains("Clamp") || n.contains("Hose");

        commands.entity(ent).insert((
            BoltSocket {
                name: n.to_owned(),
                wrench_mm,
                tightness: 1.0,
                bolt_entity,
                rest_local_pos: bolt_rest_tf.translation,
                rest_local_rot: bolt_rest_tf.rotation,
                parent_part,
                is_wheel_lug,
                is_hose_clamp,
            },
            Sensor,
            CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
            Collider::sphere(0.042),
        ));

        if let Some(part_ent) = parent_part {
            part_bolts.entry(part_ent).or_default().push(ent);
        }
        registry.sockets_by_name.insert(n.to_owned(), ent);
        registry.sockets_count += 1;
    }

    if !part_bolts.is_empty() {
        let mut updates = part_bolts;
        commands.queue(move |world: &mut World| {
            for (part_ent, bolts) in updates.drain() {
                if let Some(mut part) = world.get_mut::<DetachablePart>(part_ent) {
                    part.required_bolts.extend(bolts);
                }
            }
        });
    }

    if registry.modules_loaded >= 6 {
        registry.vehicle_ready = true;
    }

    info!(
        "Parsed {:?}: parts={} sockets={} colliders={} conns={} harnesses={}",
        module,
        registry.parts_count,
        registry.sockets_count,
        registry.colliders_count,
        registry.connectors_count,
        registry.harnesses_count,
    );
}

pub fn build_convex_collider(
    ent: Entity,
    children_q: &Query<&Children>,
    mesh_q: &Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    meshes: &Assets<Mesh>,
) -> Option<Collider> {
    if let Ok((mesh_h, _)) = mesh_q.get(ent)
        && let Some(mesh) = meshes.get(&mesh_h.0)
        && let Some(col) = Collider::convex_hull_from_mesh(mesh)
    {
        return Some(col);
    }
    if let Ok(children) = children_q.get(ent) {
        for child in children.iter() {
            if let Ok((mesh_h, _)) = mesh_q.get(child)
                && let Some(mesh) = meshes.get(&mesh_h.0)
                && let Some(col) = Collider::convex_hull_from_mesh(mesh)
            {
                return Some(col);
            }
        }
    }
    None
}

fn find_ancestor_part(
    mut ent: Entity,
    parents_q: &Query<&ChildOf>,
    names_q: &Query<&Name>,
) -> Option<Entity> {
    while let Ok(parent) = parents_q.get(ent) {
        let p = parent.parent();
        if let Ok(name) = names_q.get(p)
            && name.as_str().starts_with("Part_")
        {
            return Some(p);
        }
        ent = p;
    }
    None
}

fn parse_wheel_corner(n: &str) -> Option<WheelCorner> {
    if !(n.contains("Lug") || n.contains("Wheel")) {
        return None;
    }
    if n.contains("_FL") {
        Some(WheelCorner::FrontLeft)
    } else if n.contains("_FR") {
        Some(WheelCorner::FrontRight)
    } else if n.contains("_RL") {
        Some(WheelCorner::RearLeft)
    } else if n.contains("_RR") {
        Some(WheelCorner::RearRight)
    } else {
        None
    }
}

fn parse_wrench_mm(socket_name: &str) -> u8 {
    if socket_name.contains("M6") {
        10
    } else if socket_name.contains("M8") {
        13
    } else if socket_name.contains("M10") {
        17
    } else if socket_name.contains("M12") || socket_name.contains("UBolt") {
        19
    } else if socket_name.contains("Lug") || socket_name.contains("M14") {
        21
    } else {
        13
    }
}

fn classify_circuit(name: &str) -> &'static str {
    if name.contains("HV") || name.contains("Spark") || name.contains("Dist") || name.contains("Coil") {
        "Ignition HV/LT"
    } else if name.contains("Battery") || name.contains("Starter") {
        "Starter / 12V Power"
    } else if name.contains("Alt") || name.contains("Charging") {
        "Charging"
    } else if name.contains("Headlight") || name.contains("Turn") || name.contains("FrontLights") {
        "Front Lighting"
    } else if name.contains("Tail") || name.contains("Fuel") || name.contains("Rear") {
        "Rear & Fuel"
    } else {
        "Chassis Harness"
    }
}

fn estimate_part_mass_kg(name: &str) -> f32 {
    if name.contains("MainShell") {
        620.0
    } else if name.contains("Frame_Ladder") {
        210.0
    } else if name.contains("Axle_") {
        95.0
    } else if name.contains("Block") {
        38.0
    } else if name.contains("Gearbox") || name.contains("TransferCase") {
        42.0
    } else if name.contains("Wheel_") {
        28.0
    } else if name.contains("FuelTank") || name.contains("Fuel_Tank") {
        18.0
    } else if name.contains("Battery") {
        17.5
    } else if name.contains("CylinderHead") {
        14.0
    } else if name.contains("Radiator") && !name.contains("Hose") {
        12.5
    } else if name.contains("Door") {
        22.0
    } else if name.contains("Seat_") {
        16.0
    } else if name.contains("EngineDoghouse") {
        9.5
    } else if name.contains("SparkPlug") {
        0.12
    } else if name.contains("V_Belt") {
        0.28
    } else if name.contains("OilFilter") {
        0.65
    } else if name.contains("Carburetor") {
        3.2
    } else {
        4.0
    }
}

fn tag_animated_or_hinged(
    commands: &mut Commands,
    ent: Entity,
    name: &str,
    local_tf: Transform,
) -> bool {
    let local_rot = local_tf.rotation;
    match name {
        "Part_Needle_Speed" | "Part_Needle_Speedo" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Speedo,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Needle_Temp" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Temp,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Needle_Oil" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Oil,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Needle_Amp" | "Part_Needle_Ammeter" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Ammeter,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Needle_Fuel" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Fuel,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Wheel_Rim_FL" | "Part_Wheel_FL" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::FrontLeft,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_FR" | "Part_Wheel_FR" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::FrontRight,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_RL" | "Part_Wheel_RL" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::RearLeft,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_RR" | "Part_Wheel_RR" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::RearRight,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Drive_FrontDriveshaft" => {
            commands.entity(ent).insert(AnimDriveshaft {
                is_front: true,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Drive_RearDriveshaft" => {
            commands.entity(ent).insert(AnimDriveshaft {
                is_front: false,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_UMZ417_CoolingFan" => {
            commands.entity(ent).insert(AnimCoolingFan {
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Body_SteeringWheel" => {
            commands.entity(ent).insert(AnimSteeringWheel {
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Drive_GearLever" => {
            commands.entity(ent).insert(AnimLever {
                kind: LeverKind::MainGear,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Drive_TransferLever_4WD" => {
            commands.entity(ent).insert(AnimLever {
                kind: LeverKind::Transfer4wd,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Drive_TransferLever_LowRange" => {
            commands.entity(ent).insert(AnimLever {
                kind: LeverKind::TransferLowRange,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Lever_Handbrake" | "Part_Body_HandbrakeLever" => {
            commands.entity(ent).insert(AnimLever {
                kind: LeverKind::Handbrake,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Body_Door_FL" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::DoorFL,
                axis: Vec3::Y,
                closed_rotation: local_rot,
                open_angle_rad: 1.22,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_Door_FR" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::DoorFR,
                axis: Vec3::Y,
                closed_rotation: local_rot,
                open_angle_rad: -1.22,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_CargoDoor_R" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::CargoDoorR,
                axis: Vec3::Y,
                closed_rotation: local_rot,
                open_angle_rad: 1.40,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_RearDoor_L" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::RearDoorL,
                axis: Vec3::Y,
                closed_rotation: local_rot,
                open_angle_rad: 1.85,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_RearDoor_R" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::RearDoorR,
                axis: Vec3::Y,
                closed_rotation: local_rot,
                open_angle_rad: -1.85,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_EngineDoghouse" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::EngineDoghouse,
                axis: Vec3::X,
                closed_rotation: local_rot,
                open_angle_rad: 0.95,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_GloveboxLid" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::GloveboxLid,
                axis: Vec3::X,
                closed_rotation: local_rot,
                open_angle_rad: 1.42,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_Wiper_L" => {
            commands.entity(ent).insert(AnimWiper {
                is_left: true,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Body_Wiper_R" => {
            commands.entity(ent).insert(AnimWiper {
                is_left: false,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Pedal_Clutch" => {
            commands.entity(ent).insert(AnimPedal {
                kind: PedalKind::Clutch,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Pedal_Brake" => {
            commands.entity(ent).insert(AnimPedal {
                kind: PedalKind::Brake,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Pedal_Gas" => {
            commands.entity(ent).insert(AnimPedal {
                kind: PedalKind::Gas,
                rest_rotation: local_rot,
            });
            true
        }
        "Part_Switch_IgnitionKey" => tag_cab_ctrl(commands, ent, CabControlKind::IgnitionKey, local_tf),
        "Part_Switch_Headlights" => tag_cab_ctrl(commands, ent, CabControlKind::HeadlightsSwitch, local_tf),
        "Part_Switch_Wipers" => tag_cab_ctrl(commands, ent, CabControlKind::WipersSwitch, local_tf),
        "Part_Switch_HeaterFan" => tag_cab_ctrl(commands, ent, CabControlKind::HeaterFanSwitch, local_tf),
        "Part_Switch_CabinLight" => tag_cab_ctrl(commands, ent, CabControlKind::CabinLightSwitch, local_tf),
        "Part_Lever_Choke" => tag_cab_ctrl(commands, ent, CabControlKind::ChokeLever, local_tf),
        "Part_Lever_FuelTankSelector" => tag_cab_ctrl(commands, ent, CabControlKind::FuelTankSelector, local_tf),
        "Part_Door_WindowCrank_L" => tag_cab_ctrl(commands, ent, CabControlKind::WindowCrankL, local_tf),
        "Part_Door_WindowCrank_R" => tag_cab_ctrl(commands, ent, CabControlKind::WindowCrankR, local_tf),
        "Part_Doghouse_Latch_1" => tag_cab_ctrl(commands, ent, CabControlKind::DoghouseLatch(1), local_tf),
        "Part_Doghouse_Latch_2" => tag_cab_ctrl(commands, ent, CabControlKind::DoghouseLatch(2), local_tf),
        "Part_Doghouse_Latch_3" => tag_cab_ctrl(commands, ent, CabControlKind::DoghouseLatch(3), local_tf),
        "Part_Doghouse_Latch_4" => tag_cab_ctrl(commands, ent, CabControlKind::DoghouseLatch(4), local_tf),
        _ => false,
    }
}

fn tag_cab_ctrl(commands: &mut Commands, ent: Entity, kind: CabControlKind, local_tf: Transform) -> bool {
    commands.entity(ent).insert((
        CabControl {
            kind,
            rest_pos: local_tf.translation,
            rest_rot: local_tf.rotation,
        },
        Sensor,
        CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
        Collider::sphere(0.045),
    ));
    true
}

fn consumable_condition_label(name: &str) -> Option<&'static str> {
    match name {
        "Part_UMZ417_AirFilter_Element" => Some("Air Filter Element"),
        "Part_UMZ417_OilFilter_Cartridge" => Some("Oil Filter Cartridge"),
        "Part_UMZ417_FuelFilter" => Some("Inline Fuel Filter"),
        "Part_UMZ417_DistributorRotor" => Some("Distributor Rotor"),
        "Part_UMZ417_V_Belt" => Some("Alternator/Fan V-Belt"),
        n if n.starts_with("Part_UMZ417_SparkPlug_") => Some("Spark Plug"),
        "Part_Drive_InputShaft" => Some("Input Shaft"),
        "Part_Drive_CounterShaft" => Some("Countershaft"),
        "Part_Drive_OutputShaft" => Some("Output Shaft"),
        "Part_Drive_Bearing_Front" => Some("Front Bearing"),
        "Part_Drive_Bearing_Rear" => Some("Rear Bearing"),
        "Part_Drive_ThrowoutBearing" => Some("Throwout Bearing"),
        "Part_Drive_Gear_1st" => Some("1st Gear"),
        "Part_Drive_Gear_2nd" => Some("2nd Gear"),
        "Part_Drive_Gear_3rd" => Some("3rd Gear"),
        "Part_Drive_Gear_Reverse" => Some("Reverse Gear"),
        "Part_Drive_Synchro_1_2" => Some("1-2 Synchronizer"),
        "Part_Drive_Synchro_3_4" => Some("3-4 Synchronizer"),
        _ => None,
    }
}
