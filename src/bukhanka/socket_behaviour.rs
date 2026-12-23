use avian3d::prelude::*;
use bevy::light::NotShadowCaster;
use bevy::material::specialize::SpecializedMeshPipelineError;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, RenderPipelineDescriptor};
use bevy::shader::ShaderRef;

use super::assets::{
    BoltSocket, BukhankaRegistry, BukhankaRoot, DetachablePart, HingeKind, HingePart, WheelCorner,
};
use super::gearbox_sim::{PartAssemblySocket, install_blocker};
use super::body_layout::DoorwayCollider;
use super::i18n::{Arg, LocKey, Msg};
use super::detach::{SOLID_LAYERS, resting_at, seen_from, stops_items};
use super::wrench::{Fit, tool_fits};
use super::inventory::{
    HandsState, InteractKind, InteractionTarget, JackState, PhysicalItem, SimLayer, WorkshopKind,
};
use super::player::{FirstPersonPlayer, PlayerCamera};
use super::shelf_items::RestPose;

/// Metadata defining My-Summer-Car-style snap socket feedback for any detached part mount point.
#[derive(Component, Debug, Clone)]
pub struct SocketBehaviour {
    pub part_name: String,
    pub category_label: LocKey,
    pub ghost_half_extents: Vec3,
    pub snap_radius: f32,
}

/// Clickable exterior/interior door handle child mounted right on each Bukhanka door latch.
#[derive(Component, Debug, Clone, Copy)]
pub struct DoorHandleTarget {
    pub door_entity: Entity,
    pub kind: HingeKind,
}

/// Live green/red placement ghost state when the player holds any Jack (`2T`, `5T`, or `Trolley`).
#[derive(Resource, Default, Debug, Clone)]
pub struct JackPreviewState {
    pub active: bool,
    pub valid: bool,
    pub world_pos: Vec3,
    pub world_rot: Quat,
    pub corner: Option<WheelCorner>,
    pub lift_axle_pair: Option<bool>,
    pub zone: LocKey,
    pub reason: Msg,
}

/// Temporary pulsing GREEN floor pad hint showing where to place a jack when a lug nut click is blocked.
#[derive(Resource, Default, Debug, Clone)]
pub struct JackPadHintState {
    pub corner: Option<WheelCorner>,
    pub timer: f32,
}

impl JackPadHintState {
    pub fn trigger(&mut self, corner: WheelCorner, duration: f32) {
        self.corner = Some(corner);
        self.timer = duration.max(1.0);
    }
}

#[derive(Component)]
struct JackPadHintVisual;

/// Marker on cloned real-mesh translucent ghost child entities under a ghost root.
#[derive(Component)]
struct GhostMeshChild;

/// Tracks which source entity a ghost root is currently mirroring so we rebuild ONLY on change!
#[derive(Component, Default)]
struct MirroredGhostSource {
    entity: Option<Entity>,
    /// A ratchet with a socket on it is the same thing looking different.
    kind: Option<WorkshopKind>,
}

/// Where a held item/part will land when the player presses `Q` (floor, workbench, cargo bay, ground).
#[derive(Resource, Default, Debug, Clone)]
pub struct SurfacePlacePreview {
    pub active: bool,
    pub world_pos: Vec3,
    pub world_rot: Quat,
    /// There is room for the thing there: otherwise the ghost is red and `Q` does nothing.
    pub valid: bool,
}

#[derive(Component)]
struct PlaceGhostVisual;

/// Live feedback readout about the aimed/nearest `SocketBehaviour` for the crosshair HUD card.
#[derive(Resource, Default, Debug, Clone)]
pub struct SocketHudHint {
    pub label: Option<Msg>,
    pub sub: Option<Msg>,
    pub color_kind: SocketColorKind,
}

/// Temporarily highlights still-tight bolts (`tightness >= 0.05`) on a part when the player
/// tries to remove it before loosening all required fasteners.
#[derive(Resource, Default, Debug, Clone)]
pub struct RemainingBoltsHighlight {
    pub bolts: Vec<Entity>,
    pub timer: f32,
    pub duration: f32,
}

impl RemainingBoltsHighlight {
    pub fn trigger(&mut self, bolt_entities: Vec<Entity>, duration: f32) {
        if !bolt_entities.is_empty() {
            self.bolts = bolt_entities;
            self.duration = duration.max(0.5);
            self.timer = self.duration;
        }
    }
}

#[derive(Component)]
struct RemainingBoltVisual {
    bolt_entity: Entity,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketColorKind {
    #[default]
    None,
    Green,
    Amber,
    Red,
}

#[derive(Component)]
struct SocketGhostVisual {
    socket_entity: Entity,
}

#[derive(Component)]
struct JackGhostVisual;

#[derive(Component)]
struct BoltHaloVisual;

#[derive(Component)]
struct OpenableHighlightVisual;

#[derive(Component)]
struct HandleGlowVisual;

#[derive(Component)]
struct LatchHintVisual {
    idx: usize,
}

/// Translucent glowing X-ray material rendered through ALL opaque geometry
/// (`depth_compare = Always`, `depth_write_enabled = false`) so blocked bolts
/// are immediately visible behind panels, bumpers, doors, rims, and engine parts.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct XrayHighlightMaterial {
    #[uniform(0)]
    pub color: LinearRgba,
}

impl Material for XrayHighlightMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/xray_bolt_highlight.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_oit() -> bool {
        false
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(ds) = descriptor.depth_stencil.as_mut() {
            ds.depth_compare = Some(CompareFunction::Always);
            ds.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

#[derive(Resource)]
struct SocketHighlightAssets {
    box_mesh: Handle<Mesh>,
    cyl_mesh: Handle<Mesh>,
    xray_mesh: Handle<Mesh>,
    side_handle_mesh: Handle<Mesh>,
    rear_handle_mesh: Handle<Mesh>,
    mat_green: Handle<StandardMaterial>,
    mat_cyan: Handle<StandardMaterial>,
    mat_open_glow: Handle<StandardMaterial>,
    mat_amber: Handle<StandardMaterial>,
    mat_warn_xray: Handle<XrayHighlightMaterial>,
    mat_green_xray: Handle<XrayHighlightMaterial>,
    mat_red_xray: Handle<XrayHighlightMaterial>,
    mat_cyan_xray: Handle<XrayHighlightMaterial>,
    mat_red: Handle<StandardMaterial>,
}

/// My-Summer-Car-style `SocketBehaviour` system:
/// - Translucent glowing snap-ghost highlights for EVERY detached part socket (Green = ready, Cyan = beacon, Amber = blocked, Red = wrong part).
/// - Real-time Bottle Jack placement ghost (BRIGHT GREEN on valid reinforced axle/frame lift points, RED on oil pan/fuel tanks/soft ground).
/// - Bolt socket tool-match halo (Green = matching wrench/jacked, Amber = loose, Red = wrong tool / unjacked axle).
/// - Temporary pulsing amber highlights on remaining tight bolts when removal is blocked.
/// - Clickable Door Handle targets attached to all 5 Bukhanka doors.
pub struct SocketBehaviourPlugin;

impl Plugin for SocketBehaviourPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<XrayHighlightMaterial>::default())
            .init_resource::<JackPreviewState>()
            .init_resource::<JackPadHintState>()
            .init_resource::<SurfacePlacePreview>()
            .init_resource::<SocketHudHint>()
            .init_resource::<RemainingBoltsHighlight>()
            .add_systems(Startup, setup_socket_assets)
            .add_systems(
                Update,
                (
                    spawn_door_handle_zones,
                    update_jack_placement_preview,
                    update_jack_pad_hint_visual,
                    update_surface_place_preview,
                    update_socket_ghost_visuals,
                    update_bolt_halo_visual,
                    update_remaining_bolt_highlights,
                    update_openable_highlight,
                )
                    .chain(),
            );
    }
}

fn setup_socket_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut xray_mats: ResMut<Assets<XrayHighlightMaterial>>,
) {
    let assets = SocketHighlightAssets {
        box_mesh: meshes.add(Cuboid::new(2.0, 2.0, 2.0)),
        cyl_mesh: meshes.add(Cylinder::new(0.085, 0.28)),
        xray_mesh: meshes.add(Sphere::new(0.032)),
        side_handle_mesh: meshes.add(Cuboid::new(0.055, 0.048, 0.175)),
        rear_handle_mesh: meshes.add(Cuboid::new(0.175, 0.048, 0.055)),
        mat_green: mats.add(StandardMaterial {
            base_color: Color::srgba(0.16, 0.96, 0.36, 0.42),
            emissive: LinearRgba::new(0.4, 3.8, 0.9, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        mat_cyan: mats.add(StandardMaterial {
            base_color: Color::srgba(0.22, 0.85, 0.98, 0.26),
            emissive: LinearRgba::new(0.25, 1.6, 2.2, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        mat_open_glow: mats.add(StandardMaterial {
            base_color: Color::srgba(0.22, 0.92, 0.98, 0.18),
            emissive: LinearRgba::new(0.22, 1.5, 2.0, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        mat_amber: mats.add(StandardMaterial {
            base_color: Color::srgba(0.98, 0.72, 0.16, 0.38),
            emissive: LinearRgba::new(2.6, 1.6, 0.2, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        mat_warn_xray: xray_mats.add(XrayHighlightMaterial {
            // Bright HDR orange-amber beacon clearly visible straight through textures/panels!
            color: LinearRgba::new(4.2, 1.45, 0.14, 0.88),
        }),
        mat_green_xray: xray_mats.add(XrayHighlightMaterial {
            color: LinearRgba::new(0.25, 3.9, 0.85, 0.82),
        }),
        mat_red_xray: xray_mats.add(XrayHighlightMaterial {
            color: LinearRgba::new(3.9, 0.28, 0.20, 0.82),
        }),
        mat_cyan_xray: xray_mats.add(XrayHighlightMaterial {
            color: LinearRgba::new(0.32, 2.4, 3.8, 0.72),
        }),
        mat_red: mats.add(StandardMaterial {
            base_color: Color::srgba(0.98, 0.18, 0.16, 0.42),
            emissive: LinearRgba::new(3.6, 0.35, 0.25, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
    };

    // Reusable Jack placement ghost ROOT (dynamically mirrors the real 3D mesh of whichever Jack is held!).
    commands.spawn((
        Name::new("JackPlacementGhost"),
        JackGhostVisual,
        MirroredGhostSource::default(),
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Reusable pulsing green floor pad hint shown when an un-jacked wheel lug click is blocked.
    commands.spawn((
        Name::new("JackPadHintRing"),
        JackPadHintVisual,
        Mesh3d(meshes.add(Cylinder::new(0.24, 0.025))),
        MeshMaterial3d(assets.mat_green.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Reusable surface-placement ghost ROOT (dynamically mirrors the real 3D mesh of the held item/part!).
    commands.spawn((
        Name::new("SurfacePlaceGhost"),
        PlaceGhostVisual,
        MirroredGhostSource::default(),
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Reusable aimed Bolt REAL-MESH X-ray highlight (mirrors actual hex bolt / lug / U-bolt mesh, NO sphere!).
    commands.spawn((
        Name::new("BoltSocketHalo"),
        BoltHaloVisual,
        Mesh3d(assets.xray_mesh.clone()),
        MeshMaterial3d(assets.mat_green_xray.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Reusable hovered openable-part real-mesh silhouette highlight (doors, doghouse, glovebox, toolbox, gate, latches).
    commands.spawn((
        Name::new("OpenableHighlightGhost"),
        OpenableHighlightVisual,
        MirroredGhostSource::default(),
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Reusable glowing door-handle spot indicator shown when aiming at a door handle.
    commands.spawn((
        Name::new("DoorHandleHighlight"),
        HandleGlowVisual,
        Mesh3d(assets.side_handle_mesh.clone()),
        MeshMaterial3d(assets.mat_green_xray.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // 4 reusable X-ray hints pointing out still-locked Doghouse latches when hovering the Engine Doghouse.
    for idx in 0..4 {
        commands.spawn((
            Name::new(format!("DoghouseLatchHint_{}", idx + 1)),
            LatchHintVisual { idx },
            Mesh3d(assets.xray_mesh.clone()),
            MeshMaterial3d(assets.mat_warn_xray.clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
    }

    commands.insert_resource(assets);
}

/// Estimates clean ghost box half-extents + snap metadata for any detachable UAZ-452 part.
pub fn part_socket_spec(name: &str) -> (LocKey, Vec3, f32) {
    if name.contains("DrainPlug") {
        (LocKey::SocketSeatDrainPlug, Vec3::splat(0.02), 0.22)
    } else if name.contains("Dipstick") {
        (LocKey::SocketSeatDipstick, Vec3::new(0.03, 0.20, 0.03), 0.28)
    } else if name == "Part_Wheel_Spare" || name == "Part_Wheel_Tire_Spare" {
        // The spare lies flat.
        (LocKey::SocketSeatSpareCarrier, Vec3::new(0.37, 0.12, 0.37), 0.62)
    } else if name.contains("Bumper") {
        (LocKey::SocketSeatBumper, Vec3::new(0.95, 0.06, 0.12), 0.75)
    } else if name.contains("FrontGrille") {
        (LocKey::SocketSeatGrille, Vec3::new(0.38, 0.26, 0.06), 0.55)
    } else if name.contains("Wiper") {
        (LocKey::SocketSeatWiper, Vec3::new(0.18, 0.16, 0.05), 0.42)
    } else if name.contains("Headlight") {
        (LocKey::SocketSeatHeadlight, Vec3::new(0.14, 0.14, 0.10), 0.40)
    } else if name.contains("TurnSignal") || name.contains("Taillight") {
        (LocKey::SocketSeatLight, Vec3::new(0.08, 0.08, 0.06), 0.36)
    } else if name.contains("Mirror") {
        (LocKey::SocketSeatMirror, Vec3::new(0.14, 0.16, 0.10), 0.42)
    } else if name.contains("Door_Glass") {
        (LocKey::SocketSeatWindowSeal, Vec3::new(0.03, 0.19, 0.17), 0.45)
    } else if name.contains("FoldingTable") {
        (LocKey::SocketSeatTableHinge, Vec3::new(0.28, 0.03, 0.14), 0.55)
    } else if name.contains("CabinLamp") {
        (LocKey::SocketSeatLampBase, Vec3::new(0.075, 0.04, 0.075), 0.35)
    } else if name.contains("Door_FL") || name.contains("Door_FR") {
        (LocKey::SocketSeatCabDoorHinges, Vec3::new(0.08, 0.65, 0.48), 0.75)
    } else if name.contains("CargoDoor") {
        (LocKey::SocketSeatDoorHinges, Vec3::new(0.08, 0.68, 0.47), 0.75)
    } else if name.contains("RearDoor") {
        (LocKey::SocketSeatDoorHinges, Vec3::new(0.36, 0.55, 0.08), 0.75)
    } else if name.contains("Body_Windshield") {
        (LocKey::SocketSeatWindscreenSeal, Vec3::new(0.80, 0.22, 0.12), 0.65)
    } else if name.contains("Body_SideGlass_") {
        (LocKey::SocketSeatWindowSeal, Vec3::new(0.03, 0.21, 0.40), 0.50)
    } else if name.contains("Body_Plate_") {
        (LocKey::SocketSeatPlateBracket, Vec3::new(0.26, 0.056, 0.02), 0.45)
    } else if name.contains("EngineDoghouse") {
        (LocKey::SocketSeatEngineCover, Vec3::new(0.36, 0.34, 0.44), 0.68)
    } else if name.contains("Axle_") {
        (LocKey::SocketSeatAxle, Vec3::new(0.84, 0.22, 0.22), 0.78)
    } else if name.contains("Wheel_Rim_") {
        (LocKey::SocketSeatHub, Vec3::new(0.14, 0.36, 0.36), 0.62)
    } else if name.contains("Wheel_Tire_") {
        (LocKey::SocketSeatTyreBead, Vec3::new(0.14, 0.37, 0.37), 0.62)
    } else if name.contains("AirFilter_Element") {
        (LocKey::SocketSeatAirCleaner, Vec3::new(0.16, 0.08, 0.16), 0.35)
    } else if name.contains("AirFilter_Lid") {
        (LocKey::SocketSeatAirFilterRim, Vec3::new(0.18, 0.05, 0.18), 0.35)
    } else if name.contains("AirFilter_Wingnut") {
        (LocKey::SocketSeatAirFilterStud, Vec3::new(0.04, 0.04, 0.04), 0.28)
    } else if name.contains("SparkPlug") {
        (LocKey::SocketSeatPlugThread, Vec3::new(0.035, 0.075, 0.035), 0.26)
    } else if name.contains("DistributorCap") || name.contains("DistributorRotor") {
        (LocKey::SocketSeatDistributor, Vec3::new(0.075, 0.085, 0.075), 0.30)
    } else if name.contains("OilFilter") || name.contains("FuelFilter") {
        (LocKey::SocketSeatFilter, Vec3::new(0.065, 0.085, 0.065), 0.30)
    } else if name.contains("V_Belt") {
        (LocKey::SocketSeatBeltPath, Vec3::new(0.18, 0.22, 0.04), 0.42)
    } else if name.contains("Battery") {
        (LocKey::SocketSeatBatteryTray, Vec3::new(0.14, 0.12, 0.18), 0.45)
    } else if name.contains("RadiatorShroud") {
        (LocKey::SocketSeatShroud, Vec3::new(0.42, 0.22, 0.26), 0.50)
    } else if name.contains("Radiator") && !name.contains("Hose") {
        (LocKey::SocketSeatCoreSupport, Vec3::new(0.32, 0.30, 0.09), 0.55)
    } else if name.contains("Carburetor") {
        (LocKey::SocketSeatIntakeFlange, Vec3::new(0.12, 0.12, 0.12), 0.38)
    } else if name.contains("Gearbox_TopCover") {
        (LocKey::SocketSeatGearboxTop, Vec3::new(0.14, 0.05, 0.22), 0.40)
    } else if name.contains("Gear_") || name.contains("Synchro_") || name.contains("Bearing_") {
        (LocKey::SocketSeatGearboxInside, Vec3::new(0.07, 0.07, 0.045), 0.30)
    } else if name.contains("Shaft") {
        (LocKey::SocketSeatShaftBore, Vec3::new(0.045, 0.045, 0.22), 0.38)
    } else {
        (LocKey::SocketSeatMounting, Vec3::new(0.12, 0.12, 0.12), 0.42)
    }
}

/// Spawns real clickable Door Handle zones on all 5 Bukhanka doors (classic My Summer Car feel!).
pub(crate) fn spawn_door_handle_zones(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    doors_q: Query<&DetachablePart, With<HingePart>>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    *done = true;

    // Handle anchors with their design positions (vehicle space). The rear pair sits 16 cm apart,
    // so its zones are smaller to keep the two leaves separate targets.
    use super::body_layout as layout;
    let defs: &[(&str, &str, HingeKind, Vec3, f32)] = &[
        ("Part_Body_Door_FL", "Anchor_DoorHandle_FL", HingeKind::DoorFL, layout::HANDLE_FL, 0.115),
        ("Part_Body_Door_FR", "Anchor_DoorHandle_FR", HingeKind::DoorFR, layout::HANDLE_FR, 0.115),
        ("Part_Body_CargoDoor_R", "Anchor_DoorHandle_CargoR", HingeKind::CargoDoorR, layout::HANDLE_CARGO_R, 0.115),
        ("Part_Body_RearDoor_L", "Anchor_DoorHandle_RearL", HingeKind::RearDoorL, layout::HANDLE_REAR_L, 0.078),
        ("Part_Body_RearDoor_R", "Anchor_DoorHandle_RearR", HingeKind::RearDoorR, layout::HANDLE_REAR_R, 0.078),
    ];
    for &(door_name, anchor, kind, fallback, radius) in defs {
        let Some(&door_ent) = registry.parts_by_name.get(door_name) else {
            continue;
        };
        let Ok(door) = doors_q.get(door_ent) else {
            continue;
        };
        // Doors are top-level nodes, so the closed mount transform is already in vehicle space.
        let at = door
            .mount_local_tf
            .compute_affine()
            .inverse()
            .transform_point3(registry.anchor_or(anchor, fallback));
        let handle = commands
            .spawn((
                Name::new(format!("DoorHandle_{door_name}")),
                DoorHandleTarget {
                    door_entity: door_ent,
                    kind,
                },
                Transform::from_translation(at),
                Sensor,
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                Collider::sphere(radius),
            ))
            .id();
        commands.entity(door_ent).add_child(handle);
    }
}

type GhostTfFilter = (
    Without<JackGhostVisual>,
    Without<PlaceGhostVisual>,
    Without<SocketGhostVisual>,
    Without<JackPadHintVisual>,
    Without<BoltHaloVisual>,
    Without<OpenableHighlightVisual>,
    Without<HandleGlowVisual>,
    Without<LatchHintVisual>,
    Without<GhostMeshChild>,
);

type GhostMeshFilter = (
    Without<BoltHaloVisual>,
    Without<HandleGlowVisual>,
    Without<LatchHintVisual>,
);

/// Clones the REAL visual `Mesh3d` hierarchy of `source_ent` as translucent glowing children
/// under `ghost_root` so players see the actual silhouette of the bumper, door, wheel, tire, jack, or tool
/// instead of a plain box/cylinder!
#[allow(clippy::too_many_arguments)]
fn rebuild_ghost_mesh_children(
    commands: &mut Commands,
    ghost_root: Entity,
    source_ent: Entity,
    mat: Handle<StandardMaterial>,
    fallback_mesh: &Handle<Mesh>,
    fallback_scale: Vec3,
    children_q: &Query<&Children>,
    existing_ghost_children: &Query<(), With<GhostMeshChild>>,
    mesh_q: &Query<&Mesh3d, GhostMeshFilter>,
    tf_q: &Query<&Transform, GhostTfFilter>,
    names_q: &Query<&Name>,
) {
    // Clear previous cloned children.
    if let Ok(chs) = children_q.get(ghost_root) {
        for ch in chs.iter() {
            if existing_ghost_children.get(ch).is_ok() {
                commands.entity(ch).despawn();
            }
        }
    }

    let mut stack: Vec<(Entity, Transform)> = vec![(source_ent, Transform::IDENTITY)];
    let mut spawned_any = false;
    while let Some((cur, rel_tf)) = stack.pop() {
        let skip = if cur != source_ent {
            names_q.get(cur).is_ok_and(|n| {
                let s = n.as_str();
                s.starts_with("Col_")
                    || s.starts_with("Socket_")
                    || s.starts_with("Bolt_")
                    || s.starts_with("Part_FluidLevel_")
                    || s.starts_with("DoorHandle_")
                    || s.starts_with("AsmSocket_")
                    || s.starts_with("Lug_Nut_")
                    || s.starts_with("U_Bolt_")
                    || s.starts_with("Hose_Clamp_")
                    || s.contains("WorkLampLight")
            })
        } else {
            false
        };
        if skip {
            continue;
        }
        if let Ok(mh) = mesh_q.get(cur) {
            let child = commands
                .spawn((
                    GhostMeshChild,
                    Mesh3d(mh.0.clone()),
                    MeshMaterial3d(mat.clone()),
                    NotShadowCaster,
                    rel_tf,
                ))
                .id();
            commands.entity(ghost_root).add_child(child);
            spawned_any = true;
        }
        if let Ok(chs) = children_q.get(cur) {
            for ch in chs.iter() {
                let child_tf = tf_q.get(ch).copied().unwrap_or(Transform::IDENTITY);
                stack.push((ch, rel_tf * child_tf));
            }
        }
    }

    if !spawned_any {
        let fb = commands
            .spawn((
                GhostMeshChild,
                Mesh3d(fallback_mesh.clone()),
                MeshMaterial3d(mat),
                NotShadowCaster,
                Transform::from_scale(fallback_scale),
            ))
            .id();
        commands.entity(ghost_root).add_child(fb);
    }
}

fn tint_ghost_children(
    ghost_root: Entity,
    mat: &Handle<StandardMaterial>,
    children_q: &Query<&Children>,
    ghost_mats: &mut Query<&mut MeshMaterial3d<StandardMaterial>, With<GhostMeshChild>>,
) {
    if let Ok(chs) = children_q.get(ghost_root) {
        for ch in chs.iter() {
            if let Ok(mut gm) = ghost_mats.get_mut(ch) {
                if &gm.0 != mat {
                    gm.0 = mat.clone();
                }
            }
        }
    }
}

/// Evaluates whether a world floor position is a valid reinforced UAZ-452 jacking point
/// relative to the Bukhanka's current live transform.
fn evaluate_jack_point(
    world_pt: Vec3,
    veh_tf: &Transform,
    jack_kind: super::inventory::JackKind,
) -> (bool, Option<WheelCorner>, Option<bool>, LocKey, LocKey) {
    let local = veh_tf.compute_affine().inverse().transform_point3(world_pt);
    let ax = local.x.abs();
    let az = local.z.abs();

    // Outside the van entirely.
    if ax > 1.30 || az > 2.35 {
        return (false, None, None, LocKey::SocketZoneOutside, LocKey::SocketJackGoUnder);
    }

    // Trolley floor jack can lift an ENTIRE front or rear solid axle pair from the center differential!
    if jack_kind == super::inventory::JackKind::FloorTrolley
        && ax < 0.36
        && (0.85..=1.48).contains(&az)
    {
        let is_front = local.z >= 0.0;
        return (
            true,
            None,
            Some(is_front),
            if is_front { LocKey::SocketZoneFrontDiff } else { LocKey::SocketZoneRearDiff },
            LocKey::SocketJackTrolleyOk,
        );
    }

    // Centerline: Oil pan, bellhousing, gearbox, driveshafts, exhaust — NEVER jack here!
    if ax < 0.32 && az < 1.70 {
        return (false, None, None, LocKey::SocketZoneCentre, LocKey::SocketJackNotCentre);
    }

    // Side fuel tanks hanging along the mid-body frame flanks (`|z| < 0.72`).
    if (0.50..=1.02).contains(&ax) && az < 0.72 {
        return (false, None, None, LocKey::SocketZoneFuelTank, LocKey::SocketJackNotTank);
    }

    // NOTE: in Bevy GLB coords, FL is -X (-0.721), FR is +X (+0.721)!
    let corner = if local.z >= 0.0 {
        if local.x < 0.0 { WheelCorner::FrontLeft } else { WheelCorner::FrontRight }
    } else if local.x < 0.0 {
        WheelCorner::RearLeft
    } else {
        WheelCorner::RearRight
    };

    // Valid Zone 1: Solid Axle Tube / Leaf-Spring Pad right beside each wheel hub!
    if (0.36..=0.95).contains(&ax) && (0.80..=1.55).contains(&az) {
        let lbl = match corner {
            WheelCorner::FrontLeft => LocKey::SocketZonePadFrontLeft,
            WheelCorner::FrontRight => LocKey::SocketZonePadFrontRight,
            WheelCorner::RearLeft => LocKey::SocketZonePadRearLeft,
            WheelCorner::RearRight => LocKey::SocketZonePadRearRight,
        };
        return (true, Some(corner), None, lbl, LocKey::SocketJackAxleOk);
    }

    // Valid Zone 2: Reinforced Ladder Frame Side Rails!
    if (0.32..=0.58).contains(&ax) && (0.72..=1.82).contains(&az) {
        return (true, Some(corner), None, LocKey::SocketZoneFrameRail, LocKey::SocketJackRailOk);
    }

    (false, None, None, LocKey::SocketZoneSkirt, LocKey::SocketJackGoInward)
}

#[derive(bevy::ecs::system::SystemParam)]
struct GhostCloneQueries<'w, 's> {
    children_q: Query<'w, 's, &'static Children>,
    existing_ghost_children: Query<'w, 's, (), With<GhostMeshChild>>,
    mesh_q: Query<'w, 's, &'static Mesh3d, GhostMeshFilter>,
    tf_q: Query<'w, 's, &'static Transform, GhostTfFilter>,
    names_q: Query<'w, 's, &'static Name>,
    ghost_mats: Query<'w, 's, &'static mut MeshMaterial3d<StandardMaterial>, With<GhostMeshChild>>,
}

#[allow(clippy::too_many_arguments)]
fn update_jack_placement_preview(
    mut commands: Commands,
    spatial_query: SpatialQuery,
    hands: Res<HandsState>,
    jack: Res<JackState>,
    registry: Res<BukhankaRegistry>,
    items_q: Query<&PhysicalItem>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    player_q: Query<Entity, With<FirstPersonPlayer>>,
    veh_q: Query<&GlobalTransform, With<BukhankaRoot>>,
    assets: Res<SocketHighlightAssets>,
    mut preview: ResMut<JackPreviewState>,
    mut ghost_q: Query<(Entity, &mut MirroredGhostSource, &mut Transform, &mut Visibility), With<JackGhostVisual>>,
    mut gcq: GhostCloneQueries,
) {
    let held_jack = hands
        .main_hand
        .and_then(|e| items_q.get(e).ok().and_then(|p| p.kind.jack_kind().map(|jk| (e, jk))));

    let Ok((ghost_ent, mut src, mut gtf, mut gvis)) = ghost_q.single_mut() else {
        return;
    };
    let Some((held_ent, jack_kind)) = held_jack else {
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    };
    let Ok(cam_gtf) = cam_q.single() else {
        return;
    };
    let origin = cam_gtf.translation();
    let fwd = cam_gtf.forward().as_vec3();
    let dir = Dir3::new(fwd).unwrap_or(Dir3::NEG_Z);
    let mut excl = Vec::with_capacity(4);
    if let Ok(pe) = player_q.single() {
        excl.push(pe);
    }
    excl.push(held_ent);
    for aj in &jack.jacks {
        excl.push(aj.entity);
    }

    let filter = SpatialQueryFilter::from_mask([SimLayer::World, SimLayer::CargoBay]).with_excluded_entities(excl);
    let Some(hit) = spatial_query.cast_ray(origin, dir, 4.5, true, &filter) else {
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    };
    let world_pt = origin + dir * hit.distance;
    let slope_ok = hit.normal.y > 0.88;

    let veh_tf = registry
        .root
        .and_then(|r| veh_q.get(r).ok())
        .map(|g| g.compute_transform())
        .unwrap_or(Transform::IDENTITY);

    let (zone_ok, corner, pair, zlabel, zreason) = evaluate_jack_point(world_pt, &veh_tf, jack_kind);
    let valid = zone_ok && slope_ok;
    let fwd_flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::Z);
    let yaw = fwd_flat.x.atan2(fwd_flat.z);

    preview.active = true;
    preview.valid = valid;
    preview.world_pos = world_pt + Vec3::new(0.0, 0.015, 0.0);
    preview.world_rot = super::jacks::standing(hit.normal, yaw);
    preview.corner = corner;
    preview.lift_axle_pair = pair;
    preview.zone = if slope_ok { zlabel } else { LocKey::SocketZoneSlope };
    preview.reason = if slope_ok { zreason } else { LocKey::SocketJackTooSteep }.into();

    let want_mat = if valid { &assets.mat_green } else { &assets.mat_red };
    if src.entity != Some(held_ent) {
        src.entity = Some(held_ent);
        rebuild_ghost_mesh_children(
            &mut commands,
            ghost_ent,
            held_ent,
            want_mat.clone(),
            &assets.cyl_mesh,
            Vec3::ONE,
            &gcq.children_q,
            &gcq.existing_ghost_children,
            &gcq.mesh_q,
            &gcq.tf_q,
            &gcq.names_q,
        );
    } else {
        tint_ghost_children(ghost_ent, want_mat, &gcq.children_q, &mut gcq.ghost_mats);
    }

    gtf.translation = preview.world_pos;
    gtf.rotation = preview.world_rot;
    gtf.scale = Vec3::ONE;
    *gvis = Visibility::Visible;
}

fn update_jack_pad_hint_visual(
    time: Res<Time>,
    mut hint: ResMut<JackPadHintState>,
    registry: Res<BukhankaRegistry>,
    veh_q: Query<&GlobalTransform, With<BukhankaRoot>>,
    mut ring_q: Query<(&mut Transform, &mut Visibility), With<JackPadHintVisual>>,
) {
    let Ok((mut rtf, mut rvis)) = ring_q.single_mut() else {
        return;
    };
    if hint.timer <= 0.0 {
        *rvis = Visibility::Hidden;
        return;
    }
    hint.timer = (hint.timer - time.delta_secs()).max(0.0);
    let Some(corner) = hint.corner else {
        *rvis = Visibility::Hidden;
        return;
    };
    let veh_tf = registry
        .root
        .and_then(|r| veh_q.get(r).ok())
        .map(|g| g.compute_transform())
        .unwrap_or(Transform::IDENTITY);
    let local_pad = match corner {
        WheelCorner::FrontLeft => Vec3::new(-0.62, 0.02, 1.15),
        WheelCorner::FrontRight => Vec3::new(0.62, 0.02, 1.15),
        WheelCorner::RearLeft => Vec3::new(-0.62, 0.02, -1.15),
        WheelCorner::RearRight => Vec3::new(0.62, 0.02, -1.15),
    };
    let pulse = 1.0 + (time.elapsed_secs() * 7.5).sin() * 0.16;
    rtf.translation = veh_tf.transform_point(local_pad);
    rtf.rotation = Quat::IDENTITY;
    rtf.scale = Vec3::new(pulse, 1.0, pulse);
    *rvis = Visibility::Visible;
}

#[allow(clippy::too_many_arguments)]
fn update_surface_place_preview(
    mut commands: Commands,
    spatial_query: SpatialQuery,
    hands: Res<HandsState>,
    target: Res<InteractionTarget>,
    items_q: Query<(&PhysicalItem, Option<&RestPose>)>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    player_q: Query<Entity, With<FirstPersonPlayer>>,
    assets: Res<SocketHighlightAssets>,
    mut preview: ResMut<SurfacePlacePreview>,
    mut ghost_q: Query<(Entity, &mut MirroredGhostSource, &mut Transform, &mut Visibility), With<PlaceGhostVisual>>,
    mut gcq: GhostCloneQueries,
    (colliders_q, sensors_q, doorways_q): (Query<&Collider>, Query<(), With<Sensor>>, Query<&DoorwayCollider>),
) {
    let Ok((ghost_ent, mut src, mut gtf, mut gvis)) = ghost_q.single_mut() else {
        return;
    };
    let held = hands.main_hand.and_then(|e| items_q.get(e).ok().map(|p| (e, p)));
    let Some((held_ent, (item, rest))) = held else {
        src.entity = None;
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    };
    // Jacks have their own green/red axle placement ghost; hide surface ghost when snapping into a socket,
    // and where what is in the hand is about to be poured or stood in a filler.
    if item.kind.is_jack() || matches!(target.kind, InteractKind::AssemblySocket | InteractKind::FluidPoint) {
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    }
    let Ok(cam_gtf) = cam_q.single() else {
        return;
    };
    let origin = cam_gtf.translation();
    let fwd = cam_gtf.forward().as_vec3();
    let Ok(dir) = Dir3::new(fwd) else {
        return;
    };
    let mut excl = vec![held_ent];
    if let Ok(pe) = player_q.single() {
        excl.push(pe);
    }
    // Floors, benches, the bay and what already lies there.
    let filter = SpatialQueryFilter::from_mask([SimLayer::World, SimLayer::Vehicle, SimLayer::CargoBay, SimLayer::Item])
        .with_excluded_entities(excl.clone());
    let solid = |e| stops_items(e, &sensors_q, &doorways_q);
    let seen = seen_from(&spatial_query, origin, &filter);
    let Some(hit) = spatial_query.cast_ray_predicate(origin, dir, 3.4, true, &seen, &solid) else {
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    };
    if hit.normal.y < 0.7 {
        preview.active = false;
        *gvis = Visibility::Hidden;
        return;
    }
    let half_y = if item.kind == WorkshopKind::VehiclePart {
        part_socket_spec(&item.label).1.y.clamp(0.04, 0.5)
    } else {
        rest.map_or(0.08, |r| r.half_height)
    };
    let fwd_flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
    let yaw = (-fwd_flat.x).atan2(-fwd_flat.z);
    let turn = Quat::from_rotation_y(yaw) * rest.map_or(Quat::IDENTITY, |r| r.rotation);
    let on = origin + *dir * hit.distance;
    let (pos, valid) = match colliders_q.get(held_ent) {
        Ok(collider) => {
            let mut layers = SOLID_LAYERS.to_vec();
            layers.push(SimLayer::Item);
            let filter = SpatialQueryFilter::from_mask(layers.into_iter().fold(LayerMask::NONE, |m, l| m | l))
                .with_excluded_entities(excl);
            resting_at(&spatial_query, collider, on, turn, &filter, &solid)
        }
        // A thing with no proxy of its own goes by the old guess at its height.
        Err(_) => (on + Vec3::Y * (half_y + 0.03), true),
    };
    preview.active = true;
    preview.world_pos = pos;
    preview.world_rot = turn;
    preview.valid = valid;
    let tint = if valid { &assets.mat_cyan } else { &assets.mat_red };

    if src.entity != Some(held_ent) || src.kind != Some(item.kind) {
        (src.entity, src.kind) = (Some(held_ent), Some(item.kind));
        let fb_scale = if item.kind == WorkshopKind::VehiclePart {
            part_socket_spec(&item.label).1
        } else {
            Vec3::splat(0.10)
        };
        rebuild_ghost_mesh_children(
            &mut commands,
            ghost_ent,
            held_ent,
            tint.clone(),
            &assets.box_mesh,
            fb_scale,
            &gcq.children_q,
            &gcq.existing_ghost_children,
            &gcq.mesh_q,
            &gcq.tf_q,
            &gcq.names_q,
        );
    }
    tint_ghost_children(ghost_ent, tint, &gcq.children_q, &mut gcq.ghost_mats);

    gtf.translation = pos;
    gtf.rotation = preview.world_rot;
    gtf.scale = Vec3::ONE;
    *gvis = Visibility::Visible;
}

#[allow(clippy::too_many_arguments)]
fn update_socket_ghost_visuals(
    mut commands: Commands,
    time: Res<Time>,
    hands: Res<HandsState>,
    target: Res<InteractionTarget>,
    registry: Res<BukhankaRegistry>,
    assets: Res<SocketHighlightAssets>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    parts_q: Query<&DetachablePart>,
    items_q: Query<&PhysicalItem>,
    sockets_q: Query<(Entity, &PartAssemblySocket, &GlobalTransform)>,
    mut ghosts_q: Query<(Entity, &SocketGhostVisual, &mut Transform, &mut Visibility)>,
    mut gcq: GhostCloneQueries,
    mut hint: ResMut<SocketHudHint>,
) {
    let t = time.elapsed_secs();
    let pulse = 0.99 + (t * 5.0).sin() * 0.025;
    let held_part_name = hands
        .carried()
        .and_then(|e| parts_q.get(e).ok().map(|p| p.name.clone()));
    let held_node = hands.carried().and_then(|e| gcq.names_q.get(e).ok()).map(Name::as_str);
    let holding_any_part = hands
        .carried()
        .and_then(|e| items_q.get(e).ok())
        .is_some_and(|p| p.kind == WorkshopKind::VehiclePart);

    let cam_pos = cam_q.single().map(|g| g.translation()).unwrap_or(Vec3::ZERO);

    // Despawn ghosts whose sockets no longer exist.
    let mut active_ghost_sockets = Vec::new();
    for (ge, gv, _, _) in &ghosts_q {
        if sockets_q.get(gv.socket_entity).is_err() {
            commands.entity(ge).despawn();
        } else {
            active_ghost_sockets.push(gv.socket_entity);
        }
    }

    // Spawn a REAL MESH-SHAPED ghost visual for every open PartAssemblySocket!
    for (se, asm, sgtf) in &sockets_q {
        if !active_ghost_sockets.contains(&se) {
            let (cat, half, _snap_r) = part_socket_spec(&asm.part_name);
            commands.entity(se).insert(SocketBehaviour {
                part_name: asm.part_name.clone(),
                category_label: cat,
                ghost_half_extents: half,
                snap_radius: _snap_r,
            });
            let g_root = commands
                .spawn((
                    Name::new(format!("Ghost_{}", asm.part_name)),
                    SocketGhostVisual { socket_entity: se },
                    Transform::from_translation(sgtf.translation()),
                    Visibility::Hidden,
                ))
                .id();
            rebuild_ghost_mesh_children(
                &mut commands,
                g_root,
                asm.part_entity,
                assets.mat_cyan.clone(),
                &assets.box_mesh,
                half,
                &gcq.children_q,
                &gcq.existing_ghost_children,
                &gcq.mesh_q,
                &gcq.tf_q,
                &gcq.names_q,
            );
        }
    }

    hint.label = None;
    hint.sub = None;
    hint.color_kind = SocketColorKind::None;

    // Update visibility, transform & green/cyan/amber/red color on every open real-mesh socket ghost!
    for (ge, gv, mut gtf, mut gvis) in &mut ghosts_q {
        let Ok((se, asm, sgtf)) = sockets_q.get(gv.socket_entity) else {
            *gvis = Visibility::Hidden;
            continue;
        };
        let (cat, _half, snap_r) = part_socket_spec(&asm.part_name);
        let dist = cam_pos.distance(sgtf.translation());
        let is_aimed = target.entity == Some(se);
        let is_match = held_part_name.as_deref() == Some(asm.part_name.as_str())
            || held_node.is_some_and(|n| super::wear::fits_socket(n, &asm.part_name))
            || (super::wheels::is_wheel(&asm.part_name)
                && held_part_name.as_deref().is_some_and(super::wheels::is_wheel));

        // Check prerequisite blocking reinstall!
        let blocker = install_blocker(&asm.part_name, |n| {
            registry.parts_by_name.get(n).and_then(|e| parts_q.get(*e).ok()).map(|p| p.installed)
        });

        let (_, rot, _) = sgtf.to_scale_rotation_translation();
        gtf.translation = sgtf.translation();
        gtf.rotation = rot;
        gtf.scale = Vec3::splat(if is_match && is_aimed { pulse } else { 1.0 });

        if is_match {
            if let Some(msg) = blocker {
                tint_ghost_children(ge, &assets.mat_amber, &gcq.children_q, &mut gcq.ghost_mats);
                *gvis = Visibility::Visible;
                if is_aimed || dist < snap_r + 0.9 {
                    hint.label = Some(LocKey::SocketBlocked.with(cat));
                    hint.sub = Some(msg.clone());
                    hint.color_kind = SocketColorKind::Amber;
                }
            } else {
                let m = if is_aimed || dist < snap_r + 0.85 {
                    &assets.mat_green
                } else {
                    &assets.mat_cyan
                };
                tint_ghost_children(ge, m, &gcq.children_q, &mut gcq.ghost_mats);
                *gvis = if dist < 8.0 { Visibility::Visible } else { Visibility::Hidden };
                if is_aimed {
                    hint.label = Some(LocKey::SocketSnapIn.with(cat));
                    hint.sub = Some(LocKey::SocketInstall.into());
                    hint.color_kind = SocketColorKind::Green;
                }
            }
        } else if holding_any_part && is_aimed {
            tint_ghost_children(ge, &assets.mat_red, &gcq.children_q, &mut gcq.ghost_mats);
            *gvis = Visibility::Visible;
            hint.label = Some(LocKey::SocketWrong.with(cat));
            hint.sub = Some(LocKey::SocketNeeds.with(Arg::name(asm.part_name.as_str())));
            hint.color_kind = SocketColorKind::Red;
        } else {
            // Hands empty or holding something unrelated: NO socket highlights at all.
            *gvis = Visibility::Hidden;
        }
    }
}

fn update_bolt_halo_visual(
    time: Res<Time>,
    target: Res<InteractionTarget>,
    hands: Res<HandsState>,
    items_q: Query<&PhysicalItem>,
    bolts_q: Query<(&BoltSocket, &GlobalTransform)>,
    parts_q: Query<&DetachablePart>,
    mut warn: ResMut<RemainingBoltsHighlight>,
    bolt_mesh_q: Query<(&Mesh3d, &GlobalTransform), Without<BoltHaloVisual>>,
    assets: Res<SocketHighlightAssets>,
    mut halo_q: Query<
        (
            &mut Mesh3d,
            &mut MeshMaterial3d<XrayHighlightMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        (With<BoltHaloVisual>, Without<BoltSocket>),
    >,
) {
    let Ok((mut hmesh, mut hmat, mut htf, mut hvis)) = halo_q.single_mut() else {
        return;
    };
    if target.kind != InteractKind::Bolt {
        *hvis = Visibility::Hidden;
        return;
    }
    let Some(bent) = target.entity else {
        *hvis = Visibility::Hidden;
        return;
    };
    let Ok((bolt, bgtf)) = bolts_q.get(bent) else {
        *hvis = Visibility::Hidden;
        return;
    };

    let held_kind = hands
        .main_hand
        .and_then(|e| items_q.get(e).ok().map(|p| p.kind));

    let holding_fastener_tool = matches!(
        held_kind,
        Some(
            WorkshopKind::Wrench(_)
                | WorkshopKind::Socket(_)
                | WorkshopKind::Ratchet(_)
                | WorkshopKind::Screwdriver
                | WorkshopKind::LugWrench
                | WorkshopKind::SparkPlugWrench
                | WorkshopKind::OilFilterWrench
        )
    );

    let mat = if !holding_fastener_tool {
        // Preview the exact bolt mesh in soft cyan even empty-handed so you know which fastener you're aiming at!
        &assets.mat_cyan_xray
    } else if tool_fits(held_kind, bolt) == Fit::Yes {
        &assets.mat_green_xray
    } else {
        &assets.mat_red_xray
    };

    // Light up the sibling fasteners of the same assembly so the player always sees the whole set
    // ("2 of 4 hinge bolts") instead of a single lonely glow on a panel edge.
    if let Some(part_ent) = bolt.parent_part
        && let Ok(part) = parts_q.get(part_ent)
    {
        let siblings: Vec<Entity> = part
            .required_bolts
            .iter()
            .copied()
            .filter(|e| *e != bent)
            .filter(|e| bolts_q.get(*e).is_ok_and(|(b, _)| b.tightness >= 0.05))
            .collect();
        if !siblings.is_empty() {
            warn.trigger(siblings, 0.35);
        }
    }

    let pulse = 1.24 + (time.elapsed_secs() * 6.5).sin() * 0.08;
    // Mirror the EXACT 3D bolt mesh & live backing-out transform (NO circle/sphere unless socket has no mesh!).
    if let Some(child_bolt) = bolt.bolt_entity
        && let Ok((bm, bm_gtf)) = bolt_mesh_q.get(child_bolt)
    {
        if hmesh.0 != bm.0 {
            hmesh.0 = bm.0.clone();
        }
        let (mesh_scale, rot, pos) = bm_gtf.to_scale_rotation_translation();
        htf.translation = pos;
        htf.rotation = rot;
        // Keep the authored fastener size and only breathe it slightly, so the halo never inflates
        // a 12mm bolt into a fist-sized blob or hides a big U-bolt inside a tiny glow.
        let base = if mesh_scale.length_squared() > 1e-8 {
            mesh_scale
        } else {
            Vec3::ONE
        };
        htf.scale = base * pulse;
    } else {
        if hmesh.0 != assets.xray_mesh {
            hmesh.0 = assets.xray_mesh.clone();
        }
        let (_, rot, pos) = bgtf.to_scale_rotation_translation();
        htf.translation = pos;
        htf.rotation = rot;
        htf.scale = Vec3::splat(0.85 * pulse);
    }
    if hmat.0 != *mat {
        hmat.0 = mat.clone();
    }
    *hvis = Visibility::Visible;
}

fn update_remaining_bolt_highlights(
    mut commands: Commands,
    time: Res<Time>,
    mut warn: ResMut<RemainingBoltsHighlight>,
    assets: Res<SocketHighlightAssets>,
    bolts_q: Query<(&BoltSocket, &GlobalTransform)>,
    bolt_mesh_q: Query<(&Mesh3d, &GlobalTransform), Without<BoltHaloVisual>>,
    mut visuals_q: Query<(Entity, &RemainingBoltVisual, &mut Transform, &mut Visibility)>,
) {
    if warn.timer > 0.0 {
        warn.timer = (warn.timer - time.delta_secs()).max(0.0);
        warn.bolts
            .retain(|&be| bolts_q.get(be).is_ok_and(|(b, _)| b.tightness >= 0.05));
        if warn.bolts.is_empty() {
            warn.timer = 0.0;
        }
    }

    if warn.timer <= 0.0 {
        warn.bolts.clear();
        for (ve, _, _, _) in &visuals_q {
            commands.entity(ve).despawn();
        }
        return;
    }

    let t = time.elapsed_secs();
    let pulse = 1.20 + (t * 8.5).sin() * 0.16;
    let fade = (warn.timer / 1.0).clamp(0.4, 1.0);

    let resolve_bolt = |be: Entity| -> Option<(Handle<Mesh>, Vec3, Quat, Vec3)> {
        let (bolt, bgtf) = bolts_q.get(be).ok()?;
        if let Some(child_bolt) = bolt.bolt_entity
            && let Ok((bm, bm_gtf)) = bolt_mesh_q.get(child_bolt)
        {
            let (mesh_scale, rot, pos) = bm_gtf.to_scale_rotation_translation();
            let base = if mesh_scale.length_squared() > 1e-8 {
                mesh_scale
            } else {
                Vec3::ONE
            };
            Some((bm.0.clone(), pos, rot, base * (pulse * fade)))
        } else {
            let (_, rot, pos) = bgtf.to_scale_rotation_translation();
            Some((
                assets.xray_mesh.clone(),
                pos,
                rot,
                Vec3::splat(0.85 * pulse * fade),
            ))
        }
    };

    let mut existing: Vec<Entity> = Vec::with_capacity(warn.bolts.len());
    for (ve, rv, mut tf, mut vis) in &mut visuals_q {
        if warn.bolts.contains(&rv.bolt_entity)
            && let Some((_, pos, rot, sc)) = resolve_bolt(rv.bolt_entity)
        {
            tf.translation = pos;
            tf.rotation = rot;
            tf.scale = sc;
            *vis = Visibility::Visible;
            existing.push(rv.bolt_entity);
        } else {
            commands.entity(ve).despawn();
        }
    }

    for &be in &warn.bolts {
        if !existing.contains(&be)
            && let Some((mh, pos, rot, sc)) = resolve_bolt(be)
        {
            commands.spawn((
                Name::new("RemainingBoltHighlight"),
                RemainingBoltVisual { bolt_entity: be },
                Mesh3d(mh),
                MeshMaterial3d(assets.mat_warn_xray.clone()),
                NotShadowCaster,
                Transform::from_translation(pos)
                    .with_rotation(rot)
                    .with_scale(sc),
                Visibility::Visible,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update_openable_highlight(
    mut commands: Commands,
    time: Res<Time>,
    target: Res<InteractionTarget>,
    registry: Res<BukhankaRegistry>,
    cab: Res<super::cab_controls::CabControlsState>,
    ctrls_q: Query<&super::cab_controls::CabControl>,
    handles_q: Query<(&DoorHandleTarget, &GlobalTransform)>,
    gtf_q: Query<&GlobalTransform>,
    assets: Res<SocketHighlightAssets>,
    mut open_q: Query<
        (Entity, &mut MirroredGhostSource, &mut Transform, &mut Visibility),
        With<OpenableHighlightVisual>,
    >,
    mut hglow_q: Query<
        (&mut Mesh3d, &mut MeshMaterial3d<XrayHighlightMaterial>, &mut Transform, &mut Visibility),
        (With<HandleGlowVisual>, Without<OpenableHighlightVisual>, Without<BoltHaloVisual>),
    >,
    mut latch_q: Query<
        (&LatchHintVisual, &mut Mesh3d, &mut Transform, &mut Visibility),
        (Without<OpenableHighlightVisual>, Without<HandleGlowVisual>, Without<BoltHaloVisual>),
    >,
    mut gcq: GhostCloneQueries,
) {
    let Ok((open_ent, mut src, mut otf, mut ovis)) = open_q.single_mut() else {
        return;
    };
    let Ok((mut hmesh, mut hmat, mut htf, mut hvis)) = hglow_q.single_mut() else {
        return;
    };

    // Hide handle & latch hints by default; enable strictly while hovering an openable target!
    *hvis = Visibility::Hidden;
    for (_, _, _, mut lvis) in &mut latch_q {
        *lvis = Visibility::Hidden;
    }

    let t_ent = target.entity;
    let is_doghouse_latch = target.kind == InteractKind::CabControl
        && t_ent
            .and_then(|e| ctrls_q.get(e).ok())
            .is_some_and(|c| matches!(c.kind, super::cab_controls::CabControlKind::DoghouseLatch(_)));
    let want_open_ent = match target.kind {
        InteractKind::DoorHandle | InteractKind::Hinge | InteractKind::Gate => t_ent,
        InteractKind::CabControl if is_doghouse_latch => t_ent,
        _ => None,
    };

    let Some(source_ent) = want_open_ent else {
        // Copied again on the next hover: a mirror may be off the door by then.
        src.entity = None;
        *ovis = Visibility::Hidden;
        return;
    };
    let Ok(sgtf) = gtf_q.get(source_ent) else {
        *ovis = Visibility::Hidden;
        return;
    };

    let is_locked_doghouse = registry.doghouse == Some(source_ent) && !cab.all_doghouse_unlatched();
    let mat = if is_locked_doghouse {
        &assets.mat_amber
    } else if is_doghouse_latch {
        &assets.mat_green
    } else {
        &assets.mat_open_glow
    };

    if src.entity != Some(source_ent) {
        src.entity = Some(source_ent);
        rebuild_ghost_mesh_children(
            &mut commands,
            open_ent,
            source_ent,
            mat.clone(),
            &assets.box_mesh,
            Vec3::splat(0.10),
            &gcq.children_q,
            &gcq.existing_ghost_children,
            &gcq.mesh_q,
            &gcq.tf_q,
            &gcq.names_q,
        );
    } else {
        tint_ghost_children(open_ent, mat, &gcq.children_q, &mut gcq.ghost_mats);
    }

    let (_, rot, pos) = sgtf.to_scale_rotation_translation();
    otf.translation = pos;
    otf.rotation = rot;
    otf.scale = Vec3::splat(1.006);
    *ovis = Visibility::Visible;

    let pulse = 1.0 + (time.elapsed_secs() * 7.0).sin() * 0.14;
    // Highlight the exact outer chrome handle spot when hovering a door handle!
    if target.kind == InteractKind::DoorHandle
        && let Some((dh, dgtf)) = handles_q.iter().find(|(dh, _)| dh.door_entity == source_ent)
    {
        let is_rear = matches!(dh.kind, HingeKind::RearDoorL | HingeKind::RearDoorR);
        let want_hm = if is_rear {
            &assets.rear_handle_mesh
        } else {
            &assets.side_handle_mesh
        };
        if hmesh.0 != *want_hm {
            hmesh.0 = want_hm.clone();
        }
        if hmat.0 != assets.mat_green_xray {
            hmat.0 = assets.mat_green_xray.clone();
        }
        let (_, drot, dpos) = dgtf.to_scale_rotation_translation();
        htf.translation = dpos;
        htf.rotation = drot;
        htf.scale = Vec3::splat(pulse);
        *hvis = Visibility::Visible;
    }

    // Highlight every still-latched Doghouse latch clip in amber X-ray when hovering the locked cover!
    if is_locked_doghouse {
        let latch_names = [
            "Part_Doghouse_Latch_1",
            "Part_Doghouse_Latch_2",
            "Part_Doghouse_Latch_3",
            "Part_Doghouse_Latch_4",
        ];
        for (lh, mut lm, mut ltf, mut lvis) in &mut latch_q {
            if !cab.doghouse_latched[lh.idx] {
                continue;
            }
            if let Some(&le) = registry.parts_by_name.get(latch_names[lh.idx])
                && let Ok(lgtf) = gtf_q.get(le)
            {
                if let Ok(mh) = gcq.mesh_q.get(le)
                    && lm.0 != mh.0
                {
                    lm.0 = mh.0.clone();
                }
                let (_, lrot, lpos) = lgtf.to_scale_rotation_translation();
                ltf.translation = lpos;
                ltf.rotation = lrot;
                ltf.scale = Vec3::splat(1.22 * pulse);
                *lvis = Visibility::Visible;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The half extents size the box of the part once it is off the van.
    #[test]
    fn a_pane_and_the_table_get_boxes_of_their_own_size() {
        // Measured on the exported meshes.
        for (name, size) in [
            ("Part_Door_Glass_FL", Vec3::new(0.057, 0.374, 0.330)),
            ("Part_Door_Glass_FR", Vec3::new(0.057, 0.374, 0.330)),
            ("Part_Body_FoldingTable", Vec3::new(0.560, 0.062, 0.272)),
        ] {
            let boxed = part_socket_spec(name).1 * 2.0;
            assert!(boxed.cmpge(size * 0.9).all() && boxed.cmple(size * 1.2).all(), "{name}: {boxed} for {size}");
        }
    }
}
