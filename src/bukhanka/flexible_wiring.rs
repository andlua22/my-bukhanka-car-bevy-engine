//! The van's wires: which terminal each end is pushed onto, and the Verlet cables that show it.
//!
//! [`Harness`] is the one truth about the electrics. The engine and the lamps read it, the hands
//! change it, and the cables only draw it.

use avian3d::prelude::{Collider, ColliderDisabled, CollisionLayers, Sensor};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::engine_sim::EngineSimState;
use super::i18n::{Arg, LocKey};
use super::inventory::SimLayer;
use super::player::PlayerCamera;

/// The stud on the engine block that the battery earth is bolted to. It is not a `Conn_*` node:
/// nothing can be taken off it or moved onto it.
pub const GROUND: &str = "Ground_Lug";
/// Vehicle-local place of that stud (right side of the block, near the starter).
const GROUND_LOCAL: Vec3 = Vec3::new(0.24, 0.72, 0.74);

pub const CABLE_COUNT: usize = 15;
/// The cables are stepped at this rate, whatever the frame rate.
const STEP_S: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 3;
/// A wire in the hand goes this far past its hanging length before it stops.
const REACH: f32 = 1.10;
/// Further than this between the hand and the clamped end, and the wire is pulled out of the hand.
const HAND_SLIP_M: f32 = 1.0;

/// How heavy a wire is made. A terminal takes only wires of its own kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gauge {
    /// Coil and plug leads.
    HighTension,
    /// Battery, starter and alternator cables.
    Power,
    /// Everything else.
    Wire,
}

pub fn terminal_gauge(terminal: &str) -> Option<Gauge> {
    let t = terminal;
    if t == "Conn_Coil_HV" || t.starts_with("Conn_Dist_") || t.starts_with("Conn_SparkPlug_") {
        Some(Gauge::HighTension)
    } else if t.starts_with("Conn_Battery_") || t == "Conn_Starter" || t == "Conn_Alternator" || t == GROUND {
        Some(Gauge::Power)
    } else if t.starts_with("Conn_") {
        Some(Gauge::Wire)
    } else {
        None
    }
}

/// Whether more than one wire fits on a terminal: a stud or a fuse box does, a socket does not.
fn takes_several(terminal: &str) -> bool {
    terminal.starts_with("Conn_Battery_")
        || matches!(terminal, "Conn_FuseBox" | "Conn_Starter" | "Conn_Alternator")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CableEnd {
    A,
    B,
}

impl CableEnd {
    fn index(self) -> usize {
        self as usize
    }

    pub fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldEnd {
    /// Index of the wire in the harness.
    pub cable: usize,
    pub end: CableEnd,
}

/// The wire end in the player's hand.
#[derive(Resource, Debug, Default)]
pub struct HeldCable {
    pub held: Option<HeldEnd>,
}

/// What each wire end is pushed onto; `None` hangs loose.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct Harness {
    ends: [[Option<&'static str>; 2]; CABLE_COUNT],
}

impl Default for Harness {
    fn default() -> Self {
        Self { ends: std::array::from_fn(|i| [Some(CABLE_SPECS[i].end_a), Some(CABLE_SPECS[i].end_b)]) }
    }
}

impl Harness {
    pub fn at(&self, cable: usize, end: CableEnd) -> Option<&'static str> {
        self.ends[cable][end.index()]
    }

    /// Both ends of a wire as a save had them, in no order of pulling and plugging.
    pub fn set(&mut self, cable: usize, ends: [Option<&'static str>; 2]) {
        self.ends[cable] = ends;
    }

    /// Whether some wire joins the two terminals, whichever way round.
    pub fn made(&self, a: &str, b: &str) -> bool {
        self.ends.iter().any(|e| match e {
            [Some(x), Some(y)] => (*x == a && *y == b) || (*x == b && *y == a),
            _ => false,
        })
    }

    /// The wire ends on a terminal.
    pub fn ends_at<'a>(&'a self, terminal: &'a str) -> impl Iterator<Item = HeldEnd> + 'a {
        (0..CABLE_COUNT).flat_map(move |cable| {
            [CableEnd::A, CableEnd::B]
                .into_iter()
                .filter(move |&end| self.at(cable, end) == Some(terminal))
                .map(move |end| HeldEnd { cable, end })
        })
    }

    pub fn occupied(&self, terminal: &str) -> bool {
        self.ends_at(terminal).next().is_some()
    }

    /// Wires with an end hanging.
    pub fn loose_count(&self) -> usize {
        self.ends.iter().filter(|e| e.iter().any(Option::is_none)).count()
    }

    /// Pulls an end off. One end of every wire stays put, so this refuses the second.
    pub fn pull(&mut self, at: HeldEnd) -> Result<(), LocKey> {
        if self.at(at.cable, at.end).is_none() {
            return Ok(());
        }
        if self.at(at.cable, at.end.other()).is_none() {
            return Err(LocKey::WireOtherEndHanging);
        }
        if self.at(at.cable, at.end) == Some(GROUND) {
            return Err(LocKey::WireEarthBolted);
        }
        self.ends[at.cable][at.end.index()] = None;
        Ok(())
    }

    /// Pushes a loose end onto a terminal. The wrong one of the right kind is allowed.
    pub fn plug(&mut self, at: HeldEnd, terminal: &'static str) -> Result<(), LocKey> {
        if terminal == GROUND || terminal_gauge(terminal) != Some(CABLE_SPECS[at.cable].gauge) {
            return Err(LocKey::WireWrongKind);
        }
        if self.at(at.cable, at.end.other()) == Some(terminal) {
            return Err(LocKey::WireOtherEndThere);
        }
        if !takes_several(terminal) && self.occupied(terminal) {
            return Err(LocKey::WireTaken);
        }
        self.ends[at.cable][at.end.index()] = Some(terminal);
        Ok(())
    }

    /// Whether both ends are where the van was built with them.
    fn factory(&self, cable: usize) -> bool {
        self.ends[cable] == [Some(CABLE_SPECS[cable].end_a), Some(CABLE_SPECS[cable].end_b)]
    }

    /// The end of a wire that can spark: it hangs while the other is on something with current.
    fn hot_loose_end(&self, cable: usize, power: &Power) -> Option<CableEnd> {
        [CableEnd::A, CableEnd::B].into_iter().find(|&end| {
            self.at(cable, end).is_none()
                && self.at(cable, end.other()).is_some_and(|source| match source {
                    "Conn_Coil_HV" => power.spark,
                    t if t.starts_with("Conn_Dist_") => power.spark,
                    "Conn_Battery_Pos" => power.battery,
                    "Conn_Alternator" => power.charging,
                    // The fuse box feeds the coil and the fuel senders with the key on, and the
                    // lamps with their switch.
                    "Conn_FuseBox"
                        if CABLE_SPECS[cable].end_a == "Conn_Coil_Low"
                            || CABLE_SPECS[cable].end_b.starts_with("Conn_FuelSender")
                            || CABLE_SPECS[cable].end_a.starts_with("Conn_FuelSender") =>
                    {
                        power.ignition
                    }
                    "Conn_FuseBox" => power.lamps,
                    _ => false,
                })
        })
    }
}

/// What has current in it.
#[derive(Debug, Clone, Copy, Default)]
struct Power {
    /// The coil makes its high tension: the engine turns over.
    spark: bool,
    battery: bool,
    charging: bool,
    ignition: bool,
    lamps: bool,
}

/// The harness's own name for a terminal node.
pub fn terminal_name(node: &str) -> Option<&'static str> {
    CABLE_SPECS.iter().flat_map(|c| [c.end_a, c.end_b]).find(|&t| t == node)
}

/// Of the wire ends on one terminal, the one whose wire leaves it nearest the line of sight.
/// `origin` and `dir` are vehicle-local.
pub fn nearest_end<'a>(
    ends: impl Iterator<Item = HeldEnd>,
    cables: impl Iterator<Item = &'a DynamicWireCable> + Clone,
    origin: Vec3,
    dir: Vec3,
) -> Option<HeldEnd> {
    let off_ray = |end: &HeldEnd| {
        let Some(c) = cables.clone().find(|c| c.cable == end.cable) else {
            return f32::MAX;
        };
        let n = c.nodes.len();
        let node = if end.end == CableEnd::A { c.nodes[2] } else { c.nodes[n - 3] };
        let to = node - origin;
        (to - dir * to.dot(dir).max(0.0)).length()
    };
    ends.min_by(|a, b| off_ray(a).total_cmp(&off_ray(b)))
}

/// The id of a wire, "Wire_HV_Spark_1": what its name in the player's language goes by.
pub fn cable_id(cable: usize) -> &'static str {
    CABLE_SPECS[cable].name
}

/// A wire for logs and tests: "HV Spark 1" for `Wire_HV_Spark_1`.
pub fn cable_label(cable: usize) -> String {
    CABLE_SPECS[cable].name.trim_start_matches("Wire_").replace('_', " ")
}

struct CableSpec {
    name: &'static str,
    end_a: &'static str,
    end_b: &'static str,
    gauge: Gauge,
    radius: f32,
    segments: usize,
    slack: f32,
    color: Color,
    is_engine_bay: bool,
    /// Vehicle-local clip points (chassis harnesses run under the floor frame), while both ends
    /// are where they were built.
    frame_pins: &'static [(f32, Vec3)],
}

/// One wire's Verlet nodes, in vehicle-local coordinates.
#[derive(Component)]
pub struct DynamicWireCable {
    pub cable: usize,
    seg_len: f32,
    pub nodes: Vec<Vec3>,
    pub prev_nodes: Vec<Vec3>,
    mesh_handle: Handle<Mesh>,
}

/// The boot on one end of a wire. It can be picked up while that end hangs.
#[derive(Component, Debug, Clone, Copy)]
pub struct CablePlug {
    pub cable: usize,
    pub end: CableEnd,
}

#[derive(Resource, Default)]
pub struct FlexibleWiringState {
    pub spawned: bool,
    pub active_cable_count: usize,
    pub disconnected_count: usize,
    /// Hanging length of each wire, m.
    rest_len: [f32; CABLE_COUNT],
    /// World places of loose ends that are live.
    pub live_sparks: Vec<Vec3>,
    carry_s: f32,
}

impl FlexibleWiringState {
    /// How far from the plugged end the other can be taken, m. Unlimited until the cables exist.
    pub fn reach(&self, cable: usize) -> f32 {
        if self.spawned { self.rest_len[cable] * REACH } else { f32::INFINITY }
    }
}

/// Whole fixed steps in the time that has passed. What does not make a step is kept; a long
/// hitch is dropped beyond `MAX_STEPS`.
fn take_steps(carry: &mut f32, dt: f32) -> u32 {
    *carry += dt;
    let due = (*carry / STEP_S) as u32;
    *carry -= due as f32 * STEP_S;
    due.min(MAX_STEPS)
}

/// `target` pulled back to within `max` of `anchor`.
fn clamp_reach(anchor: Vec3, target: Vec3, max: f32) -> Vec3 {
    anchor + (target - anchor).clamp_length_max(max)
}

const RADIAL_SEGS: usize = 6;

/// The terminals a wire is made to join.
pub(crate) fn cable_ends(cable: usize) -> (&'static str, &'static str) {
    CABLE_SPECS.get(cable).map_or(("", ""), |c| (c.end_a, c.end_b))
}

// All 15 dynamic flexible UAZ-452 cables mapped between verified snapped Conn_* terminals
// (Bevy local coords: +Z front, +Y up, +X driver LEFT).
const CABLE_SPECS: [CableSpec; CABLE_COUNT] = [
    CableSpec {
        name: "Wire_HV_CoilToDist",
        end_a: "Conn_Coil_HV",
        end_b: "Conn_Dist_Center",
        gauge: Gauge::HighTension,
        radius: 0.0046,
        segments: 12,
        slack: 1.24,
        color: Color::srgb(0.32, 0.08, 0.06),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_1",
        end_a: "Conn_Dist_1",
        end_b: "Conn_SparkPlug_1",
        gauge: Gauge::HighTension,
        radius: 0.0038,
        segments: 11,
        slack: 1.28,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_2",
        end_a: "Conn_Dist_2",
        end_b: "Conn_SparkPlug_2",
        gauge: Gauge::HighTension,
        radius: 0.0038,
        segments: 10,
        slack: 1.32,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_3",
        end_a: "Conn_Dist_3",
        end_b: "Conn_SparkPlug_3",
        gauge: Gauge::HighTension,
        radius: 0.0038,
        segments: 11,
        slack: 1.30,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_HV_Spark_4",
        end_a: "Conn_Dist_4",
        end_b: "Conn_SparkPlug_4",
        gauge: Gauge::HighTension,
        radius: 0.0038,
        segments: 12,
        slack: 1.24,
        color: Color::srgb(0.08, 0.08, 0.09),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Power_BatToStarter",
        end_a: "Conn_Battery_Pos",
        end_b: "Conn_Starter",
        gauge: Gauge::Power,
        radius: 0.0068,
        segments: 14,
        slack: 1.22,
        color: Color::srgb(0.68, 0.08, 0.06),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Power_BatGround",
        end_a: "Conn_Battery_Neg",
        end_b: GROUND,
        gauge: Gauge::Power,
        radius: 0.0064,
        segments: 12,
        slack: 1.25,
        color: Color::srgb(0.07, 0.07, 0.07),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Charging_AltToBat",
        end_a: "Conn_Alternator",
        end_b: "Conn_Battery_Pos",
        gauge: Gauge::Power,
        radius: 0.0044,
        segments: 14,
        slack: 1.20,
        color: Color::srgb(0.76, 0.56, 0.14),
        is_engine_bay: true,
        frame_pins: &[],
    },
    CableSpec {
        name: "Wire_Ign_CoilToFuse",
        end_a: "Conn_Coil_Low",
        end_b: "Conn_FuseBox",
        gauge: Gauge::Wire,
        radius: 0.0036,
        segments: 14,
        slack: 1.16,
        color: Color::srgb(0.14, 0.34, 0.68),
        is_engine_bay: true,
        frame_pins: &[(0.5, Vec3::new(0.05, 1.00, 1.62))],
    },
    CableSpec {
        name: "Wire_Lights_Front_L",
        end_a: "Conn_FuseBox",
        end_b: "Conn_Headlight_L",
        gauge: Gauge::Wire,
        radius: 0.0034,
        segments: 12,
        slack: 1.12,
        color: Color::srgb(0.18, 0.48, 0.24),
        is_engine_bay: false,
        frame_pins: &[(0.5, Vec3::new(0.32, 0.96, 1.94))],
    },
    CableSpec {
        name: "Wire_Lights_Front_R",
        end_a: "Conn_FuseBox",
        end_b: "Conn_Headlight_R",
        gauge: Gauge::Wire,
        radius: 0.0034,
        segments: 12,
        slack: 1.14,
        color: Color::srgb(0.22, 0.52, 0.28),
        is_engine_bay: false,
        frame_pins: &[(0.5, Vec3::new(-0.36, 0.96, 1.92))],
    },
    CableSpec {
        name: "Wire_Chassis_Rear_L",
        end_a: "Conn_FuseBox",
        end_b: "Conn_Taillight_L",
        gauge: Gauge::Wire,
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
        end_a: "Conn_FuseBox",
        end_b: "Conn_Taillight_R",
        gauge: Gauge::Wire,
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
        end_a: "Conn_FuseBox",
        end_b: "Conn_FuelSender_L_Plug",
        gauge: Gauge::Wire,
        radius: 0.0028,
        segments: 14,
        slack: 1.09,
        color: Color::srgb(0.62, 0.50, 0.28),
        is_engine_bay: false,
        frame_pins: &[(0.45, Vec3::new(-0.48, 0.68, 0.85))],
    },
    CableSpec {
        name: "Wire_FuelSender_R",
        end_a: "Conn_FuseBox",
        end_b: "Conn_FuelSender_R_Plug",
        gauge: Gauge::Wire,
        radius: 0.0028,
        segments: 14,
        slack: 1.09,
        color: Color::srgb(0.52, 0.54, 0.56),
        is_engine_bay: false,
        frame_pins: &[(0.45, Vec3::new(0.48, 0.68, 0.85))],
    },
];

/// Verlet cables between `Conn_*` terminals.
pub struct FlexibleWiringPlugin;

impl Plugin for FlexibleWiringPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FlexibleWiringState>()
            .init_resource::<Harness>()
            .init_resource::<HeldCable>()
            .add_systems(
                PostUpdate,
                (spawn_flexible_cables, step_and_rebuild_cables)
                    .chain()
                    .after(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// Where the terminals are, in vehicle-local coordinates. Those on the engine go with its shake.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Terminals<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    gtf_q: Query<'w, 's, &'static GlobalTransform>,
    blocks_q: Query<'w, 's, (&'static DetachablePart, &'static Transform)>,
}

/// Terminals bolted to the engine or its accessories.
fn on_engine(terminal: &str) -> bool {
    terminal.starts_with("Conn_Coil_")
        || terminal.starts_with("Conn_Dist_")
        || terminal.starts_with("Conn_SparkPlug_")
        || matches!(terminal, "Conn_Alternator" | "Conn_Starter" | GROUND)
}

impl Terminals<'_, '_> {
    pub fn root(&self) -> Option<GlobalTransform> {
        self.registry.root.and_then(|r| self.gtf_q.get(r).ok()).copied()
    }

    /// How low a free part of this wire can hang, m above the van's floor line. A wire in the
    /// engine bay lies on the engine while there is one, a little under its lower terminal.
    fn floor(&self, cable: usize) -> f32 {
        const UNDER_THE_VAN: f32 = 0.04;
        let spec = &CABLE_SPECS[cable];
        let engine = self.registry.engine_block.and_then(|b| self.blocks_q.get(b).ok());
        if !spec.is_engine_bay || !engine.is_some_and(|(part, _)| part.installed) {
            return UNDER_THE_VAN;
        }
        match (self.local(spec.end_a), self.local(spec.end_b)) {
            (Some(a), Some(b)) => a.y.min(b.y) - 0.04,
            _ => UNDER_THE_VAN,
        }
    }

    pub fn local(&self, terminal: &str) -> Option<Vec3> {
        let into_van = self.root()?.affine().inverse();
        let at = if terminal == GROUND {
            GROUND_LOCAL
        } else {
            let node = *self.registry.connectors_by_name.get(terminal)?;
            into_van.transform_point3(self.gtf_q.get(node).ok()?.translation())
        };
        let block = self.registry.engine_block.filter(|_| on_engine(terminal));
        let Some((part, shake)) = block.and_then(|b| self.blocks_q.get(b).ok()) else {
            return Some(at);
        };
        if !part.installed {
            return Some(at);
        }
        let pivot = self.registry.engine_block
            .and_then(|b| self.gtf_q.get(b).ok())
            .map_or(Vec3::ZERO, |g| into_van.transform_point3(g.translation()));
        Some(pivot + shake.rotation * (at - pivot))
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
    terminals: Terminals,
    mut state: ResMut<FlexibleWiringState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if state.spawned || !terminals.registry.vehicle_ready {
        return;
    }
    let Some(root) = terminals.registry.root else {
        return;
    };

    let boot = meshes.add(Mesh::from(Cylinder::new(1.0, 1.0)));
    let mut count = 0usize;
    for (cable, spec) in CABLE_SPECS.iter().enumerate() {
        let (Some(pa), Some(pb)) = (terminals.local(spec.end_a), terminals.local(spec.end_b)) else {
            continue;
        };
        let n = spec.segments + 1;
        let mut nodes = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32;
            let sag = (t * std::f32::consts::PI).sin() * (pa.distance(pb) * 0.08).clamp(0.02, 0.14);
            nodes.push(pa.lerp(pb, t) - Vec3::Y * sag);
        }
        let seg_len = (pa.distance(pb) * spec.slack / spec.segments as f32).max(0.015);
        state.rest_len[cable] = seg_len * spec.segments as f32;
        let mesh_handle = meshes.add(build_initial_tube_mesh(n));
        let mat_handle = mats.add(StandardMaterial {
            base_color: spec.color,
            perceptual_roughness: 0.62,
            metallic: 0.05,
            ..default()
        });

        commands.spawn((
            Name::new(spec.name),
            DynamicWireCable {
                cable,
                seg_len,
                prev_nodes: nodes.clone(),
                nodes,
                mesh_handle: mesh_handle.clone(),
            },
            Mesh3d(mesh_handle),
            MeshMaterial3d(mat_handle.clone()),
            Transform::IDENTITY,
            ChildOf(root),
        ));
        for (end, terminal) in [(CableEnd::A, spec.end_a), (CableEnd::B, spec.end_b)] {
            if terminal == GROUND {
                continue;
            }
            // Twice and a half the wire across, 28 mm long.
            let size = Vec3::new(spec.radius * 2.5, 0.028, spec.radius * 2.5);
            commands.spawn((
                Name::new(format!("{}_Plug", spec.name)),
                CablePlug { cable, end },
                Mesh3d(boot.clone()),
                MeshMaterial3d(mat_handle.clone()),
                Transform::from_translation(if end == CableEnd::A { pa } else { pb }).with_scale(size),
                ChildOf(root),
                Sensor,
                ColliderDisabled,
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                // In the boot's own units: the scale above is applied to it.
                Collider::sphere(1.0),
            ));
        }
        count += 1;
    }

    state.spawned = true;
    state.active_cable_count = count;
    info!("FlexibleWiringPlugin spawned {count} dynamic Verlet cables.");
}

/// What shakes the free nodes this step.
struct Shake {
    engine: f32,
    bumps: f32,
    time: f32,
}

/// One 60 Hz step of one wire, in the van's frame.
#[allow(clippy::too_many_arguments)]
fn step_cable(
    cable: &mut DynamicWireCable,
    pin_a: Option<Vec3>,
    pin_b: Option<Vec3>,
    clips: bool,
    floor: f32,
    gravity: Vec3,
    shake: &Shake,
) {
    let spec = &CABLE_SPECS[cable.cable];
    let n = cable.nodes.len();
    if n < 2 {
        return;
    }
    let dt2 = STEP_S * STEP_S;
    let vib = if spec.is_engine_bay { shake.engine } else { shake.engine * 0.2 };
    let (t, bumps, seed) = (shake.time, shake.bumps, spec.radius * 7919.0);
    for i in 0..n {
        let cur = cable.nodes[i];
        let vel = (cur - cable.prev_nodes[i]) * 0.88;
        let sway = Vec3::new(
            (t * 24.0 + i as f32 * 0.9 + seed).sin() * vib * 0.75 + (t * 6.5 + i as f32).cos() * bumps,
            (t * 19.0 + i as f32 * 1.3 + seed).cos() * vib * 0.35,
            (t * 28.0 + i as f32 * 0.7 + seed).sin() * vib * 0.55,
        );
        cable.prev_nodes[i] = cur;
        let mut next = cur + vel + (gravity + sway) * dt2;
        next.y = next.y.max(floor);
        cable.nodes[i] = next;
    }

    let seg_len = cable.seg_len;
    for _ in 0..4 {
        if let Some(pa) = pin_a {
            cable.nodes[0] = pa;
        }
        if let Some(pb) = pin_b {
            cable.nodes[n - 1] = pb;
        }
        if clips {
            for &(frac, at) in spec.frame_pins {
                let i = ((n - 1) as f32 * frac).round() as usize;
                if i > 0 && i < n - 1 {
                    cable.nodes[i] = at;
                }
            }
        }
        for i in 0..(n - 1) {
            let (a, b) = (cable.nodes[i], cable.nodes[i + 1]);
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
}

#[allow(clippy::too_many_arguments)]
fn step_and_rebuild_cables(
    mut commands: Commands,
    time: Res<Time>,
    terminals: Terminals,
    sim: Res<EngineSimState>,
    harness: Res<Harness>,
    mut held: ResMut<HeldCable>,
    mut hands: ResMut<super::inventory::HandsState>,
    mut state: ResMut<FlexibleWiringState>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    mut cables_q: Query<&mut DynamicWireCable>,
    mut plugs_q: Query<(Entity, &CablePlug, &mut Transform, Has<ColliderDisabled>), Without<DetachablePart>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !state.spawned {
        return;
    }
    let Some(root) = terminals.root() else {
        return;
    };
    let into_van = root.affine().inverse();
    if sim.driving_mode && held.held.is_some() {
        held.held = None;
    }
    let hand = cam_q
        .single()
        .ok()
        .map(|c| into_van.transform_point3(c.compute_transform().transform_point(Vec3::new(0.24, -0.22, -0.58))));
    let gravity = into_van.transform_vector3(Vec3::NEG_Y).normalize_or(Vec3::NEG_Y) * 5.8;

    let engine = if sim.running {
        0.18 + sim.misfire_count as f32 * 0.28 + (1.0 - (sim.rpm / 3500.0).clamp(0.0, 1.0)) * 0.22
    } else if sim.starter_cranking {
        0.35
    } else {
        0.0
    };
    let bumps = (sim.veh_speed.abs() * 0.14) * (1.0 + sim.mud_factor * 1.8);

    let steps = take_steps(&mut state.carry_s, time.delta_secs());
    state.disconnected_count = harness.loose_count();
    state.live_sparks.clear();
    for mut cable in &mut cables_q {
        let i = cable.cable;
        let mut pins = [CableEnd::A, CableEnd::B].map(|end| harness.at(i, end).and_then(|t| terminals.local(t)));
        if let Some(end) = held.held.filter(|h| h.cable == i).map(|h| h.end)
            && let (Some(hand), Some(anchor)) = (hand, pins[end.other().index()])
        {
            let at = clamp_reach(anchor, hand, state.reach(i));
            if at.distance(hand) > HAND_SLIP_M {
                held.held = None;
                hands.notify(LocKey::WireSlipsOut.with(Arg::name(cable_id(i))));
            } else {
                pins[end.index()] = Some(at);
            }
        }
        let floor = terminals.floor(i);
        for step in 0..steps {
            let shake = Shake { engine, bumps, time: time.elapsed_secs() + step as f32 * STEP_S };
            step_cable(&mut cable, pins[0], pins[1], harness.factory(i), floor, gravity, &shake);
        }
        let power = Power {
            spark: sim.running || (sim.starter_cranking && sim.starter_powered),
            battery: sim.battery_live,
            charging: sim.running && sim.has_v_belt,
            ignition: sim.ignition_on && sim.battery_live,
            lamps: sim.headlights_on && sim.battery_live,
        };
        if let Some(end) = harness.hot_loose_end(i, &power) {
            let n = if end == CableEnd::A { 0 } else { cable.nodes.len() - 1 };
            state.live_sparks.push(root.transform_point(cable.nodes[n]));
        }
        if steps > 0
            && let Some(mut mesh) = meshes.get_mut(&cable.mesh_handle)
        {
            update_tube_mesh(&mut mesh, &cable.nodes, CABLE_SPECS[i].radius);
        }
    }

    for (entity, plug, mut tf, disabled) in &mut plugs_q {
        let Some(cable) = cables_q.iter().find(|c| c.cable == plug.cable) else {
            continue;
        };
        let n = cable.nodes.len();
        let (tip, next) = match plug.end {
            CableEnd::A => (cable.nodes[0], cable.nodes[1]),
            CableEnd::B => (cable.nodes[n - 1], cable.nodes[n - 2]),
        };
        tf.translation = tip;
        if let Ok(along) = Dir3::new(next - tip) {
            tf.rotation = Quat::from_rotation_arc(Vec3::Y, *along);
        }
        // The crosshair finds a boot only while it hangs free: a plugged one is its terminal.
        let hangs = harness.at(plug.cable, plug.end).is_none()
            && held.held != Some(HeldEnd { cable: plug.cable, end: plug.end });
        if hangs == disabled {
            if hangs {
                commands.entity(entity).remove::<ColliderDisabled>();
            } else {
                commands.entity(entity).insert(ColliderDisabled);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plugin's own systems over a van that is only its terminals, away from the origin.
    fn van() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin, FlexibleWiringPlugin))
            .init_asset::<StandardMaterial>()
            .init_resource::<EngineSimState>()
            .init_resource::<super::super::inventory::HandsState>()
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(STEP_S)));
        let root = app.world_mut().spawn((Transform::from_xyz(5.0, 0.3, -2.0), Visibility::default())).id();
        let mut registry = BukhankaRegistry::default();
        (registry.root, registry.vehicle_ready) = (Some(root), true);
        for (i, terminal) in CABLE_SPECS.iter().flat_map(|c| [c.end_a, c.end_b]).filter(|&t| t != GROUND).enumerate() {
            registry.connectors_by_name.entry(terminal.to_owned()).or_insert_with(|| {
                // Spread along the van, a hand's width apart.
                let at = Vec3::new(0.2, 1.0, 1.0 - 0.1 * i as f32);
                app.world_mut().spawn((Transform::from_translation(at), ChildOf(root))).id()
            });
        }
        app.insert_resource(registry);
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }
        (app, root)
    }

    fn nodes(app: &mut App, name: &str) -> Vec<Vec3> {
        let wanted = cable(name);
        let mut q = app.world_mut().query::<&DynamicWireCable>();
        q.iter(app.world()).find(|c| c.cable == wanted).unwrap().nodes.clone()
    }

    #[test]
    fn only_the_wire_end_in_the_hand_comes_to_it_and_only_as_far_as_the_wire_is_long() {
        let (mut app, root) = van();
        assert_eq!(app.world().resource::<FlexibleWiringState>().active_cable_count, CABLE_COUNT);
        let terminals = app.world().resource::<BukhankaRegistry>().connectors_by_name.clone();
        let local = |app: &App, t: &str| app.world().get::<Transform>(terminals[t]).unwrap().translation;

        // One lead off and in the hand, another off and left alone.
        let held = end("Wire_HV_Spark_1", CableEnd::B);
        let left = end("Wire_HV_Spark_2", CableEnd::B);
        let mut harness = app.world_mut().resource_mut::<Harness>();
        harness.pull(held).unwrap();
        harness.pull(left).unwrap();
        app.world_mut().resource_mut::<HeldCable>().held = Some(held);
        let anchor = local(&app, "Conn_Dist_1");
        let reach = app.world().resource::<FlexibleWiringState>().reach(held.cable);
        // The camera stands where the hand is further off than the reach, but not a metre further.
        let hand = anchor + Vec3::X * (reach + 0.3);
        let eye = Transform::from_translation(hand - Vec3::new(0.24, -0.22, -0.58));
        app.world_mut().spawn((eye, PlayerCamera, ChildOf(root)));
        for _ in 0..90 {
            app.update();
        }
        let tip = *nodes(&mut app, "Wire_HV_Spark_1").last().unwrap();
        assert!(tip.abs_diff_eq(anchor + Vec3::X * reach, 1e-3), "{tip} for reach {reach} from {anchor}");
        let other = *nodes(&mut app, "Wire_HV_Spark_2").last().unwrap();
        assert!(other.y < local(&app, "Conn_SparkPlug_2").y - 0.05 && other.x < 0.35, "it hangs: {other}");
        // Its boot hangs with it, and can be aimed at.
        let mut plugs = app.world_mut().query::<(&CablePlug, &Transform, Has<ColliderDisabled>)>();
        for (plug, at, shut) in plugs.iter(app.world()) {
            let loose = plug.cable == left.cable && plug.end == left.end;
            assert_eq!(!shut, loose, "{} {:?}", CABLE_SPECS[plug.cable].name, plug.end);
            if loose {
                assert!(at.translation.abs_diff_eq(other, 1e-4), "{} {other}", at.translation);
            }
        }

        // Carried far off, it slips out of the hand.
        let mut cams = app.world_mut().query_filtered::<&mut Transform, With<PlayerCamera>>();
        cams.single_mut(app.world_mut()).unwrap().translation.x += 3.0;
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(app.world().resource::<HeldCable>().held, None);
    }

    fn cable(name: &str) -> usize {
        CABLE_SPECS.iter().position(|c| c.name == name).unwrap()
    }

    fn end(name: &str, end: CableEnd) -> HeldEnd {
        HeldEnd { cable: cable(name), end }
    }

    #[test]
    fn every_factory_wire_ends_on_terminals_of_its_own_kind() {
        for spec in &CABLE_SPECS {
            for terminal in [spec.end_a, spec.end_b] {
                assert_eq!(terminal_gauge(terminal), Some(spec.gauge), "{} on {terminal}", spec.name);
            }
        }
        let h = Harness::default();
        assert_eq!(h.loose_count(), 0);
        assert!(h.made("Conn_SparkPlug_1", "Conn_Dist_1") && h.made("Conn_Battery_Neg", GROUND));
        assert!(!h.made("Conn_SparkPlug_1", "Conn_Dist_2"));
    }

    #[test]
    fn a_lead_can_be_moved_to_the_wrong_plug_but_not_onto_another_lead() {
        let mut h = Harness::default();
        let one = end("Wire_HV_Spark_1", CableEnd::B);
        let two = end("Wire_HV_Spark_2", CableEnd::B);
        h.pull(one).unwrap();
        assert!(!h.made("Conn_Dist_1", "Conn_SparkPlug_1"));
        assert_eq!(h.loose_count(), 1);
        assert!(h.plug(one, "Conn_SparkPlug_2").is_err(), "lead 2 is there");
        assert!(h.plug(one, "Conn_FuseBox").is_err(), "a plug lead does not fit the fuse box");
        h.pull(two).unwrap();
        h.plug(one, "Conn_SparkPlug_2").unwrap();
        h.plug(two, "Conn_SparkPlug_1").unwrap();
        // Crossed leads: both circuits are wrong.
        assert!(!h.made("Conn_Dist_1", "Conn_SparkPlug_1") && h.made("Conn_Dist_1", "Conn_SparkPlug_2"));
    }

    #[test]
    fn one_end_of_a_wire_stays_on_and_the_earth_lug_is_bolted() {
        let mut h = Harness::default();
        h.pull(end("Wire_HV_Spark_3", CableEnd::A)).unwrap();
        assert!(h.pull(end("Wire_HV_Spark_3", CableEnd::B)).is_err());
        assert!(h.pull(end("Wire_Power_BatGround", CableEnd::B)).is_err());
        // The earth cable's other end can go to the positive post, beside the starter cable.
        let earth = end("Wire_Power_BatGround", CableEnd::A);
        h.pull(earth).unwrap();
        h.plug(earth, "Conn_Battery_Pos").unwrap();
        assert!(h.made("Conn_Battery_Pos", GROUND));
    }

    #[test]
    fn only_a_lead_fed_by_the_distributor_sparks() {
        let mut h = Harness::default();
        let lead = cable("Wire_HV_Spark_4");
        h.pull(HeldEnd { cable: lead, end: CableEnd::B }).unwrap();
        let turning = Power { spark: true, ..default() };
        assert_eq!(h.hot_loose_end(lead, &turning), Some(CableEnd::B));
        assert_eq!(h.hot_loose_end(lead, &Power::default()), None);
        h.plug(HeldEnd { cable: lead, end: CableEnd::B }, "Conn_SparkPlug_4").unwrap();
        h.pull(HeldEnd { cable: lead, end: CableEnd::A }).unwrap();
        assert_eq!(h.hot_loose_end(lead, &turning), None);
    }

    #[test]
    fn a_battery_cable_sparks_with_the_engine_off() {
        let mut h = Harness::default();
        let feed = cable("Wire_Power_BatToStarter");
        let battery = Power { battery: true, ..default() };
        h.pull(HeldEnd { cable: feed, end: CableEnd::B }).unwrap();
        assert_eq!(h.hot_loose_end(feed, &battery), Some(CableEnd::B));
        // With the earth off there is no circuit.
        assert_eq!(h.hot_loose_end(feed, &Power::default()), None);
        // Pulled at the battery instead, what hangs is dead.
        h.plug(HeldEnd { cable: feed, end: CableEnd::B }, "Conn_Starter").unwrap();
        h.pull(HeldEnd { cable: feed, end: CableEnd::A }).unwrap();
        assert_eq!(h.hot_loose_end(feed, &battery), None);
    }

    #[test]
    fn a_sender_wire_follows_the_key_and_a_lamp_wire_the_switch() {
        let mut h = Harness::default();
        for (name, keyed) in [("Wire_FuelSender_L", true), ("Wire_Lights_Front_L", false)] {
            let wire = cable(name);
            let end = if h.at(wire, CableEnd::A) == Some("Conn_FuseBox") { CableEnd::B } else { CableEnd::A };
            h.pull(HeldEnd { cable: wire, end }).unwrap();
            let key_on = Power { ignition: true, ..default() };
            let lamps_on = Power { lamps: true, ..default() };
            assert_eq!(h.hot_loose_end(wire, &key_on).is_some(), keyed, "{name}");
            assert_eq!(h.hot_loose_end(wire, &lamps_on).is_some(), !keyed, "{name}");
        }
    }

    #[test]
    fn steps_run_at_sixty_hertz_and_never_more_than_three_a_frame() {
        let mut carry = 0.0;
        let ran: u32 = (0..144).map(|_| take_steps(&mut carry, 1.0 / 144.0)).sum();
        assert!((59..=60).contains(&ran), "{ran} steps in one second at 144 fps");
        let mut carry = 0.0;
        assert_eq!(take_steps(&mut carry, 0.5), MAX_STEPS);
        assert!(carry < STEP_S, "the hitch is not paid back later: {carry}");
    }

    #[test]
    fn a_wire_in_the_hand_stops_at_its_reach() {
        let anchor = Vec3::new(1.0, 1.0, 1.0);
        assert_eq!(clamp_reach(anchor, anchor + Vec3::X * 0.1, 0.2), anchor + Vec3::X * 0.1);
        assert!(clamp_reach(anchor, anchor + Vec3::X * 2.0, 0.2).abs_diff_eq(anchor + Vec3::X * 0.2, 1e-6));
    }
}
