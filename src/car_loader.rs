use crate::catalog::{
    self, HingeAxis, HingeSpec, ModuleKind, SpinRole, WrenchSize,
};
use bevy::gltf::{GltfAssetLabel, GltfMaterialName};
use bevy::picking::Pickable;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

pub const MODEL_FILES: &[(&str, ModuleKind)] = &[
    ("models/chassis_golf4.glb", ModuleKind::Chassis),
    ("models/engine_azd_block.glb", ModuleKind::EngineBlock),
    ("models/engine_azd_head_timing.glb", ModuleKind::HeadTiming),
    ("models/engine_azd_intake_exhaust.glb", ModuleKind::IntakeExhaust),
    ("models/gearbox_02k.glb", ModuleKind::Gearbox02K),
    ("models/wiring_ecu.glb", ModuleKind::WiringEcu),
];

/// World-space vehicle root (ground tangent at y=0, Bevy -Z is car forward).
#[derive(Component)]
pub struct GolfCarRoot;

/// Intermediate node receiving driving pitch/roll/heave suspension transform.
#[derive(Component)]
pub struct GolfCarSuspensionBody;

/// Offset aligning Blender/glTF model space (center x=+0.060, y_bottom=-0.347, wb_mid z=-1.4205, facing +Z)
/// to GolfCarRoot local space (center x=0, y_bottom=0, wb_mid z=0, facing -Z).
#[derive(Component)]
pub struct GolfCarModelOffset;

#[derive(Component)]
pub struct ModuleSceneMarker;

#[derive(Component)]
pub struct FastenerTemplateRoot;

#[derive(Component)]
pub struct CollisionProxyMarker;

#[derive(Component)]
pub struct HeadlightBeamLight;

#[derive(Component, Debug, Clone)]
pub struct CarPart {
    pub id: String,
    pub module: ModuleKind,
    pub base_translation: Vec3,
    pub base_rotation: Quat,
    pub base_scale: Vec3,
    pub installed: bool,
    pub hinge: Option<HingeState>,
    pub spin_role: Option<SpinRole>,
}

#[derive(Debug, Clone, Copy)]
pub struct HingeState {
    pub spec: HingeSpec,
    pub angle: f32,
    pub target_open: bool,
}

impl HingeState {
    pub fn target_angle(&self) -> f32 {
        if self.target_open {
            self.spec.max_angle_rad
        } else {
            0.0
        }
    }

    pub fn rotation_offset(&self) -> Quat {
        match self.spec.axis {
            HingeAxis::XNeg => Quat::from_rotation_x(-self.angle),
            HingeAxis::XPos => Quat::from_rotation_x(self.angle),
            HingeAxis::YPos => Quat::from_rotation_y(self.angle),
            HingeAxis::YNeg => Quat::from_rotation_y(-self.angle),
        }
    }
}

#[derive(Component, Debug, Clone)]
pub struct BoltFastener {
    pub socket_name: String,
    pub owner_part_id: String,
    pub owner_part_entity: Entity,
    pub wrench: WrenchSize,
    /// 0.0 = torqued to spec, 1.0 = fully unscrewed.
    pub looseness: f32,
    pub base_translation: Vec3,
    pub base_rotation: Quat,
}

#[derive(Component, Debug, Clone)]
pub struct WiringConnector {
    pub id: String,
    pub owner_part_id: String,
    pub connected: bool,
    pub indicator_entity: Option<Entity>,
}

#[derive(Component)]
pub struct ConnectorIndicator {
    pub owner_conn_entity: Entity,
}

#[derive(Resource, Default)]
pub struct FastenerMeshLibrary {
    pub meshes: HashMap<String, (Handle<Mesh>, Handle<StandardMaterial>)>,
}

#[derive(Resource, Default)]
pub struct CarAssemblyRegistry {
    pub loaded: bool,
    pub parts: HashMap<String, Entity>,
    pub part_bolts: HashMap<String, Vec<Entity>>,
    pub part_connectors: HashMap<String, Vec<Entity>>,
    pub all_bolts: Vec<Entity>,
    pub all_connectors: Vec<Entity>,
    pub show_colliders: bool,
}

#[derive(Resource, Default)]
pub struct CarLightMaterials {
    pub taillight_red: Option<Handle<StandardMaterial>>,
    pub reverse_white: Option<Handle<StandardMaterial>>,
    pub turn_amber: Option<Handle<StandardMaterial>>,
    pub conn_ok: Option<Handle<StandardMaterial>>,
    pub conn_open: Option<Handle<StandardMaterial>>,
}

pub fn spawn_golf_car_hierarchy(mut commands: Commands, asset_server: Res<AssetServer>) {
    let car_root = commands
        .spawn((
            Name::new("GolfCarRoot"),
            GolfCarRoot,
            Transform::from_xyz(0.0, 0.0, 0.0),
            Visibility::Inherited,
        ))
        .id();

    let susp_body = commands
        .spawn((
            Name::new("GolfCarSuspensionBody"),
            GolfCarSuspensionBody,
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();

    // Verify: R_y(PI) * (0.060, -0.347, -1.4205) + (0.060, 0.347, -1.4205) = (0, 0, 0)
    let model_offset = commands
        .spawn((
            Name::new("GolfCarModelOffset"),
            GolfCarModelOffset,
            Transform::from_xyz(0.060, 0.347, -1.4205).with_rotation(Quat::from_rotation_y(PI)),
            Visibility::Inherited,
        ))
        .id();

    commands.entity(car_root).add_child(susp_body);
    commands.entity(susp_body).add_child(model_offset);

    for (path, module) in MODEL_FILES {
        let label = format!("Scene_{:?}", module);
        let scene_ent = commands
            .spawn((
                Name::new(label),
                ModuleSceneMarker,
                WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(*path))),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        commands.entity(model_offset).add_child(scene_ent);
    }

    // Spawn headlight beams looking along +Z in GolfCarModelOffset space (= -Z car forward in world)
    for (label, x_pos) in [("HeadlightBeam_L", -0.46_f32), ("HeadlightBeam_R", 0.58_f32)] {
        let beam = commands
            .spawn((
                Name::new(label),
                HeadlightBeamLight,
                SpotLight {
                    color: Color::srgb(1.0, 0.96, 0.85),
                    intensity: 95_000.0,
                    range: 55.0,
                    inner_angle: 0.24,
                    outer_angle: 0.58,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(x_pos, 0.285, 0.72)
                    .looking_at(Vec3::new(x_pos, -0.10, 14.0), Vec3::Y),
                Visibility::Hidden,
            ))
            .id();
        commands.entity(model_offset).add_child(beam);
    }

    // Hidden template root for fasteners.glb so we can clone bolt meshes onto bare Socket_Bolt_* empties
    commands.spawn((
        Name::new("FastenerTemplateRoot"),
        FastenerTemplateRoot,
        WorldAssetRoot(
            asset_server.load(GltfAssetLabel::Scene(0).from_asset("models/fasteners.glb")),
        ),
        Transform::from_xyz(0.0, -60.0, 0.0),
        Visibility::Hidden,
    ));
}

pub fn index_loaded_car_assets(
    mut commands: Commands,
    mut registry: ResMut<CarAssemblyRegistry>,
    mut fastener_lib: ResMut<FastenerMeshLibrary>,
    mut light_mats: ResMut<CarLightMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    fastener_root_q: Query<Entity, With<FastenerTemplateRoot>>,
    scene_roots_q: Query<Entity, With<ModuleSceneMarker>>,
    names_q: Query<&Name>,
    transforms_q: Query<&Transform>,
    children_q: Query<&Children>,
    mesh_q: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    mat_name_q: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
) {
    if registry.loaded {
        return;
    }

    // Step 1: Extract fastener mesh templates once fasteners.glb finishes spawning
    if fastener_lib.meshes.len() < 5 {
        if let Ok(tmpl_root) = fastener_root_q.single() {
            let mut stack = vec![tmpl_root];
            while let Some(e) = stack.pop() {
                if let Ok(name) = names_q.get(e) {
                    let s = name.as_str();
                    if s.starts_with("Bolt_") || s.starts_with("Stud_") || s.starts_with("Hose_") {
                        // Look at e itself or its direct children for Mesh3d
                        if let Ok((m, mat)) = mesh_q.get(e) {
                            fastener_lib
                                .meshes
                                .entry(s.to_owned())
                                .or_insert_with(|| (m.0.clone(), mat.0.clone()));
                        } else if let Ok(ch) = children_q.get(e) {
                            for child in ch.iter() {
                                if let Ok((m, mat)) = mesh_q.get(child) {
                                    fastener_lib
                                        .meshes
                                        .entry(s.to_owned())
                                        .or_insert_with(|| (m.0.clone(), mat.0.clone()));
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Ok(ch) = children_q.get(e) {
                    for child in ch.iter() {
                        stack.push(child);
                    }
                }
            }
        }
        if fastener_lib.meshes.len() < 5 {
            return;
        }
    }

    // Step 2: Wait until all 6 car module glTF scenes have spawned all Part_*/Harness_* nodes
    let mut part_entities: Vec<(Entity, String)> = Vec::new();
    let mut collider_entities: Vec<Entity> = Vec::new();
    let mut raw_sockets: Vec<(Entity, String, Entity, String)> = Vec::new();
    let mut raw_connectors: Vec<(Entity, String, String)> = Vec::new();
    let mut light_mat_targets: Vec<(Entity, String, Handle<StandardMaterial>)> = Vec::new();

    for scene_root in &scene_roots_q {
        // Recursive DFS carrying nearest enclosing Part_*/Harness_* owner.
        // Bevy's glTF loader gives primitive child entities the same Name as their parent node,
        // so only register a Part_*/Harness_* entity when it is NOT already inside an owner of the same name.
        let mut stack: Vec<(Entity, Option<(Entity, String)>)> = vec![(scene_root, None)];
        while let Some((e, mut owner)) = stack.pop() {
            if let Ok(name) = names_q.get(e) {
                let s = name.as_str();
                if s.starts_with("Col_") {
                    collider_entities.push(e);
                    continue;
                }
                if catalog::lookup_part(s).is_some() {
                    part_entities.push((e, s.to_owned()));
                    owner = Some((e, s.to_owned()));
                } else if s.starts_with("Socket_Bolt_") {
                    let is_same_mesh_child = owner.is_none();
                    if !is_same_mesh_child
                        && let Some((owner_e, ref owner_id)) = owner
                    {
                        raw_sockets.push((e, s.to_owned(), owner_e, owner_id.clone()));
                    }
                } else if s.starts_with("Conn_")
                    && let Some((_, ref owner_id)) = owner
                {
                    raw_connectors.push((e, s.to_owned(), owner_id.clone()));
                }
            }

            if let Ok((gmat_name, mat_handle)) = mat_name_q.get(e) {
                let mn = gmat_name.0.as_str();
                if matches!(
                    mn,
                    "MAT_Golf4_Taillight_Red"
                        | "MAT_Golf4_Reverse_White"
                        | "MAT_Golf4_Turn_Amber"
                ) {
                    light_mat_targets.push((e, mn.to_owned(), mat_handle.0.clone()));
                }
            }

            if let Ok(ch) = children_q.get(e) {
                for child in ch.iter() {
                    stack.push((child, owner.clone()));
                }
            }
        }
    }

    // All 6 car glTFs contain 87 Part_*/Harness_* objects total
    if part_entities.len() < catalog::ALL_PARTS.len() {
        return;
    }

    info!(
        "Indexing Golf Mk4 AZD assembly: {} parts, {} sockets, {} connectors, {} colliders",
        part_entities.len(),
        raw_sockets.len(),
        raw_connectors.len(),
        collider_entities.len()
    );

    // 1. Hide all collision proxy trees and mark Pickable::IGNORE
    for col_e in collider_entities {
        let mut stack = vec![col_e];
        while let Some(e) = stack.pop() {
            commands
                .entity(e)
                .insert((CollisionProxyMarker, Visibility::Hidden, Pickable::IGNORE));
            if let Ok(ch) = children_q.get(e) {
                for child in ch.iter() {
                    stack.push(child);
                }
            }
        }
    }

    // 2. Register all CarParts (deduplicated strictly by part_id)
    let mut seen_parts = HashSet::new();
    for (part_e, part_id) in part_entities {
        if !seen_parts.insert(part_id.clone()) {
            continue;
        }
        let tf = transforms_q.get(part_e).copied().unwrap_or_default();
        let meta = catalog::lookup_part(&part_id);
        let module = meta
            .map(|m| m.module)
            .unwrap_or_else(|| ModuleKind::from_part_id(&part_id));
        let hinge = meta.and_then(|m| {
            m.hinge.map(|spec| HingeState {
                spec,
                angle: 0.0,
                target_open: false,
            })
        });
        let spin_role = meta.and_then(|m| m.spin_role);

        commands.entity(part_e).insert(CarPart {
            id: part_id.clone(),
            module,
            base_translation: tf.translation,
            base_rotation: tf.rotation,
            base_scale: tf.scale,
            installed: true,
            hinge,
            spin_role,
        });
        registry.parts.insert(part_id, part_e);
    }

    // 3. Register real BoltFasteners (deduplicated by socket_name) and instance missing 3D bolt heads
    let mut spawned_bolt_meshes = 0usize;
    let mut seen_sockets = HashSet::new();
    for (sock_e, sock_name, owner_e, owner_id) in raw_sockets {
        if catalog::is_female_receiving_socket(&sock_name) {
            continue;
        }
        if !seen_sockets.insert(sock_name.clone()) {
            continue;
        }
        let tf = transforms_q.get(sock_e).copied().unwrap_or_default();
        let wrench = WrenchSize::from_socket_name(&sock_name);

        // Check whether this socket already contains a Mesh3d descendant
        let mut has_mesh = mesh_q.get(sock_e).is_ok();
        if !has_mesh && let Ok(ch) = children_q.get(sock_e) {
            for c in ch.iter() {
                if mesh_q.get(c).is_ok() {
                    has_mesh = true;
                    break;
                }
                if let Ok(gch) = children_q.get(c) {
                    for gc in gch.iter() {
                        if mesh_q.get(gc).is_ok() {
                            has_mesh = true;
                            break;
                        }
                    }
                }
            }
        }

        if !has_mesh
            && let Some((mesh_h, mat_h)) = fastener_lib.meshes.get(wrench.fastener_node_name())
        {
            let bolt_child = commands
                .spawn((
                    Name::new(format!("Inst_{}", sock_name)),
                    Mesh3d(mesh_h.clone()),
                    MeshMaterial3d(mat_h.clone()),
                    Transform::IDENTITY,
                ))
                .id();
            commands.entity(sock_e).add_child(bolt_child);
            spawned_bolt_meshes += 1;
        }

        commands.entity(sock_e).insert(BoltFastener {
            socket_name: sock_name,
            owner_part_id: owner_id.clone(),
            owner_part_entity: owner_e,
            wrench,
            looseness: 0.0,
            base_translation: tf.translation,
            base_rotation: tf.rotation,
        });

        registry
            .part_bolts
            .entry(owner_id)
            .or_default()
            .push(sock_e);
        registry.all_bolts.push(sock_e);
    }

    // 4. Register WiringConnectors with compact glowing status collars
    let indicator_mesh = meshes.add(Cylinder::new(0.014, 0.022));
    let conn_ok_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.85, 0.45),
        emissive: LinearRgba::new(0.05, 0.9, 0.4, 1.0),
        perceptual_roughness: 0.35,
        ..default()
    });
    let conn_open_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.35, 0.05),
        emissive: LinearRgba::new(4.5, 1.1, 0.1, 1.0),
        perceptual_roughness: 0.3,
        ..default()
    });
    light_mats.conn_ok = Some(conn_ok_mat.clone());
    light_mats.conn_open = Some(conn_open_mat.clone());

    for (conn_e, conn_id, owner_id) in raw_connectors {
        let ind_e = commands
            .spawn((
                Name::new(format!("Ind_{}", conn_id)),
                ConnectorIndicator {
                    owner_conn_entity: conn_e,
                },
                Mesh3d(indicator_mesh.clone()),
                MeshMaterial3d(conn_ok_mat.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .id();
        commands.entity(conn_e).add_child(ind_e);

        commands.entity(conn_e).insert(WiringConnector {
            id: conn_id,
            owner_part_id: owner_id.clone(),
            connected: true,
            indicator_entity: Some(ind_e),
        });
        registry
            .part_connectors
            .entry(owner_id)
            .or_default()
            .push(conn_e);
        registry.all_connectors.push(conn_e);
    }

    // 5. Clone unique StandardMaterial handles for rear brake/reverse/turn signal lights
    let mut cloned_by_name: HashMap<String, Handle<StandardMaterial>> = HashMap::new();
    for (ent, mat_name, orig_handle) in light_mat_targets {
        let unique = cloned_by_name.entry(mat_name.clone()).or_insert_with(|| {
            let cloned_mat = materials
                .get(&orig_handle)
                .cloned()
                .unwrap_or_default();
            materials.add(cloned_mat)
        });
        commands
            .entity(ent)
            .insert(MeshMaterial3d(unique.clone()));
    }
    light_mats.taillight_red = cloned_by_name.get("MAT_Golf4_Taillight_Red").cloned();
    light_mats.reverse_white = cloned_by_name.get("MAT_Golf4_Reverse_White").cloned();
    light_mats.turn_amber = cloned_by_name.get("MAT_Golf4_Turn_Amber").cloned();

    registry.loaded = true;
    info!(
        "Golf Mk4 AZD loaded & ready: {} unique parts, {} bolts ({} freshly instanced), {} connectors",
        registry.parts.len(),
        registry.all_bolts.len(),
        spawned_bolt_meshes,
        registry.all_connectors.len()
    );
}

pub fn installed_part_set(
    registry: &CarAssemblyRegistry,
    parts_q: &Query<&CarPart>,
) -> HashSet<String> {
    let mut set = HashSet::new();
    for (id, ent) in &registry.parts {
        if let Ok(p) = parts_q.get(*ent)
            && p.installed
        {
            set.insert(id.clone());
        }
    }
    set
}

pub fn sync_bolt_and_connector_transforms(
    parts_q: Query<&CarPart>,
    mut bolts_q: Query<(&BoltFastener, &mut Transform, &mut Visibility), Without<CarPart>>,
    all_conns_q: Query<&WiringConnector, Without<ConnectorIndicator>>,
    light_mats: Res<CarLightMaterials>,
    ind_q: Query<(Entity, &ConnectorIndicator)>,
    mut ind_vis_q: Query<(&mut Visibility, &mut MeshMaterial3d<StandardMaterial>), (With<ConnectorIndicator>, Without<CarPart>, Without<BoltFastener>)>,
    active_tool: Res<crate::mechanic::ActiveTool>,
    mode: Res<State<crate::GameMode>>,
) {
    for (bolt, mut tf, mut vis) in &mut bolts_q {
        let owner_installed = parts_q
            .get(bolt.owner_part_entity)
            .map(|p| p.installed)
            .unwrap_or(true);
        *vis = if owner_installed {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let axis = bolt.base_rotation * Vec3::Z;
        tf.translation = bolt.base_translation + axis * (0.026 * bolt.looseness);
        tf.rotation = bolt.base_rotation * Quat::from_rotation_z(bolt.looseness * std::f32::consts::TAU * 3.5);
    }

    let show_indicators = *mode.get() == crate::GameMode::Mechanic
        && *active_tool == crate::mechanic::ActiveTool::WiringFluids;

    for (ind_e, ind) in &ind_q {
        if let Ok((mut vis, mut mat)) = ind_vis_q.get_mut(ind_e)
            && let Ok(conn) = all_conns_q.get(ind.owner_conn_entity)
        {
            if !show_indicators && conn.connected {
                *vis = Visibility::Hidden;
            } else {
                *vis = if show_indicators || !conn.connected {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if conn.connected {
                    if let Some(ref ok_mat) = light_mats.conn_ok {
                        mat.0 = ok_mat.clone();
                    }
                } else if let Some(ref open_mat) = light_mats.conn_open {
                    mat.0 = open_mat.clone();
                }
            }
        }
    }
}
