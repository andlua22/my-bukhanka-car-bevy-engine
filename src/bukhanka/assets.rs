use avian3d::prelude::*;
use bevy::asset::LoadState;
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use super::atmos_weather::RainReactiveSurface;
use super::body_layout;
use super::cargo::spawn_cargo_bay;
use super::cab_controls::{AnimPedal, AnimWiper, CabControl, CabControlKind, PedalKind};
use super::gearbox_sim::{GEARBOX_INTERNAL_PARTS, meant_by_a_bare_hand, PartCondition};
use super::i18n::LocKey;
use super::part_spec::part_mass_kg;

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
    pub fn key(self) -> LocKey {
        match self {
            Self::Fasteners => LocKey::PartModuleFasteners,
            Self::FrameSuspension => LocKey::PartModuleFrame,
            Self::EngineUmz417 => LocKey::PartModuleEngine,
            Self::TransmissionDrivetrain => LocKey::PartModuleDrivetrain,
            Self::BodyBukhanka => LocKey::PartModuleBody,
            Self::WiringElectrical => LocKey::PartModuleWiring,
            Self::ToolsWorkshop => LocKey::PartModuleTools,
            Self::JackBottle5T => LocKey::PartModuleBottleJack,
            Self::JackFloorTrolley => LocKey::PartModuleTrolleyJack,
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
    /// False while the bolt is out: the socket is an empty hole.
    pub occupied: bool,
    pub bolt_entity: Option<Entity>,
    pub rest_local_pos: Vec3,
    pub rest_local_rot: Quat,
    pub parent_part: Option<Entity>,
    pub is_wheel_lug: Option<WheelCorner>,
    pub is_hose_clamp: bool,
}

impl BoltSocket {
    /// Sockets and bolts of one size go together.
    pub fn size(&self) -> u8 {
        self.wrench_mm
    }
}

/// Electrical connector / plug parsed from `Conn_*`.
#[derive(Component, Debug, Clone)]
pub struct WiringConnector {
    pub name: String,
    pub circuit: LocKey,
}

/// Wire harness bundle parsed from `Harness_*`.
#[derive(Component, Debug, Clone)]
pub struct WireHarness {
    pub name: String,
    pub circuit: LocKey,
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
    /// Smoothed position on the scale, `0..=1`.
    pub shown: f32,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum WheelCorner {
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
}

impl WheelCorner {
    pub fn key(self) -> LocKey {
        match self {
            Self::FrontLeft => LocKey::PartWheelFrontLeft,
            Self::FrontRight => LocKey::PartWheelFrontRight,
            Self::RearLeft => LocKey::PartWheelRearLeft,
            Self::RearRight => LocKey::PartWheelRearRight,
        }
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimDriveshaft {
    pub is_front: bool,
    /// Turned angle about its own axis.
    pub angle: f32,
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
    /// Rest pose is the deployed table, "open" is folded up.
    FoldingTable,
}

/// Child mesh that turns about its own X axis as the hinge of its parent moves.
#[derive(Component, Debug, Clone, Copy)]
pub struct HingeFollower {
    /// Angle at the parent's full travel.
    pub angle_rad: f32,
    pub closed_rotation: Quat,
}

/// Extending stage of `Tool_BottleJack` (2T) or `Tool_BottleJack_5T` (5T): the inner piston, which
/// carries the saddle, or the sleeve around it.
#[derive(Component, Debug, Clone, Copy)]
pub struct JackStage {
    pub base_y: f32,
    pub jack_kind: super::inventory::JackKind,
    /// Share of the saddle's lift that this stage rises.
    pub travel: f32,
}

fn jack_stage(name: &str) -> Option<(super::inventory::JackKind, f32)> {
    use super::inventory::JackKind::{Bottle2T, Bottle5T};
    match name {
        "Part_Jack_Piston" => Some((Bottle2T, 1.0)),
        "Part_Jack_Sleeve" => Some((Bottle2T, 0.5)),
        "Part_Jack_Piston_5T" => Some((Bottle5T, 1.0)),
        "Part_Jack_Sleeve_5T" => Some((Bottle5T, 0.5)),
        _ => None,
    }
}

/// Pivoting steel lifting arm child on `Tool_FloorJack_Trolley`.
#[derive(Component, Debug, Clone, Copy)]
pub struct JackArmPivot {
    pub closed_rotation: Quat,
    pub max_angle_rad: f32,
}

/// Headlight emitter tag populated for working `L` key headlights.
#[derive(Component)]
pub struct VehicleHeadlightSpot {
    /// `Anchor_*` empty at the lens.
    pub anchor: &'static str,
    /// Design position of the lens (vehicle space) for a body without anchors.
    pub fallback: Vec3,
}

/// `Anchor_*` empty exported with the body: a point the game code reads instead of a hard-coded offset.
#[derive(Debug, Clone, Copy)]
pub struct VehicleAnchor {
    pub entity: Entity,
    /// Translation relative to the node it is parented to (its door or lamp).
    pub local: Vec3,
    /// Translation in vehicle space with every door closed, as exported.
    pub vehicle: Vec3,
}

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
    pub anchors_by_name: HashMap<String, VehicleAnchor>,
    /// Mesh bounds centre of every `Part_*` in vehicle space, as exported.
    pub part_centers: HashMap<String, Vec3>,
    /// Vehicle modules (01..05) parsed so far.
    pub vehicle_modules_parsed: usize,
    pub vehicle_ready: bool,
    pub tools_ready: bool,
    /// GLB files that could not be loaded. `vehicle_ready` stays false if one of them is part of the van.
    pub failed_files: Vec<&'static str>,
    pub oil_pan_world_hint: Option<Entity>,
    pub radiator_entity: Option<Entity>,
    pub fuel_tank_l: Option<Entity>,
    pub fuel_tank_r: Option<Entity>,
    pub engine_block: Option<Entity>,
    pub doghouse: Option<Entity>,
    pub tailpipe: Option<Entity>,
    pub battery: Option<Entity>,
    /// Anchor names already reported as missing.
    missing_anchors: Mutex<HashSet<String>>,
}

impl BukhankaRegistry {
    /// Vehicle-space position of an `Anchor_*` empty, or `fallback` when the body was exported
    /// without it. A missing anchor is logged once.
    pub fn anchor_or(&self, name: &str, fallback: Vec3) -> Vec3 {
        if let Some(anchor) = self.anchors_by_name.get(name) {
            return anchor.vehicle;
        }
        let mut missing = self.missing_anchors.lock().unwrap_or_else(|e| e.into_inner());
        if missing.insert(name.to_owned()) {
            warn!("{name} is not in the loaded GLBs, using the design position {fallback}");
        }
        fallback
    }
}

/// Frame, engine, drivetrain, body and wiring: the modules that make up the vehicle.
const VEHICLE_MODULE_COUNT: usize = 5;

/// Plugin that loads all 7 `.glb` files (`00`..`06`) and parses Blender node names into Bevy ECS.
pub struct BukhankaAssetPlugin;

impl Plugin for BukhankaAssetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FastenerLibrary>()
            .init_resource::<BukhankaRegistry>()
            .init_resource::<WorkshopSpawnQueue>()
            .add_systems(Startup, spawn_bukhanka_modules)
            .add_systems(
                Update,
                (
                    report_failed_modules,
                    make_vehicle_skins_double_sided,
                    shut_enclosed_proxies,
                    place_headlight_spots,
                    body_layout::sync_doorway_colliders,
                ),
            )
            .add_observer(on_module_scene_ready);
    }
}

/// Logs each GLB that fails to load, once, and keeps its name for the loading screen.
fn report_failed_modules(
    asset_server: Res<AssetServer>,
    roots_q: Query<(&ModuleSceneRoot, &WorldAssetRoot)>,
    mut registry: ResMut<BukhankaRegistry>,
) {
    for (root, scene) in &roots_q {
        if root.parsed {
            continue;
        }
        let LoadState::Failed(err) = asset_server.load_state(&scene.0) else {
            continue;
        };
        let Some((_, path)) = BUKHANKA_GLBS.iter().find(|(module, _)| *module == root.module) else {
            continue;
        };
        let file = path.split('#').next().unwrap_or(path);
        if !registry.failed_files.contains(&file) {
            error!("Could not load {file} ({:?}): {err}", root.module);
            registry.failed_files.push(file);
        }
    }
}

/// Parts shut inside an engine cover, and the covers that must all be on to hide them. The ray
/// looks past the block, so nothing else would keep them from the crosshair.
pub(crate) const ENCLOSED_ENGINE_PARTS: &[(&str, &[&str])] = &[
    ("Part_UMZ417_Flywheel", &["Part_Drive_Bellhousing"]),
    ("Part_UMZ417_Crankshaft", &["Part_UMZ417_OilPan"]),
    ("Part_UMZ417_ConRod_1", &["Part_UMZ417_OilPan"]),
    ("Part_UMZ417_ConRod_2", &["Part_UMZ417_OilPan"]),
    ("Part_UMZ417_ConRod_3", &["Part_UMZ417_OilPan"]),
    ("Part_UMZ417_ConRod_4", &["Part_UMZ417_OilPan"]),
    ("Part_UMZ417_Piston_1", &["Part_UMZ417_CylinderHead", "Part_UMZ417_OilPan"]),
    ("Part_UMZ417_Piston_2", &["Part_UMZ417_CylinderHead", "Part_UMZ417_OilPan"]),
    ("Part_UMZ417_Piston_3", &["Part_UMZ417_CylinderHead", "Part_UMZ417_OilPan"]),
    ("Part_UMZ417_Piston_4", &["Part_UMZ417_CylinderHead", "Part_UMZ417_OilPan"]),
    ("Part_UMZ417_HeadGasket", &["Part_UMZ417_CylinderHead"]),
    ("Part_UMZ417_RockerShaft", &["Part_UMZ417_ValveCover"]),
    ("Part_UMZ417_DistributorRotor", &["Part_UMZ417_DistributorCap"]),
];

/// The nut at the front end of the crankshaft, ahead of the oil pan.
const CRANK_PULLEY_NUT: &str = "Socket_Bolt_M12_CrankPulley_01";

/// Switches off the proxy and bolt sockets of a mounted part while what encloses it is mounted too,
/// so that gearbox and engine internals are not picked through their housing. A part off the van
/// keeps its proxy, and its sockets stay as `detach` left them.
pub(crate) fn shut_enclosed_proxies(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    parts_q: Query<&DetachablePart>,
    children_q: Query<&Children>,
    proxies_q: Query<Has<ColliderDisabled>, With<ParsedColliderProxy>>,
    sockets_q: Query<(&BoltSocket, Has<ColliderDisabled>)>,
    tucked_q: Query<(), With<super::storage::Tucked>>,
) {
    let part = |name: &str| registry.parts_by_name.get(name).copied();
    let mounted = |name: &str| part(name).and_then(|e| parts_q.get(e).ok()).is_some_and(|p| p.installed);
    let gearbox = GEARBOX_INTERNAL_PARTS.iter().map(|&n| (n, &["Part_Drive_Gearbox_TopCover"][..]));
    let inside = gearbox
        .chain(ENCLOSED_ENGINE_PARTS.iter().copied())
        .map(|(name, covers)| (name, mounted(name) && covers.iter().all(|c| mounted(c))));
    // The gearbox case is a box around all that is in it: it takes the ray once they are out.
    const CASE: &str = "Part_Drive_Gearbox_4Spd";
    let state = |n: &str| part(n).and_then(|e| parts_q.get(e).ok()).map(|p| p.installed);
    let case = (CASE, mounted(CASE) && !meant_by_a_bare_hand(CASE, state, |_| true));
    for (name, shut) in inside.clone() {
        let Some(fitted) = part(name).and_then(|e| parts_q.get(e).ok()).filter(|p| p.installed) else {
            continue;
        };
        for &socket in &fitted.required_bolts {
            let Ok((bolt, disabled)) = sockets_q.get(socket) else { continue };
            let shut = shut && bolt.name != CRANK_PULLEY_NUT;
            if disabled != shut {
                if shut {
                    commands.entity(socket).insert(ColliderDisabled);
                } else {
                    commands.entity(socket).remove::<ColliderDisabled>();
                }
            }
        }
    }
    for (name, shut) in inside.chain([case]) {
        // A part that is packed away stays off altogether.
        let Some(children) = part(name).filter(|&e| !tucked_q.contains(e)).and_then(|e| children_q.get(e).ok()) else {
            continue;
        };
        // A proxy is a node, and its primitive child may carry a collider of its own.
        let proxies = children.iter().filter(|&c| proxies_q.contains(c));
        let prims = proxies.clone().filter_map(|c| children_q.get(c).ok()).flat_map(|c| c.iter());
        for ent in proxies.chain(prims) {
            if proxies_q.get(ent).is_ok_and(|disabled| disabled != shut) {
                if shut {
                    commands.entity(ent).insert(ColliderDisabled);
                } else {
                    commands.entity(ent).remove::<ColliderDisabled>();
                }
            }
        }
    }
}

/// The Bukhanka body/doors/dashboard are thin single-surface panels. Without double-sided shading
/// the cab reads as a hollow see-through shell from the driver seat: skylight and brick walls leak
/// straight through the roof and door cards. Runs once, right after the GLB parse finishes.
pub(crate) fn make_vehicle_skins_double_sided(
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
    let root = commands
        .spawn((
            Name::new("UAZ452_Bukhanka_Root"),
            BukhankaRoot,
            Transform::from_xyz(0.0, 0.02, 0.0),
            Visibility::Visible,
            RigidBody::Dynamic,
            body_layout::chassis_collider(),
            CollisionLayers::new(
                super::inventory::SimLayer::Vehicle,
                [
                    super::inventory::SimLayer::World,
                    super::inventory::SimLayer::Player,
                    super::inventory::SimLayer::Item,
                ],
            ),
            // `vehicle_mass` alone says what the van weighs; its colliders must not add to it.
            (
                Mass(1880.0),
                CenterOfMass(Vec3::new(0.0, 0.88, 0.14)),
                AngularInertia::new(Vec3::new(2600.0, 3200.0, 1150.0)),
                NoAutoMass,
                NoAutoCenterOfMass,
                NoAutoAngularInertia,
            ),
            // Smooth between the 60 Hz steps on faster screens.
            TransformInterpolation,
            LinearDamping(0.08),
            AngularDamping(0.35),
            SleepingDisabled,
        ))
        .id();
    registry.root = Some(root);
    for collider in body_layout::doorway_colliders() {
        commands.spawn((collider, ChildOf(root)));
    }
    commands.spawn((body_layout::partition_collider(), ChildOf(root)));
    spawn_cargo_bay(&mut commands, root);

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

    // Two working headlights. `place_headlight_spots` moves them onto the lamp anchors after loading.
    for (name, anchor, fallback) in [
        ("Headlight_Spot_L", "Anchor_Headlight_L", body_layout::HEADLIGHT_L),
        ("Headlight_Spot_R", "Anchor_Headlight_R", body_layout::HEADLIGHT_R),
    ] {
        let lamp = commands
            .spawn((
                Name::new(name),
                VehicleHeadlightSpot { anchor, fallback },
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
                headlight_pose(fallback),
            ))
            .id();
        commands.entity(root).add_child(lamp);
    }
}

/// Beam origin just ahead of the lens, dipped to hit the road 14 m ahead.
fn headlight_pose(lens: Vec3) -> Transform {
    Transform::from_translation(lens + Vec3::Z * 0.06)
        .looking_at(Vec3::new(lens.x * 0.9, 0.35, 16.0), Vec3::Y)
}

/// Moves the headlight beams onto the exported lamp anchors. Runs once, after the GLB parse.
fn place_headlight_spots(
    registry: Res<BukhankaRegistry>,
    mut spots_q: Query<(&VehicleHeadlightSpot, &mut Transform)>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    *done = true;
    for (spot, mut tf) in &mut spots_q {
        *tf = headlight_pose(registry.anchor_or(spot.anchor, spot.fallback));
    }
}

pub(crate) fn on_module_scene_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    mut modules: Query<&mut ModuleSceneRoot>,
    children_q: Query<&Children>,
    names_q: Query<&Name>,
    parents_q: Query<&ChildOf>,
    transforms_q: Query<&Transform>,
    mesh_q: Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    aabb_q: Query<&Aabb>,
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
            } else if let Some((jack_kind, travel)) = jack_stage(n) {
                let base_y = transforms_q.get(ent).map_or(0.0, |t| t.translation.y);
                commands.entity(ent).insert(JackStage { base_y, jack_kind, travel });
            } else if n.starts_with("Part_FluidLevel_") {
                // Hidden until `update_fluid_levels` has seen how full its container is.
                commands.entity(ent).insert((super::fluids::FluidLevelSurface, Visibility::Hidden));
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
            // CRITICAL: the hollow exterior shell must NEVER become a solid convex brick blocking
            // interior clicks — interior seats/dash/doghouse now have tight rebuilt Col_* boxes!
            // The block's box does cover what is bolted to it: the crosshair ray looks past it.
            let is_hollow_blocker = n == "Col_Body_MainShell";
            // The windscreen is picked by its triangles: its bowed glass leaves the space behind it
            // free, a hull would not.
            // The frame's proxy is one box round the whole ladder and everything inside it, so the
            // frame is picked by its triangles too: what shows between its rails can be reached.
            if !is_hollow_blocker && n != "Col_Body_Windshield" && n != "Col_Frame_Ladder" {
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
                mass_kg: part_mass_kg(n),
                mount_parent,
                mount_local_tf: local_tf,
            });
            registry.parts_by_name.insert(n.to_owned(), ent);
            if let Some(center) = part_bounds_center(ent, n, &children_q, &names_q, &aabb_q) {
                let part_tf = vehicle_transform(ent, root_entity, &parents_q, &transforms_q);
                registry.part_centers.insert(n.to_owned(), part_tf.transform_point(center));
            }
            registry.parts_count += 1;

            match n {
                "Part_UMZ417_OilPan" => registry.oil_pan_world_hint = Some(ent),
                "Part_UMZ417_Radiator" => registry.radiator_entity = Some(ent),
                "Part_Fuel_Tank_Left" => registry.fuel_tank_l = Some(ent),
                "Part_Fuel_Tank_Right" => registry.fuel_tank_r = Some(ent),
                "Part_UMZ417_Block" => registry.engine_block = Some(ent),
                "Part_Body_EngineDoghouse" => registry.doghouse = Some(ent),
                "Part_Drive_Tailpipe" => registry.tailpipe = Some(ent),
                "Part_Elec_Battery_12V" => registry.battery = Some(ent),
                _ => {}
            }

            if tag_animated_or_hinged(&mut commands, ent, n, local_tf) {
                registry.animated_tags += 1;
            }
            // Every other part is picked by its `Col_*` proxy. The windscreen uses its triangles (see
            // above); door panes and the table do so too when the body has no proxy for them.
            let has_proxy = children_q.get(ent).is_ok_and(|chs| {
                chs.iter().any(|c| names_q.get(c).is_ok_and(|cn| cn.as_str().starts_with("Col_")))
            });
            if (n == "Part_Body_Windshield"
                || PICKED_BY_SHAPE.contains(&n)
                || (!has_proxy && (n == "Part_Body_FoldingTable" || n.starts_with("Part_Door_Glass_"))))
                && let Some(collider) = build_mesh_collider(ent, n, &children_q, &names_q, &mesh_q, &meshes)
            {
                spawn_pick_child(&mut commands, ent, n, collider);
            }
            if let Some(cond_label) = consumable_condition_label(n) {
                commands.entity(ent).insert(PartCondition {
                    label: cond_label,
                    condition: 1.0,
                });
            }
        } else if n == "Leg_FoldingTable" {
            commands.entity(ent).insert(HingeFollower {
                angle_rad: -1.57,
                closed_rotation: transforms_q.get(ent).map_or(Quat::IDENTITY, |t| t.rotation),
            });
        } else if n.starts_with("Conn_") {
            commands.entity(ent).insert((
                WiringConnector {
                    name: n.to_owned(),
                    circuit: classify_circuit(n),
                },
                Sensor,
                CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
                Collider::sphere(0.055),
            ));
            registry.connectors_by_name.insert(n.to_owned(), ent);
            registry.connectors_count += 1;
        } else if n.starts_with("Anchor_") {
            registry.anchors_by_name.insert(
                n.to_owned(),
                VehicleAnchor {
                    entity: ent,
                    local: transforms_q.get(ent).map_or(Vec3::ZERO, |t| t.translation),
                    vehicle: vehicle_transform(ent, root_entity, &parents_q, &transforms_q).translation,
                },
            );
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
                occupied: true,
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
            // The screws that hold a switch or latch do not turn with it: hang their sockets on the
            // panel behind it. The control still owns them.
            if names_q.get(part_ent).is_ok_and(|n| cab_control_kind(n.as_str()).is_some())
                && parents_q.get(ent).is_ok_and(|p| p.parent() == part_ent)
                && let Ok(panel) = parents_q.get(part_ent)
            {
                let at = transforms_q.get(part_ent).copied().unwrap_or_default()
                    * transforms_q.get(ent).copied().unwrap_or_default();
                commands.entity(ent).insert((ChildOf(panel.parent()), at));
            }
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

    // Count vehicle modules only: tools and jacks load in any order and say nothing about the body.
    registry.vehicle_modules_parsed += 1;
    if registry.vehicle_modules_parsed >= VEHICLE_MODULE_COUNT {
        registry.vehicle_ready = true;
    }

    info!(
        "Parsed {:?}: parts={} sockets={} colliders={} conns={} harnesses={} anchors={}",
        module,
        registry.parts_count,
        registry.sockets_count,
        registry.colliders_count,
        registry.connectors_count,
        registry.harnesses_count,
        registry.anchors_by_name.len(),
    );
}

/// Pick volume made from a part's own triangles. It is a child like a `Col_*` proxy, so that a
/// refitted part loses the box it had as a loose item.
fn spawn_pick_child(commands: &mut Commands, part: Entity, name: &str, collider: Collider) {
    commands.spawn((
        Name::new(format!("Pick_{name}")),
        ParsedColliderProxy { source_name: name.to_owned() },
        Sensor,
        CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
        collider,
        ColliderDensity(0.0),
        Transform::IDENTITY,
        ChildOf(part),
    ));
}

/// Transform of a loaded node in vehicle space. Module scene roots sit at the vehicle origin.
fn vehicle_transform(
    ent: Entity,
    module_root: Entity,
    parents_q: &Query<&ChildOf>,
    transforms_q: &Query<&Transform>,
) -> Transform {
    let mut tf = Transform::IDENTITY;
    let mut cur = ent;
    while cur != module_root {
        tf = transforms_q.get(cur).copied().unwrap_or_default() * tf;
        match parents_q.get(cur) {
            Ok(p) => cur = p.parent(),
            Err(_) => break,
        }
    }
    tf
}

/// Centre of a part's own mesh bounds in its local space. Nested parts, bolts and colliders are not
/// counted: only the primitives, which the glTF loader names `<part>.<material>`.
fn part_bounds_center(
    ent: Entity,
    name: &str,
    children_q: &Query<&Children>,
    names_q: &Query<&Name>,
    aabb_q: &Query<&Aabb>,
) -> Option<Vec3> {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for child in children_q.get(ent).ok()?.iter() {
        if names_q.get(child).is_ok_and(|n| n.as_str().starts_with(name))
            && let Ok(aabb) = aabb_q.get(child)
        {
            lo = lo.min(aabb.min().into());
            hi = hi.max(aabb.max().into());
        }
    }
    (lo.x <= hi.x).then(|| (lo + hi) * 0.5)
}

/// Parts whose `Col_*` box leaves much of them out, or, for the frame, covers far more than it:
/// the crosshair also takes them by their triangles.
const PICKED_BY_SHAPE: &[&str] = &[
    "Part_Frame_Ladder",
    "Part_Drive_ShiftLinkage",
    "Part_Drive_GearLever",
    "Part_Drive_TransferLever_4WD",
    "Part_Drive_TransferLever_LowRange",
    "Part_Body_SteeringColumn",
    "Part_Body_RadiatorShroud",
    "Part_Body_Bumper_Front",
];

/// Triangle collider from all primitives of a part, which the glTF loader names `<part>.<material>`.
fn build_mesh_collider(
    ent: Entity,
    name: &str,
    children_q: &Query<&Children>,
    names_q: &Query<&Name>,
    mesh_q: &Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    meshes: &Assets<Mesh>,
) -> Option<Collider> {
    let mut points: Vec<Vec3> = Vec::new();
    for child in children_q.get(ent).ok()?.iter() {
        if names_q.get(child).is_ok_and(|n| n.as_str().starts_with(name))
            && let Ok((mesh_h, _)) = mesh_q.get(child)
            && let Some(mesh) = meshes.get(&mesh_h.0)
            && let Ok(triangles) = mesh.triangles()
        {
            points.extend(triangles.flat_map(|t| t.vertices));
        }
    }
    let indices = (0..points.len() as u32 / 3).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
    Collider::try_trimesh(points, indices).ok()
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

pub(crate) fn parse_wrench_mm(socket_name: &str) -> u8 {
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

fn classify_circuit(name: &str) -> LocKey {
    if name.contains("HV") || name.contains("Spark") || name.contains("Dist") || name.contains("Coil") {
        LocKey::PartCircuitIgnition
    } else if name.contains("Battery") || name.contains("Starter") {
        LocKey::PartCircuitStarter
    } else if name.contains("Alt") || name.contains("Charging") {
        LocKey::PartCircuitCharging
    } else if name.contains("Headlight") || name.contains("Turn") || name.contains("FrontLights") {
        LocKey::PartCircuitFrontLights
    } else if name.contains("Tail") || name.contains("Fuel") || name.contains("Rear") {
        LocKey::PartCircuitRearFuel
    } else {
        LocKey::PartCircuitChassis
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
        "Part_Needle_Speed" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Speedo,
                rest_rotation: local_rot,
                shown: 0.0,
            });
            true
        }
        "Part_Needle_Temp" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Temp,
                rest_rotation: local_rot,
                shown: 0.0,
            });
            true
        }
        "Part_Needle_Oil" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Oil,
                rest_rotation: local_rot,
                shown: 0.0,
            });
            true
        }
        "Part_Needle_Amp" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Ammeter,
                rest_rotation: local_rot,
                shown: 0.5,
            });
            true
        }
        "Part_Needle_Fuel" => {
            commands.entity(ent).insert(AnimGaugeNeedle {
                kind: GaugeKind::Fuel,
                rest_rotation: local_rot,
                shown: 0.0,
            });
            true
        }
        "Part_Wheel_Rim_FL" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::FrontLeft,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_FR" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::FrontRight,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_RL" => {
            commands.entity(ent).insert(AnimWheel {
                corner: WheelCorner::RearLeft,
                rest_rotation: local_rot,
                rest_pos: local_tf.translation,
            });
            true
        }
        "Part_Wheel_Rim_RR" => {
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
                angle: 0.0,
            });
            true
        }
        "Part_Drive_RearDriveshaft" => {
            commands.entity(ent).insert(AnimDriveshaft {
                is_front: false,
                angle: 0.0,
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
        "Part_Lever_Handbrake" => {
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
                open_angle_rad: -1.42,
                progress: 0.0,
                is_open: false,
            });
            true
        }
        "Part_Body_FoldingTable" => {
            commands.entity(ent).insert(HingePart {
                kind: HingeKind::FoldingTable,
                axis: Vec3::X,
                closed_rotation: local_rot,
                // The table reaches back (-Z) from its hinge and folds down behind the partition.
                open_angle_rad: -1.57,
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
        _ => cab_control_kind(name).is_some_and(|kind| tag_cab_ctrl(commands, ent, kind, local_tf)),
    }
}

/// The interactive control a node is, if any. `_L` window crank and latches 1-2 are on +X.
fn cab_control_kind(name: &str) -> Option<CabControlKind> {
    Some(match name {
        "Part_Switch_IgnitionKey" => CabControlKind::IgnitionKey,
        "Part_Switch_Headlights" => CabControlKind::HeadlightsSwitch,
        "Part_Switch_Wipers" => CabControlKind::WipersSwitch,
        "Part_Switch_HeaterFan" => CabControlKind::HeaterFanSwitch,
        "Part_Switch_CabinLight" => CabControlKind::CabinLightSwitch,
        "Part_Lever_Choke" => CabControlKind::ChokeLever,
        "Part_Lever_FuelTankSelector" => CabControlKind::FuelTankSelector,
        "Part_Door_WindowCrank_L" => CabControlKind::WindowCrankL,
        "Part_Door_WindowCrank_R" => CabControlKind::WindowCrankR,
        "Part_Doghouse_Latch_1" => CabControlKind::DoghouseLatch(1),
        "Part_Doghouse_Latch_2" => CabControlKind::DoghouseLatch(2),
        "Part_Doghouse_Latch_3" => CabControlKind::DoghouseLatch(3),
        "Part_Doghouse_Latch_4" => CabControlKind::DoghouseLatch(4),
        _ => return None,
    })
}

fn tag_cab_ctrl(commands: &mut Commands, ent: Entity, kind: CabControlKind, local_tf: Transform) -> bool {
    commands.entity(ent).insert(CabControl {
        kind,
        rest_pos: local_tf.translation,
        rest_rot: local_tf.rotation,
    });
    true
}

fn consumable_condition_label(name: &str) -> Option<&'static str> {
    match name {
        "Part_UMZ417_AirFilter_Element" => Some("Air Filter Element"),
        "Part_UMZ417_OilFilter_Cartridge" => Some("Oil Filter Cartridge"),
        "Part_UMZ417_FuelFilter" => Some("Inline Fuel Filter"),
        "Part_UMZ417_DistributorRotor" => Some("Distributor Rotor"),
        "Part_UMZ417_V_Belt" => Some("Alternator/Fan V-Belt"),
        "Part_UMZ417_HeadGasket" => Some("Head Gasket"),
        n if n.starts_with("Part_UMZ417_SparkPlug_") => Some("Spark Plug"),
        n if n.starts_with("Part_UMZ417_Piston_") => Some("Piston"),
        n if n.starts_with("Part_UMZ417_ConRod_") => Some("Connecting Rod"),
        "Part_Drive_InputShaft" => Some("Input Shaft"),
        "Part_Drive_CounterShaft" => Some("Countershaft"),
        "Part_Drive_OutputShaft" => Some("Output Shaft"),
        "Part_Drive_Bearing_Front" => Some("Front Bearing"),
        "Part_Drive_Bearing_Rear" => Some("Rear Bearing"),
        "Part_Drive_ThrowoutBearing" => Some("Throwout Bearing"),
        "Part_Drive_Gear_1st" => Some("1st Gear"),
        "Part_Drive_Gear_2nd" => Some("2nd Gear"),
        "Part_Drive_Gear_3rd" => Some("3rd Gear"),
        "Part_Drive_Gear_4th" => Some("4th Gear"),
        "Part_Drive_Gear_Reverse" => Some("Reverse Gear"),
        "Part_Drive_Synchro_1_2" => Some("1-2 Synchronizer"),
        "Part_Drive_Synchro_3_4" => Some("3-4 Synchronizer"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::body_layout::blender;
    use crate::bukhanka::socket_behaviour::{DoorHandleTarget, spawn_door_handle_zones};

    const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

    /// The loader plugin with real assets and no window, renderer or physics step.
    fn loader_app(assets: &str) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: assets.to_owned(),
                ..default()
            },
            TransformPlugin,
            bevy::mesh::MeshPlugin,
            bevy::image::ImagePlugin::default(),
            bevy::world_serialization::WorldSerializationPlugin,
            bevy::gltf::GltfPlugin::default(),
        ))
        .init_asset::<StandardMaterial>()
        .add_plugins(BukhankaAssetPlugin)
        .add_systems(Update, spawn_door_handle_zones);
        app.finish();
        app.cleanup();
        app
    }

    /// Loads the exported GLBs for real and checks what the game reads from them.
    #[test]
    fn exported_glbs_fill_the_registry() {
        let mut app = loader_app(ASSETS);
        let started = std::time::Instant::now();
        while app.world().resource::<BukhankaRegistry>().modules_loaded < BUKHANKA_GLBS.len() {
            app.update();
            std::thread::yield_now();
            let loaded = app.world().resource::<BukhankaRegistry>().modules_loaded;
            assert!(started.elapsed().as_secs() < 60, "only {loaded} modules loaded");
        }
        app.update();
        app.update();
        let handles = app.world_mut().query::<&DoorHandleTarget>().iter(app.world()).count();
        let mut spots = app.world_mut().query::<(&VehicleHeadlightSpot, &Transform)>();
        let spots: Vec<_> = spots.iter(app.world()).map(|(s, t)| (s.anchor, t.translation)).collect();
        let reg = app.world().resource::<BukhankaRegistry>();
        println!("{} parts, {} sockets, {} anchors, headlights {spots:?}", reg.parts_count, reg.sockets_count, reg.anchors_by_name.len());
        for part in ["Door_FL", "Door_FR", "CargoDoor_R", "RearDoor_L", "RearDoor_R", "Bumper_Front", "Bumper_Rear"] {
            println!("Part_Body_{part}: centre {}", reg.part_centers[&format!("Part_Body_{part}")]);
        }
        assert!(reg.vehicle_ready && reg.tools_ready);
        assert_eq!(reg.vehicle_modules_parsed, VEHICLE_MODULE_COUNT);
        assert_eq!(handles, 5);
        assert!(reg.fuel_tank_l.is_some() && reg.fuel_tank_r.is_some());
        assert!(reg.part_centers["Part_Body_Door_FL"].x < -0.5);
        assert!(reg.part_centers["Part_Body_Bumper_Rear"].z < -1.8);
        let screen = reg.parts_by_name["Part_Body_Windshield"];
        let mut proxies = app.world_mut().query::<(&ChildOf, &ParsedColliderProxy, &Collider)>();
        assert!(
            app.world().get::<Collider>(screen).is_some()
                || proxies.iter(app.world()).any(|(c, ..)| c.parent() == screen),
            "the crosshair cannot find the windscreen"
        );
        for (anchor, at) in spots {
            let side = if anchor.ends_with("_L") { 1.0 } else { -1.0 };
            assert!(at.x * side > 0.4 && at.z > 1.9, "{anchor} beam starts at {at}");
        }
    }

    /// The flywheel's bolts are inside the bellhousing: they take no crosshair until it is off.
    #[test]
    fn bolts_of_a_shut_in_part_are_shut_in_with_it() {
        let mut app = loader_app(ASSETS);
        app.add_systems(Update, shut_enclosed_proxies);
        let started = std::time::Instant::now();
        while !app.world().resource::<BukhankaRegistry>().vehicle_ready {
            app.update();
            std::thread::yield_now();
            assert!(started.elapsed().as_secs() < 60, "the van did not load");
        }
        app.update();
        app.update();
        let part = |app: &App, name: &str| app.world().resource::<BukhankaRegistry>().parts_by_name[name];
        let (flywheel, housing) = (part(&app, "Part_UMZ417_Flywheel"), part(&app, "Part_Drive_Bellhousing"));
        let shut = |app: &App, of: Entity| {
            let sockets = &app.world().get::<DetachablePart>(of).unwrap().required_bolts;
            assert!(!sockets.is_empty());
            sockets.iter().filter(|&&s| app.world().get::<ColliderDisabled>(s).is_some()).count()
        };
        let bolts = app.world().get::<DetachablePart>(flywheel).unwrap().required_bolts.len();
        assert_eq!((shut(&app, flywheel), shut(&app, housing)), (bolts, 0));
        // The crank's own nut is out in front of the oil pan.
        let crank = part(&app, "Part_UMZ417_Crankshaft");
        let bolts = app.world().get::<DetachablePart>(crank).unwrap().required_bolts.len();
        assert_eq!(shut(&app, crank), bolts - 1);
        app.world_mut().get_mut::<DetachablePart>(housing).unwrap().installed = false;
        app.update();
        app.update();
        assert_eq!(shut(&app, flywheel), 0);
    }

    /// One vehicle file missing and one that is not a GLB: both are named and the van is not ready.
    #[test]
    fn a_vehicle_file_that_fails_is_reported() {
        let dir = std::env::temp_dir().join(format!("bukhanka_bad_assets_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        for (_, path) in BUKHANKA_GLBS {
            let file = path.split('#').next().unwrap();
            if file.contains("05_wiring") {
                std::fs::write(dir.join(file), b"not a model").unwrap();
            } else if !file.contains("04_body") {
                std::fs::copy(format!("{ASSETS}/{file}"), dir.join(file)).unwrap();
            }
        }
        let mut app = loader_app(dir.to_str().unwrap());
        let started = std::time::Instant::now();
        loop {
            app.update();
            std::thread::yield_now();
            let reg = app.world().resource::<BukhankaRegistry>();
            if reg.modules_loaded + reg.failed_files.len() == BUKHANKA_GLBS.len() || started.elapsed().as_secs() > 60 {
                break;
            }
        }
        for _ in 0..5 {
            app.update();
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let reg = app.world().resource::<BukhankaRegistry>();
        let mut failed = reg.failed_files.clone();
        failed.sort_unstable();
        assert_eq!(failed, ["models/04_body_bukhanka.glb", "models/05_wiring_electrical.glb"]);
        assert!(!reg.vehicle_ready);
        let status = crate::bukhanka::ui::loading_status(reg, 50.0);
        let text = crate::bukhanka::i18n::Loc::default().format(&status);
        assert!(failed.iter().all(|f| text.contains(f)), "{text}");
    }

    #[test]
    fn anchors_are_read_in_vehicle_space() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
        ))
        .init_asset::<StandardMaterial>()
        .init_resource::<FastenerLibrary>()
        .init_resource::<BukhankaRegistry>()
        .init_resource::<WorkshopSpawnQueue>()
        .add_observer(on_module_scene_ready);
        app.finish();
        app.cleanup();
        let hinge = Transform::from_translation(blender(-0.96, -1.80, 0.73));
        let handle = blender(-0.985, -0.97, 1.203);
        let local = handle - hinge.translation;
        // The body as the glTF loader delivers it: scene root, door node, anchor under the door.
        let mut scene = World::new();
        let top = scene.spawn((Transform::IDENTITY, Visibility::default())).id();
        let door = scene
            .spawn((Name::new("Part_Body_Door_FL"), hinge, Visibility::default(), ChildOf(top)))
            .id();
        let at = Transform::from_translation(local);
        scene.spawn((Name::new("Anchor_DoorHandle_FL"), at, Visibility::default(), ChildOf(door)));
        let scene = app.world_mut().resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));
        app.world_mut().spawn((
            Name::new("Module_BodyBukhanka"),
            ModuleSceneRoot { module: VehicleModule::BodyBukhanka, parsed: false },
            WorldAssetRoot(scene),
            Transform::IDENTITY,
        ));
        for _ in 0..4 {
            app.update();
        }
        let reg = app.world().resource::<BukhankaRegistry>();
        let got = reg.anchors_by_name["Anchor_DoorHandle_FL"];
        assert_eq!(app.world().get::<Name>(got.entity).unwrap().as_str(), "Anchor_DoorHandle_FL");
        assert!(got.local.abs_diff_eq(local, 1e-5) && got.vehicle.abs_diff_eq(handle, 1e-5), "{got:?}");
        assert_eq!(reg.anchor_or("Anchor_DoorHandle_FL", Vec3::ONE), got.vehicle);
        // A missing anchor gives the fallback and is reported once.
        assert_eq!(reg.anchor_or("Anchor_DoorHandle_FR", Vec3::ONE), Vec3::ONE);
        assert_eq!(reg.anchor_or("Anchor_DoorHandle_FR", Vec3::ONE), Vec3::ONE);
        assert_eq!(reg.missing_anchors.lock().unwrap().len(), 1);
        assert!(!reg.vehicle_ready, "one module is not the whole vehicle");
    }

    /// The 0B nodes as the loader meets them: a table with its leg and a screwed-on switch.
    #[test]
    fn table_leg_and_switch_screws_are_wired_up() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
        ))
        .init_asset::<StandardMaterial>()
        .init_resource::<FastenerLibrary>()
        .init_resource::<BukhankaRegistry>()
        .init_resource::<WorkshopSpawnQueue>()
        .add_observer(on_module_scene_ready);
        app.finish();
        app.cleanup();
        let mut scene = World::new();
        let top = scene.spawn((Transform::IDENTITY, Visibility::default())).id();
        let mut node = |name: &str, at: Vec3, parent: Entity| {
            scene.spawn((Name::new(name.to_owned()), Transform::from_translation(at), Visibility::default(), ChildOf(parent))).id()
        };
        let table = node("Part_Body_FoldingTable", Vec3::new(0.0, 1.25, 0.62), top);
        node("Leg_FoldingTable", Vec3::new(0.0, -0.02, -0.3), table);
        let key = node("Part_Switch_IgnitionKey", Vec3::new(0.33, 1.22, 1.76), top);
        node("Socket_Bolt_M6_IgnSw", Vec3::new(0.0, -0.025, 0.0), key);
        let scene = app.world_mut().resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));
        app.world_mut().spawn((
            Name::new("Module_BodyBukhanka"),
            ModuleSceneRoot { module: VehicleModule::BodyBukhanka, parsed: false },
            WorldAssetRoot(scene),
            Transform::IDENTITY,
        ));
        for _ in 0..4 {
            app.update();
        }
        let reg = app.world().resource::<BukhankaRegistry>();
        let (table, key) = (reg.parts_by_name["Part_Body_FoldingTable"], reg.parts_by_name["Part_Switch_IgnitionKey"]);
        let socket = reg.sockets_by_name["Socket_Bolt_M6_IgnSw"];
        let hinge = app.world().get::<HingePart>(table).unwrap();
        assert_eq!((hinge.kind, hinge.axis, hinge.open_angle_rad, hinge.is_open), (HingeKind::FoldingTable, Vec3::X, -1.57, false));
        let folded = Quat::from_axis_angle(hinge.axis, hinge.open_angle_rad) * Vec3::NEG_Z;
        assert!(folded.abs_diff_eq(Vec3::NEG_Y, 1e-3), "the folded table points {folded}, not down");
        let mut legs = app.world_mut().query::<(&HingeFollower, &ChildOf)>();
        let (leg, of) = legs.single(app.world()).unwrap();
        assert_eq!((leg.angle_rad, of.parent()), (-1.57, table));
        // The key still owns its screw, but the screw hangs on the dash and keeps its place.
        assert_eq!(app.world().get::<DetachablePart>(key).unwrap().required_bolts, [socket]);
        assert_ne!(app.world().get::<ChildOf>(socket).unwrap().parent(), key);
        let at = app.world().get::<Transform>(socket).unwrap().translation;
        assert!(at.abs_diff_eq(Vec3::new(0.33, 1.195, 1.76), 1e-5), "{at}");

        // Turned to START, the key leaves its screw where it was.
        use super::super::cab_controls::{CabControlsState, IgnitionPos, animate_cab_controls_and_wipers};
        app.init_resource::<CabControlsState>()
            .init_resource::<super::super::engine_sim::EngineSimState>()
            .init_resource::<super::super::fluids::VehicleFluids>()
            .add_systems(Update, animate_cab_controls_and_wipers)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(100)));
        app.update();
        let pose = |app: &App, e: Entity| app.world().get::<GlobalTransform>(e).unwrap().compute_transform();
        let (key_off, screw_off) = (pose(&app, key), pose(&app, socket));
        app.world_mut().resource_mut::<CabControlsState>().ignition_pos = IgnitionPos::Start;
        for _ in 0..3 {
            app.update();
        }
        assert!(pose(&app, key).rotation.angle_between(key_off.rotation) > 1.0, "the key did not turn");
        assert_eq!(pose(&app, socket), screw_off);
    }
}
