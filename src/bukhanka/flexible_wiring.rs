use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

use super::assets::{BukhankaRegistry, WiringConnector};
use super::engine_sim::EngineSimState;
use super::player::PlayerCamera;

/// Endpoint description for a dynamic Verlet cable.
#[derive(Clone, Copy)]
enum CableEndpoint {
    Connector(&'static str),
    /// Fixed vehicle-local anchor (e.g. engine block ground stud or frame rail grommet).
    VehicleLocal(Vec3),
}

struct CableSpec {
    name: &'static str,
    end_a: CableEndpoint,
    end_b: CableEndpoint,
    radius: f32,
    segments: usize,
    slack: f32,
    color: Color,
    is_engine_bay: bool,
    /// Optional intermediate vehicle-local clip points (pins chassis harnesses under the floor frame).
    frame_pins: &'static [(f32, Vec3)],
}

/// Live Verlet physics cable entity & state.
#[derive(Component)]
pub struct DynamicWireCable {
    pub name: &'static str,
    pub conn_a_name: Option<&'static str>,
    pub conn_b_name: Option<&'static str>,
    end_a: CableEndpoint,
    end_b: CableEndpoint,
    radius: f32,
    seg_len: f32,
    is_engine_bay: bool,
    frame_pins: &'static [(f32, Vec3)],
    pub nodes: Vec<Vec3>,
    pub prev_nodes: Vec<Vec3>,
    pub mesh_handle: Handle<Mesh>,
    pub unplugged_end: Option<bool>, // Some(false) = A unplugged, Some(true) = B unplugged
}

#[derive(Resource, Default)]
pub struct FlexibleWiringState {
    pub spawned: bool,
    pub active_cable_count: usize,
    pub disconnected_count: usize,
}

const RADIAL_SEGS: usize = 6;

// All 15 dynamic flexible UAZ-452 cables mapped between verified snapped Conn_* terminals
// (Bevy local coords: +Z front, +Y up, +X driver LEFT).
const CABLE_SPECS: &[CableSpec] = &[
    CableSpec {
        name: "Wire_HV_CoilToDist",
        end_a: CableEndpoint::Connector("Conn_Coil_HV"),
        end_b: CableEndpoint::Connector("Conn_Dist_Center"),
        radius: 0.0046,
        segments: 12,
        slack: 1.24,
        color: Color::srgb(0.32, 0.08, 0.06),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_1",
        end_a: CableEndpoint::Connector("Conn_Dist_1"),
        end_b: CableEndpoint::Connector("Conn_SparkPlug_1"),
        radius: 0.0038,
        segments: 11,
        slack: 1.28,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_2",
        end_a: CableEndpoint::Connector("Conn_Dist_2"),
        end_b: CableEndpoint::Connector("Conn_SparkPlug_2"),
        radius: 0.0038,
        segments: 10,
        slack: 1.32,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_3",
        end_a: CableEndpoint::Connector("Conn_Dist_3"),
        end_b: CableEndpoint::Connector("Conn_SparkPlug_3"),
        radius: 0.0038,
        segments: 11,
        slack: 1.30,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_4",
        end_a: CableEndpoint::Connector("Conn_Dist_4"),
        end_b: CableEndpoint::Connector("Conn_SparkPlug_4"),
        radius: 0.0038,
        segments: 12,
        slack: 1.24,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Power_BatToStarter",
        end_a: CableEndpoint::Connector("Conn_Battery_Pos"),
        end_b: CableEndpoint::Connector("Conn_Starter"),
        radius: 0.0068,
        segments: 14,
        slack: 1.22,
        color: Color::srgb(0.68, 0.08, 0.06),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Power_BatGround",
        end_a: CableEndpoint::Connector("Conn_Battery_Neg"),
        // Ground lug bolted to right-side engine block boss near starter.
        end_b: CableEndpoint::VehicleLocal(Vec3::new(0.24, 0.72, 0.74)),
        radius: 0.0064,
        segments: 12,
        slack: 1.25,
        color: Color::srgb(0.07, 0.07, 0.07),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Charging_AltToBat",
        end_a: CableEndpoint::Connector("Conn_Alternator"),
        end_b: CableEndpoint::Connector("Conn_Battery_Pos"),
        radius: 0.0044,
        segments: 14,
        slack: 1.20,
        color: Color::srgb(0.76, 0.56, 0.14),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Ign_CoilToFuse",
        end_a: CableEndpoint::Connector("Conn_Coil_Low"),
        end_b: CableEndpoint::Connector("Conn_FuseBox"),
        radius: 0.0036,
        segments: 14,
        slack: 1.16,
        color: Color::srgb(0.14, 0.34, 0.68),
        is_engine_bay: true,
        frame_pins: &[(0.5, Vec3::new(0.05, 1.00, 1.62))],
    },
    CableSpec {
        name: "Wire_Lights_Front_L",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_Headlight_L"),
        radius: 0.0034,
        segments: 12,
        slack: 1.12,
        color: Color::srgb(0.18, 0.48, 0.24),
        is_engine_bay: false,
        frame_pins: &[(0.5, Vec3::new(0.32, 0.96, 1.94))],
    },
    CableSpec {
        name: "Wire_Lights_Front_R",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_Headlight_R"),
        radius: 0.0034,
        segments: 12,
        slack: 1.14,
        color: Color::srgb(0.22, 0.52, 0.28),
        is_engine_bay: false,
        frame_pins: &[(0.5, Vec3::new(-0.36, 0.96, 1.92))],
    },
    CableSpec {
        name: "Wire_Chassis_Rear_L",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_Taillight_L"),
        radius: 0.0040,
        segments: 16,
        slack: 1.06,
        color: Color::srgb(0.11, 0.12, 0.12),
        is_engine_bay: false,
        frame_pins: &[
            (0.25, Vec3::new(-0.46, 0.72, 1.15)),
            (0.55, Vec3::new(-0.56, 0.64, -0.35)),
            (0.82, Vec3::new(-0.62, 0.70, -1.55)),
        ],
    },
    CableSpec {
        name: "Wire_Chassis_Rear_R",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_Taillight_R"),
        radius: 0.0040,
        segments: 16,
        slack: 1.06,
        color: Color::srgb(0.14, 0.14, 0.13),
        is_engine_bay: false,
        frame_pins: &[
            (0.25, Vec3::new(0.46, 0.72, 1.15)),
            (0.55, Vec3::new(0.56, 0.64, -0.35)),
            (0.82, Vec3::new(0.62, 0.70, -1.55)),
        ],
    },
    CableSpec {
        name: "Wire_FuelSender_L",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_FuelSender_L_Plug"),
        radius: 0.0028,
        segments: 14,
        slack: 1.09,
        color: Color::srgb(0.62, 0.50, 0.28),
        is_engine_bay: false,
        frame_pins: &[(0.45, Vec3::new(-0.48, 0.68, 0.85))],
    },
    CableSpec {
        name: "Wire_FuelSender_R",
        end_a: CableEndpoint::Connector("Conn_FuseBox"),
        end_b: CableEndpoint::Connector("Conn_FuelSender_R_Plug"),
        radius: 0.0028,
        segments: 14,
        slack: 1.09,
        color: Color::srgb(0.52, 0.54, 0.56),
        is_engine_bay: false,
        frame_pins: &[(0.45, Vec3::new(0.48, 0.68, 0.85))],
    },
];

/// Real-time Verlet rope / catenary procedural tubular cables between `Conn_*` anchors.
pub struct FlexibleWiringPlugin;

impl Plugin for FlexibleWiringPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FlexibleWiringState>().add_systems(
            PostUpdate,
            (spawn_flexible_cables, step_and_rebuild_cables)
                .chain()
                .after(bevy::transform::TransformSystems::Propagate),
        );
    }
}

fn resolve_endpoint(
    ep: CableEndpoint,
    registry: &BukhankaRegistry,
    gtf_q: &Query<&GlobalTransform>,
    root_tf: Transform,
) -> Option<(Vec3, Option<Entity>)> {
    match ep {
        CableEndpoint::Connector(name) => {
            let ent = *registry.connectors_by_name.get(name)?;
            let pos = gtf_q.get(ent).ok()?.translation();
            Some((pos, Some(ent)))
        }
        CableEndpoint::VehicleLocal(local) => Some((root_tf.transform_point(local), None)),
    }
}

fn build_initial_tube_mesh(n_nodes: usize) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    let v_count = n_nodes * RADIAL_SEGS;
    let mut indices = Vec::with_capacity((n_nodes - 1) * RADIAL_SEGS * 6);
    for i in 0..(n_nodes - 1) {
        let base0 = (i * RADIAL_SEGS) as u32;
        let base1 = ((i + 1) * RADIAL_SEGS) as u32;
        for r in 0..RADIAL_SEGS {
            let rn = (r + 1) % RADIAL_SEGS;
            indices.extend_from_slice(&[
                base0 + r as u32,
                base1 + r as u32,
                base1 + rn as u32,
                base0 + r as u32,
                base1 + rn as u32,
                base0 + rn as u32,
            ]);
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32, 0.0, 0.0]; v_count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0_f32, 1.0, 0.0]; v_count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0_f32, 0.0]; v_count]);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn update_tube_mesh(mesh: &mut Mesh, nodes: &[Vec3], radius: f32) {
    let n = nodes.len();
    if n < 2 {
        return;
    }
    let mut positions = Vec::with_capacity(n * RADIAL_SEGS);
    let mut normals = Vec::with_capacity(n * RADIAL_SEGS);
    let mut uvs = Vec::with_capacity(n * RADIAL_SEGS);

    let mut prev_up = Vec3::Y;
    for i in 0..n {
        let tangent = if i == 0 {
            (nodes[1] - nodes[0]).normalize_or(Vec3::Z)
        } else if i + 1 == n {
            (nodes[n - 1] - nodes[n - 2]).normalize_or(Vec3::Z)
        } else {
            (nodes[i + 1] - nodes[i - 1]).normalize_or(Vec3::Z)
        };

        // Parallel-transport frame keeps tube twist-free while cables sag & sway!
        let mut right = prev_up.cross(tangent);
        if right.length_squared() < 1e-5 {
            right = Vec3::X.cross(tangent);
        }
        right = right.normalize_or(Vec3::X);
        let up = tangent.cross(right).normalize_or(Vec3::Y);
        prev_up = up;

        let v_coord = i as f32 / (n - 1) as f32;
        for s in 0..RADIAL_SEGS {
            let ang = (s as f32 / RADIAL_SEGS as f32) * TAU;
            let nrm = right * ang.cos() + up * ang.sin();
            let p = nodes[i] + nrm * radius;
            positions.push([p.x, p.y, p.z]);
            normals.push([nrm.x, nrm.y, nrm.z]);
            uvs.push([s as f32 / RADIAL_SEGS as f32, v_coord * 4.0]);
        }
    }

    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
}

fn spawn_flexible_cables(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut state: ResMut<FlexibleWiringState>,
    gtf_q: Query<&GlobalTransform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if state.spawned || !registry.vehicle_ready {
        return;
    }
    let Some(root_ent) = registry.root else {
        return;
    };
    let root_tf = gtf_q.get(root_ent).map(|g| g.compute_transform()).unwrap_or(Transform::IDENTITY);

    let mut count = 0usize;
    for spec in CABLE_SPECS {
        let Some((pa, _)) = resolve_endpoint(spec.end_a, &registry, &gtf_q, root_tf) else {
            continue;
        };
        let Some((pb, _)) = resolve_endpoint(spec.end_b, &registry, &gtf_q, root_tf) else {
            continue;
        };
        let n = spec.segments + 1;
        let mut nodes = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32;
            let sag = (t * std::f32::consts::PI).sin() * (pa.distance(pb) * 0.08).clamp(0.02, 0.14);
            nodes.push(pa.lerp(pb, t) - Vec3::Y * sag);
        }
        let approx_len = pa.distance(pb) * spec.slack;
        let seg_len = (approx_len / spec.segments as f32).max(0.015);
        let mesh_handle = meshes.add(build_initial_tube_mesh(n));
        let mat_handle = mats.add(StandardMaterial {
            base_color: spec.color,
            perceptual_roughness: 0.62,
            metallic: 0.05,
            ..default()
        });
        let conn_a_name = match spec.end_a {
            CableEndpoint::Connector(s) => Some(s),
            CableEndpoint::VehicleLocal(_) => None,
        };
        let conn_b_name = match spec.end_b {
            CableEndpoint::Connector(s) => Some(s),
            CableEndpoint::VehicleLocal(_) => None,
        };

        commands.spawn((
            Name::new(spec.name),
            DynamicWireCable {
                name: spec.name,
                conn_a_name,
                conn_b_name,
                end_a: spec.end_a,
                end_b: spec.end_b,
                radius: spec.radius,
                seg_len,
                is_engine_bay: spec.is_engine_bay,
                frame_pins: spec.frame_pins,
                prev_nodes: nodes.clone(),
                nodes,
                mesh_handle: mesh_handle.clone(),
                unplugged_end: None,
            },
            Mesh3d(mesh_handle),
            MeshMaterial3d(mat_handle),
            Transform::IDENTITY,
        ));
        count += 1;
    }

    state.spawned = true;
    state.active_cable_count = count;
    info!("FlexibleWiringPlugin spawned {count} dynamic Verlet cables.");
}

fn step_and_rebuild_cables(
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    sim: Res<EngineSimState>,
    mut state: ResMut<FlexibleWiringState>,
    gtf_q: Query<&GlobalTransform>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    conns_q: Query<&WiringConnector>,
    mut cables_q: Query<&mut DynamicWireCable>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !state.spawned {
        return;
    }
    let dt = time.delta_secs().clamp(0.001, 0.033);
    let t = time.elapsed_secs();
    let root_tf = registry
        .root
        .and_then(|r| gtf_q.get(r).ok())
        .map(|g| g.compute_transform())
        .unwrap_or(Transform::IDENTITY);

    let hand_pos = cam_q
        .single()
        .ok()
        .map(|c| c.compute_transform().transform_point(Vec3::new(0.24, -0.22, -0.58)));

    // Engine bay vibration & off-road chassis bump impulse applied to free Verlet nodes.
    let eng_vib = if sim.running {
        0.18 + sim.misfire_count as f32 * 0.28 + (1.0 - (sim.rpm / 3500.0).clamp(0.0, 1.0)) * 0.22
    } else if sim.starter_cranking {
        0.35
    } else {
        0.0
    };
    let bump_sway = (sim.veh_speed.abs() * 0.14) * (1.0 + sim.mud_factor * 1.8);

    let mut disconnected = 0usize;
    for mut cable in &mut cables_q {
        let Some((pos_a, ent_a)) = resolve_endpoint(cable.end_a, &registry, &gtf_q, root_tf) else {
            continue;
        };
        let Some((pos_b, ent_b)) = resolve_endpoint(cable.end_b, &registry, &gtf_q, root_tf) else {
            continue;
        };
        let conn_a = ent_a
            .and_then(|e| conns_q.get(e).ok())
            .is_none_or(|c| c.connected);
        let conn_b = ent_b
            .and_then(|e| conns_q.get(e).ok())
            .is_none_or(|c| c.connected);
        if !conn_a || !conn_b {
            disconnected += 1;
        }

        // Pin unplugged wire end to player hand while nearby (routing!), else let it dangle under gravity!
        let mut pin_a = Some(pos_a);
        let mut pin_b = Some(pos_b);
        if !conn_a {
            pin_a = hand_pos.filter(|hp| hp.distance(pos_a) < 2.2 && !sim.driving_mode);
        }
        if !conn_b {
            pin_b = hand_pos.filter(|hp| hp.distance(pos_b) < 2.2 && !sim.driving_mode);
        }
        cable.unplugged_end = if !conn_a {
            Some(false)
        } else if !conn_b {
            Some(true)
        } else {
            None
        };

        let n = cable.nodes.len();
        if n < 2 {
            continue;
        }

        // Verlet integration with gravity + engine vibration + bump sway + damping.
        let dt2 = dt * dt;
        let vib_mul = if cable.is_engine_bay { eng_vib } else { eng_vib * 0.2 };
        let phase_seed = cable.radius * 7919.0;
        let grav = Vec3::new(0.0, -5.8, 0.0);
        let floor_y = root_tf.translation.y + 0.04;

        for i in 0..n {
            let cur = cable.nodes[i];
            let vel = (cur - cable.prev_nodes[i]) * 0.88;
            let sway = Vec3::new(
                (t * 24.0 + i as f32 * 0.9 + phase_seed).sin() * vib_mul * 0.75
                    + (t * 6.5 + i as f32).cos() * bump_sway,
                (t * 19.0 + i as f32 * 1.3 + phase_seed).cos() * vib_mul * 0.35,
                (t * 28.0 + i as f32 * 0.7 + phase_seed).sin() * vib_mul * 0.55,
            );
            cable.prev_nodes[i] = cur;
            let mut next = cur + vel + (grav + sway) * dt2;
            if next.y < floor_y {
                next.y = floor_y;
            }
            cable.nodes[i] = next;
        }

        // Distance & pin constraint relaxation (4 iterations keeps cables crisp & zero-explode!).
        let seg_len = cable.seg_len;
        let pins = cable.frame_pins;
        for _ in 0..4 {
            if let Some(pa) = pin_a {
                cable.nodes[0] = pa;
            }
            if let Some(pb) = pin_b {
                cable.nodes[n - 1] = pb;
            }
            if conn_a && conn_b {
                for &(frac, local_p) in pins {
                    let idx = ((n - 1) as f32 * frac).round() as usize;
                    if idx > 0 && idx < n - 1 {
                        cable.nodes[idx] = root_tf.transform_point(local_p);
                    }
                }
            }
            for i in 0..(n - 1) {
                let a = cable.nodes[i];
                let b = cable.nodes[i + 1];
                let delta = b - a;
                let d = delta.length();
                if d < 1e-5 {
                    continue;
                }
                let diff = (d - seg_len) / d;
                let a_pinned = i == 0 && pin_a.is_some();
                let b_pinned = i + 1 == n - 1 && pin_b.is_some();
                if a_pinned && b_pinned {
                    continue;
                } else if a_pinned {
                    cable.nodes[i + 1] = b - delta * diff;
                } else if b_pinned {
                    cable.nodes[i] = a + delta * diff;
                } else {
                    let corr = delta * (diff * 0.5);
                    cable.nodes[i] = a + corr;
                    cable.nodes[i + 1] = b - corr;
                }
            }
        }

        if let Some(mut mesh) = meshes.get_mut(&cable.mesh_handle) {
            update_tube_mesh(&mut mesh, &cable.nodes, cable.radius);
        }
    }
    state.disconnected_count = disconnected;
}
