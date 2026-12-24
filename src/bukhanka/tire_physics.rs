use avian3d::prelude::*;
use bevy::math::Affine3A;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart, WheelCorner};
use super::engine_sim::EngineSimState;
use super::environment::terrain_height_at;
use super::i18n::LocKey;
use super::inventory::{HandsState, MechanicSfx, PhysicalItem};
use super::surface::Surface;
use super::wheels::{index_of, is_tyre, mount_world, rim_of, spec_for, tyre_of};

/// What is actually bolted onto the rim. Winter is the default: the game is set in a cold yard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum TireCompound {
    Summer,
    #[default]
    Winter,
    Studded,
    Chains,
}

impl TireCompound {
    /// Grip multiplier for this compound on a given surface.
    pub fn mu_mul(self, surface: Surface) -> f32 {
        use Surface::*;
        match self {
            Self::Summer => match surface {
                Ice => 0.55,
                PackedSnow => 0.62,
                DeepSnow => 0.60,
                Mud => 0.85,
                Asphalt | WetAsphalt => 1.0,
                Dirt | Grass => 1.0,
            },
            Self::Winter => match surface {
                Ice => 1.25,
                PackedSnow => 1.35,
                DeepSnow => 1.30,
                Asphalt | WetAsphalt => 0.97,
                _ => 1.0,
            },
            Self::Studded => match surface {
                Ice => 1.75,
                PackedSnow => 1.30,
                DeepSnow => 1.20,
                Asphalt => 0.90,
                WetAsphalt => 0.92,
                _ => 1.0,
            },
            Self::Chains => match surface {
                Ice => 1.45,
                PackedSnow => 1.45,
                DeepSnow => 1.40,
                Mud => 1.35,
                Asphalt => 0.78,
                WetAsphalt => 0.80,
                Dirt | Grass => 1.10,
            },
        }
    }

    pub fn key(self) -> LocKey {
        match self {
            Self::Summer => LocKey::TyreSummer,
            Self::Winter => LocKey::TyreWinter,
            Self::Studded => LocKey::TyreStudded,
            Self::Chains => LocKey::TyreChains,
        }
    }

    /// The compound in a loose tyre's `PhysicalItem::label`: an id, `inventory::item_name` reads it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Summer => "Summer",
            Self::Winter => "Winter",
            Self::Studded => "Studded",
            Self::Chains => "Chains",
        }
    }
}

/// Per-wheel physical tire health & pressure component attached to `Part_Wheel_Rim_*`.
#[derive(Component, Debug, Clone)]
pub struct TireState {
    pub corner: WheelCorner,
    pub pressure_bar: f32,
    pub target_bar: f32,
    pub punctured: bool,
    pub leak_rate_bar_s: f32,
    pub tread_wear: f32,
    pub grip_multiplier: f32,
    pub installed: bool,
    pub compound: TireCompound,
    /// The set of chains wrapped over the tyre, out of sight while it is on.
    pub chains: Option<Entity>,
}

impl Default for TireState {
    fn default() -> Self {
        Self {
            corner: WheelCorner::FrontLeft,
            pressure_bar: 2.2,
            target_bar: 2.2,
            punctured: false,
            leak_rate_bar_s: 0.0,
            tread_wear: 0.04,
            grip_multiplier: 1.0,
            installed: true,
            compound: TireCompound::Winter,
            chains: None,
        }
    }
}

/// What makes one tyre different from another: it goes where the tyre goes.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Tyre {
    pub compound: TireCompound,
    pub pressure_bar: f32,
    pub punctured: bool,
    pub leak_rate_bar_s: f32,
    pub tread_wear: f32,
}

impl TireState {
    pub fn tyre(&self) -> Tyre {
        Tyre {
            compound: self.compound,
            pressure_bar: self.pressure_bar,
            punctured: self.punctured,
            leak_rate_bar_s: self.leak_rate_bar_s,
            tread_wear: self.tread_wear,
        }
    }

    pub fn set_tyre(&mut self, tyre: Tyre) {
        let Tyre { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear } = tyre;
        (self.compound, self.pressure_bar, self.tread_wear) = (compound, pressure_bar, tread_wear);
        (self.punctured, self.leak_rate_bar_s) = (punctured, leak_rate_bar_s);
        self.recompute_grip();
    }

    /// What meets the road.
    pub fn tread(&self) -> TireCompound {
        if self.chains.is_some() { TireCompound::Chains } else { self.compound }
    }

    pub fn flatness(&self) -> f32 {
        (1.0 - (self.pressure_bar / self.target_bar).clamp(0.0, 1.0)).clamp(0.0, 1.0)
    }

    pub fn recompute_grip(&mut self) {
        let p_ratio = (self.pressure_bar / self.target_bar).clamp(0.0, 1.2);
        let pressure_grip = if p_ratio < 0.25 {
            0.38
        } else if p_ratio < 0.75 {
            0.55 + (p_ratio - 0.25) * 0.85
        } else {
            1.0 - ((p_ratio - 1.0).abs() * 0.22)
        };
        let wear_grip = (1.0 - self.tread_wear * 0.34).clamp(0.62, 1.0);
        self.grip_multiplier = (pressure_grip * wear_grip).clamp(0.32, 1.05);
    }
}

#[derive(Clone, Debug)]
pub struct TireSnapshot {
    pub corner: WheelCorner,
    pub pressure_bar: f32,
    pub punctured: bool,
    pub tread_wear: f32,
    pub grip_multiplier: f32,
    pub compound: TireCompound,
    /// False for a rim that runs without its tyre.
    pub tyred: bool,
}

/// Shared tire physics readout consumed by `engine_sim.rs`, `effects.rs`, and `ui.rs`.
#[derive(Resource, Debug, Clone)]
pub struct VehicleTiresState {
    pub tires: [TireSnapshot; 4], // [FL, FR, RL, RR]
    pub spare_pressure_bar: f32,
    pub spare_available: bool,
    pub attached_entities: bool,
    pub steering_pull: f32,
    pub steering_shake: f32,
    pub rolling_drag_mul: f32,
    pub avg_grip: f32,
    pub any_hissing: bool,
    pub flat_thump_intensity: f32,
    pub hazard_positions: Vec<Vec2>,
    pub thump_phase_prev: f32,
}

impl Default for VehicleTiresState {
    fn default() -> Self {
        Self {
            tires: [
                TireSnapshot { corner: WheelCorner::FrontLeft, pressure_bar: 2.2, punctured: false, tread_wear: 0.05, grip_multiplier: 1.0, compound: TireCompound::Winter, tyred: true },
                TireSnapshot { corner: WheelCorner::FrontRight, pressure_bar: 2.2, punctured: false, tread_wear: 0.06, grip_multiplier: 1.0, compound: TireCompound::Winter, tyred: true },
                TireSnapshot { corner: WheelCorner::RearLeft, pressure_bar: 2.2, punctured: false, tread_wear: 0.08, grip_multiplier: 1.0, compound: TireCompound::Winter, tyred: true },
                TireSnapshot { corner: WheelCorner::RearRight, pressure_bar: 2.2, punctured: false, tread_wear: 0.07, grip_multiplier: 1.0, compound: TireCompound::Winter, tyred: true },
            ],
            spare_pressure_bar: 2.2,
            spare_available: true,
            attached_entities: false,
            steering_pull: 0.0,
            steering_shake: 0.0,
            rolling_drag_mul: 1.0,
            avg_grip: 1.0,
            any_hissing: false,
            flat_thump_intensity: 0.0,
            hazard_positions: vec![
                Vec2::new(2.1, 18.5),
                Vec2::new(-1.8, 25.4),
                Vec2::new(3.9, 34.2),
                Vec2::new(-3.2, 42.8),
                Vec2::new(6.8, 49.0),
                Vec2::new(-11.8, 30.5),
            ],
            thump_phase_prev: 0.0,
        }
    }
}

impl VehicleTiresState {
    pub fn corner_index(corner: WheelCorner) -> usize {
        index_of(corner)
    }

    pub fn any_punctured(&self) -> bool {
        self.tires.iter().any(|t| t.punctured || t.pressure_bar < 0.85)
    }
}

/// Steering angle that flat tyres add, rad; `flat` is `[FL, FR, RL, RR]`, each 0 at full
/// pressure and 1 at none.
pub fn steering_pull(flat: [f32; 4], speed_abs: f32) -> f32 {
    // A positive steering angle turns the nose to +X. The left-hand wheels of `wheels.rs` sit at
    // -X, so a flat one there steers negative.
    let [fl, fr, rl, rr] = flat;
    ((fr + rr * 0.45) - (fl + rl * 0.45)) * 0.24 * (speed_abs / 8.0).clamp(0.0, 1.0)
}

/// Marker on physical sharp-rock / nail hazards scattered along the off-road dirt track.
#[derive(Component)]
pub struct PunctureHazard {
    pub pos_xz: Vec2,
    pub radius: f32,
    pub triggered_cooldown: f32,
}

/// Marker on the foot pump in the garage (`Item_FootPump`), used to patch and pump flat tires.
#[derive(Component)]
pub struct FootPumpProp;

/// Outer radius of a tyre at full pressure, m.
pub const TYRE_RADIUS: f32 = 0.372;
/// How far a flat tyre lets its wheel down, m: the physics radius and the drawn one alike.
pub const FLAT_SINK_M: f32 = 0.085;
/// The bottom share of a tyre's height that flattens, and how much wider it gets at the ground.
const FLAT_ZONE: f32 = 0.30;
const FLAT_BULGE: f32 = 0.14;

/// Where a point of a tyre goes at `flat` 0..1, in the wheel's frame without its spin: the axle is
/// X and the ground is down.
pub fn squash(point: Vec3, flat: f32) -> Vec3 {
    let top = -TYRE_RADIUS * (1.0 - 2.0 * FLAT_ZONE);
    if point.y >= top {
        return point;
    }
    let zone = top + TYRE_RADIUS;
    let down = ((top - point.y) / zone).clamp(0.0, 1.0);
    let y = top - (top - point.y) * (1.0 - flat * FLAT_SINK_M / zone);
    Vec3::new(point.x * (1.0 + FLAT_BULGE * flat * down), y, point.z)
}

/// A tyre drawn out of shape: its own copies of its meshes, and what they were.
#[derive(Component)]
struct FlatTyre {
    meshes: Vec<FlatMesh>,
    /// Flatness and wheel angle the copies were last shaped for.
    drawn: Option<(f32, f32)>,
}

struct FlatMesh {
    primitive: Entity,
    shared: Handle<Mesh>,
    own: Handle<Mesh>,
    rest: Vec<[f32; 3]>,
    /// From the mesh to the wheel.
    place: Affine3A,
}

/// Per-wheel tire pressure, tread wear, road hazards, air-leak punctures,
/// visual flat-tire squish deformation, driving pull/shake, and repair/pump workflow.
pub struct TirePhysicsPlugin;

impl Plugin for TirePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VehicleTiresState>()
            .add_systems(Startup, spawn_road_hazards)
            .add_systems(Update, (attach_tire_components, shape_flat_tyres, label_tyres))
            .add_systems(
                FixedUpdate,
                step_tire_hazards_and_wear.before(PhysicsSystems::First),
            );
    }
}

fn spawn_road_hazards(
    mut commands: Commands,
    tires: Res<VehicleTiresState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let rock_mesh = meshes.add(Sphere::new(0.11).mesh().ico(0).unwrap_or_else(|_| Mesh::from(Cuboid::new(0.18, 0.12, 0.16))));
    let rock_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.30, 0.27),
        perceptual_roughness: 0.90,
        ..default()
    });
    let nail_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.45, 0.22, 0.14),
        metallic: 0.72,
        perceptual_roughness: 0.62,
        ..default()
    });
    let nail_mesh = meshes.add(Cuboid::new(0.28, 0.03, 0.09));

    for (i, &hz) in tires.hazard_positions.iter().enumerate() {
        let y = terrain_height_at(hz.x, hz.y);
        let is_nail_board = i % 2 == 1;
        commands.spawn((
            Name::new(format!("RoadHazard_{i}")),
            PunctureHazard {
                pos_xz: hz,
                radius: 0.52,
                triggered_cooldown: 0.0,
            },
            Mesh3d(if is_nail_board { nail_mesh.clone() } else { rock_mesh.clone() }),
            MeshMaterial3d(if is_nail_board { nail_mat.clone() } else { rock_mat.clone() }),
            Transform::from_xyz(hz.x, y + 0.03, hz.y)
                .with_rotation(Quat::from_rotation_y(i as f32 * 0.9))
                .with_scale(if is_nail_board { Vec3::ONE } else { Vec3::new(1.3, 0.72, 1.1) }),
        ));
    }

}

fn attach_tire_components(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut state: ResMut<VehicleTiresState>,
) {
    if state.attached_entities || !registry.vehicle_ready {
        return;
    }
    let mut attached = 0usize;
    for spec in &super::wheels::WHEEL_SPECS {
        if let Some(&rim_ent) = registry.parts_by_name.get(spec.rim_part_name) {
            commands.entity(rim_ent).insert(TireState {
                corner: spec.corner,
                ..default()
            });
            attached += 1;
        }
    }
    // The spare carries a tyre of its own; it is under no corner.
    if let Some(&spare) = registry.parts_by_name.get("Part_Wheel_Spare") {
        commands.entity(spare).insert(TireState { installed: false, ..default() });
    }
    if attached > 0 {
        state.attached_entities = true;
        let mapping: Vec<String> = super::wheels::WHEEL_SPECS
            .iter()
            .map(|spec| {
                format!(
                    "{:?}@{:+.3}x/{}",
                    spec.corner, spec.mount_local.x, spec.rim_part_name
                )
            })
            .collect();
        info!(
            "TirePhysicsPlugin attached TireState to {attached} wheels. Corner map: {}",
            mapping.join(" | ")
        );
    }
}

fn step_tire_hazards_and_wear(
    time: Res<Time>,
    sim: Res<EngineSimState>,
    registry: Res<BukhankaRegistry>,
    parts_q: Query<&DetachablePart>,
    mut state: ResMut<VehicleTiresState>,
    mut hands: ResMut<HandsState>,
    mut tires_q: Query<(Entity, &mut TireState)>,
    mut hazards_q: Query<&mut PunctureHazard>,
) {
    let dt = time.delta_secs().min(0.05);
    // Corner positions come from `wheels.rs` (FL is -X, matching the exported rims) so punctures,
    // wear and steering pull always land on the wheel the player is actually looking at.
    let corner_world_xz = |c: WheelCorner| -> Vec2 {
        let wp = mount_world(spec_for(c), sim.veh_pos, sim.veh_yaw);
        Vec2::new(wp.x, wp.z)
    };

    for mut hz in &mut hazards_q {
        if hz.triggered_cooldown > 0.0 {
            hz.triggered_cooldown = (hz.triggered_cooldown - dt).max(0.0);
        }
    }

    let mut any_hiss = false;
    let speed_abs = sim.veh_speed.abs();

    for (wheel, mut ts) in &mut tires_q {
        let part = parts_q.get(wheel).ok();
        // Only a road rim on its hub rolls; the spare and a wheel on the floor do not.
        let road = part.is_none_or(|p| p.name.starts_with("Part_Wheel_Rim_"));
        let mounted = road && part.is_none_or(|p| p.installed);
        let tyred = registry
            .parts_by_name
            .get(&part.map_or_else(|| spec_for(ts.corner).tyre_part_name.to_owned(), |p| tyre_of(&p.name)))
            .and_then(|&e| parts_q.get(e).ok())
            .is_none_or(|p| p.installed);
        if ts.installed != mounted {
            ts.installed = mounted;
        }
        let rolling = mounted && tyred;
        let w_xz = corner_world_xz(ts.corner);

        // 1. Check sharp road rocks & nail boards when rolling!
        if rolling && speed_abs > 0.45 && !ts.punctured {
            for mut hz in &mut hazards_q {
                if hz.triggered_cooldown <= 0.0 && w_xz.distance(hz.pos_xz) < hz.radius {
                    ts.punctured = true;
                    ts.leak_rate_bar_s = 0.26;
                    hz.triggered_cooldown = 4.0;
                    hands.notify(LocKey::TyrePuncture.with(ts.corner.key()));
                    hands.push_sfx(MechanicSfx::TireHiss);
                }
            }
        }

        // 2. Gradual realistic tread wear (accelerated off-road and when under-inflated!).
        if rolling && speed_abs > 0.2 {
            let under_mul = 1.0 + ts.flatness() * 3.5;
            let terrain_mul = 1.0 + sim.mud_factor * 1.4;
            ts.tread_wear = (ts.tread_wear + speed_abs * dt * 0.00018 * under_mul * terrain_mul).clamp(0.0, 1.0);
            // Very worn-out tire can blow out!
            if ts.tread_wear > 0.94 && !ts.punctured {
                ts.punctured = true;
                ts.leak_rate_bar_s = 0.45;
                hands.notify(LocKey::TyreBlowout.with(ts.corner.key()));
                hands.push_sfx(MechanicSfx::TireHiss);
            }
        }

        // 3. Air pressure hiss drop when punctured.
        if tyred && ts.punctured && ts.pressure_bar > 0.0 {
            ts.pressure_bar = (ts.pressure_bar - ts.leak_rate_bar_s * dt).max(0.0);
            any_hiss = true;
        }
        ts.recompute_grip();

        if !road {
            continue;
        }
        let idx = VehicleTiresState::corner_index(ts.corner);
        state.tires[idx] = TireSnapshot {
            corner: ts.corner,
            // A bare rim or an empty hub is not a flat tyre: nothing there pulls, shakes or thumps.
            pressure_bar: if rolling { ts.pressure_bar } else { 2.2 },
            punctured: rolling && ts.punctured,
            tread_wear: ts.tread_wear,
            grip_multiplier: ts.grip_multiplier,
            compound: ts.tread(),
            tyred,
        };
    }

    state.any_hissing = any_hiss;

    // Aggregate steering pull, shake, rolling resistance, and grip for `engine_sim.rs`.
    let flat_fl = 1.0 - (state.tires[0].pressure_bar / 2.2).clamp(0.0, 1.0);
    let flat_fr = 1.0 - (state.tires[1].pressure_bar / 2.2).clamp(0.0, 1.0);
    let flat_rl = 1.0 - (state.tires[2].pressure_bar / 2.2).clamp(0.0, 1.0);
    let flat_rr = 1.0 - (state.tires[3].pressure_bar / 2.2).clamp(0.0, 1.0);
    let max_flat = flat_fl.max(flat_fr).max(flat_rl).max(flat_rr);

    let speed_factor = (speed_abs / 8.0).clamp(0.0, 1.0);
    state.steering_pull = steering_pull([flat_fl, flat_fr, flat_rl, flat_rr], speed_abs);
    state.steering_shake = (sim.wheel_spin * 1.0).sin() * max_flat * 0.14 * speed_factor;
    state.rolling_drag_mul = 1.0 + (flat_fl + flat_fr + flat_rl + flat_rr) * 0.85;
    state.avg_grip = (state.tires[0].grip_multiplier
        + state.tires[1].grip_multiplier
        + state.tires[2].grip_multiplier
        + state.tires[3].grip_multiplier)
        * 0.25;
    state.flat_thump_intensity = max_flat * speed_factor;

    // Periodic flat-tire rubber thump audio synced strictly to wheel rotation!
    if max_flat > 0.35 && speed_abs > 0.8 {
        let rev_now = (sim.wheel_spin / std::f32::consts::TAU).floor();
        if (rev_now - state.thump_phase_prev).abs() >= 1.0 {
            state.thump_phase_prev = rev_now;
            hands.push_sfx(MechanicSfx::TireThump);
        }
    }
}

/// The set of chains on the parts shelf.
#[derive(Component)]
pub struct ChainSet;

/// Gives the shelf tyres what they are, and names every loose tyre after what it now is: tyres of
/// one size change places, and the name has to follow the rubber.
fn label_tyres(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    rims: Query<&TireState>,
    mut items: Query<(Entity, &mut PhysicalItem, Option<&Name>, Option<&DetachablePart>, Option<&Tyre>, Has<ChainSet>)>,
) {
    for (entity, mut item, name, part, shelf, chains) in &mut items {
        let node = name.map_or("", Name::as_str);
        if node == "Item_Spare_Chains" && !chains {
            commands.entity(entity).insert(ChainSet);
        }
        let tyre = match (shelf, part) {
            (Some(&tyre), _) => tyre,
            (None, Some(part)) if is_tyre(&part.name) => {
                let rim = registry.parts_by_name.get(&rim_of(&part.name)).and_then(|&e| rims.get(e).ok());
                let Some(rim) = rim else { continue };
                rim.tyre()
            }
            _ => {
                let compound = match node {
                    "Item_Spare_Tire_Summer" => TireCompound::Summer,
                    "Item_Spare_Tire_Winter" => TireCompound::Winter,
                    "Item_Spare_Tire_Studded" => TireCompound::Studded,
                    _ => continue,
                };
                commands.entity(entity).insert(TireState { compound, tread_wear: 0.0, ..default() }.tyre());
                continue;
            }
        };
        let label = format!("{} Tyre{}", tyre.compound.label(), if tyre.punctured { " (punctured)" } else { "" });
        if item.label != label {
            item.label = label;
        }
    }
}

/// Flattens the bottom of a mounted tyre by what it has lost in pressure. The mesh spins with the
/// wheel and the flat stays on the ground, so it is the vertices that move, not a transform.
#[allow(clippy::too_many_arguments)]
fn shape_flat_tyres(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    tires: Res<VehicleTiresState>,
    drive: Option<Res<super::drivetrain::DrivetrainState>>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts_q: Query<&DetachablePart>,
    children_q: Query<&Children>,
    tf_q: Query<&Transform>,
    mut mesh_q: Query<&mut Mesh3d>,
    mut flat_q: Query<&mut FlatTyre>,
) {
    let part = |name: &str| {
        let &entity = registry.parts_by_name.get(name)?;
        parts_q.get(entity).ok().map(|p| (entity, p.installed))
    };
    for (i, spec) in super::wheels::WHEEL_SPECS.iter().enumerate() {
        let Some((tyre, tyre_on)) = part(spec.tyre_part_name) else { continue };
        let mounted = tyre_on && part(spec.rim_part_name).is_none_or(|(_, on)| on);
        let flat = if mounted { 1.0 - (tires.tires[i].pressure_bar / 2.2).clamp(0.0, 1.0) } else { 0.0 };
        if flat < 0.01 {
            if let Ok(shaped) = flat_q.get(tyre) {
                for mesh in &shaped.meshes {
                    if let Ok(mut drawn) = mesh_q.get_mut(mesh.primitive) {
                        drawn.0 = mesh.shared.clone();
                    }
                }
                commands.entity(tyre).remove::<FlatTyre>();
            }
            continue;
        }
        let Ok(mut shaped) = flat_q.get_mut(tyre) else {
            let at = tf_q.get(tyre).copied().unwrap_or_default().compute_affine();
            let mut copies = Vec::new();
            for &child in children_q.get(tyre).into_iter().flatten() {
                let Ok(mut drawn) = mesh_q.get_mut(child) else { continue };
                let Some(mesh) = meshes.get(&drawn.0).cloned() else { continue };
                let Some(rest) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()) else {
                    continue;
                };
                let rest = rest.to_vec();
                let place = at * tf_q.get(child).copied().unwrap_or_default().compute_affine();
                let own = meshes.add(mesh);
                copies.push(FlatMesh {
                    primitive: child,
                    shared: std::mem::replace(&mut drawn.0, own.clone()),
                    own,
                    rest,
                    place,
                });
            }
            commands.entity(tyre).insert(FlatTyre { meshes: copies, drawn: None });
            continue;
        };
        let spin = drive.as_ref().map_or(0.0, |d| d.wheels[i].spin_angle);
        if shaped.drawn.is_some_and(|(f, s)| (f - flat).abs() < 0.002 && (s - spin).abs() < 0.01) {
            continue;
        }
        shaped.drawn = Some((flat, spin));
        let turn = Quat::from_rotation_x(spin);
        for copy in &shaped.meshes {
            let Some(mut mesh) = meshes.get_mut(&copy.own) else { continue };
            let back = copy.place.inverse();
            let points: Vec<[f32; 3]> = copy
                .rest
                .iter()
                .map(|&p| {
                    let level = turn * copy.place.transform_point3(Vec3::from(p));
                    back.transform_point3(turn.inverse() * squash(level, flat)).to_array()
                })
                .collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
        }
    }
}

/// Trigger a tire patch + pump or spare-wheel swap when interacting with a wheel rim while holding FootPump or Spare.
pub fn pump_or_repair_tire(
    tire: &mut TireState,
    hands: &mut HandsState,
) {
    if tire.punctured {
        tire.punctured = false;
        tire.leak_rate_bar_s = 0.0;
        tire.pressure_bar = (tire.pressure_bar + 0.55).min(tire.target_bar);
        hands.use_anim_timer = 0.35;
        hands.push_sfx(MechanicSfx::JackPump);
        hands.notify(LocKey::TyrePatched.with(tire.corner.key()).with(format!("{:.1}", tire.pressure_bar)));
    } else {
        tire.pressure_bar = (tire.pressure_bar + 0.45).min(tire.target_bar);
        hands.use_anim_timer = 0.30;
        hands.push_sfx(MechanicSfx::TireHiss);
        hands.notify(
            LocKey::TyrePumped
                .with(tire.corner.key())
                .with(format!("{:.1}", tire.pressure_bar))
                .with(format!("{:.1}", tire.target_bar)),
        );
    }
    tire.recompute_grip();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::assets::VehicleModule;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    fn rim(installed: bool) -> DetachablePart {
        DetachablePart {
            name: "Part_Wheel_Rim_FL".to_owned(),
            module: VehicleModule::FrameSuspension,
            installed,
            required_bolts: Vec::new(),
            mass_kg: 13.0,
            mount_parent: None,
            mount_local_tf: Transform::IDENTITY,
        }
    }

    /// Ten seconds at 8 m/s with a nail board under the front left corner.
    fn over_nails(installed: bool) -> (TireState, f32) {
        let mut world = World::new();
        world.init_resource::<HandsState>();
        world.init_resource::<BukhankaRegistry>();
        world.init_resource::<VehicleTiresState>();
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f32(1.0 / 60.0));
        world.insert_resource(time);
        let sim = EngineSimState { veh_speed: 8.0, ..default() };
        let under = mount_world(spec_for(WheelCorner::FrontLeft), sim.veh_pos, sim.veh_yaw);
        world.insert_resource(sim);
        world.spawn(PunctureHazard { pos_xz: Vec2::new(under.x, under.z), radius: 0.52, triggered_cooldown: 0.0 });
        let wheel = world.spawn((rim(installed), TireState::default())).id();
        for _ in 0..600 {
            world.run_system_once(step_tire_hazards_and_wear).unwrap();
        }
        let pull = world.resource::<VehicleTiresState>().tires[0].pressure_bar;
        (world.get::<TireState>(wheel).unwrap().clone(), pull)
    }

    #[test]
    fn a_flat_tyre_loses_underneath_what_the_wheel_drops() {
        let tread = Vec3::new(0.1145, -TYRE_RADIUS, 0.0);
        let down = squash(tread, 1.0);
        assert!((down.y - (-TYRE_RADIUS + FLAT_SINK_M)).abs() < 1e-6, "{down}");
        assert!((down.x / tread.x - 1.14).abs() < 1e-5, "{down}");
        // Only the bottom 30 % of its height moves.
        for p in [Vec3::new(0.11, TYRE_RADIUS, 0.0), Vec3::new(0.11, 0.0, TYRE_RADIUS), Vec3::new(0.11, -0.148, 0.0)] {
            assert_eq!(squash(p, 1.0), p);
        }
        assert_eq!(squash(tread, 0.0), tread);
    }

    #[test]
    fn a_tyre_mesh_is_flattened_below_however_the_wheel_has_turned() {
        let mut world = World::new();
        world.init_resource::<BukhankaRegistry>();
        world.init_resource::<VehicleTiresState>();
        world.init_resource::<Assets<Mesh>>();
        let mut drive = crate::bukhanka::drivetrain::DrivetrainState::default();
        drive.wheels[0].spin_angle = 2.0;
        world.insert_resource(drive);
        let ring: Vec<[f32; 3]> = (0..64)
            .map(|k| k as f32 / 64.0 * std::f32::consts::TAU)
            .map(|a| [0.1, TYRE_RADIUS * a.sin(), TYRE_RADIUS * a.cos()])
            .collect();
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::PointList, default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, ring);
        let shared = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let mut part = rim(true);
        part.name = "Part_Wheel_Tire_FL".to_owned();
        let tyre = world.spawn((part, Transform::IDENTITY)).id();
        let primitive = world.spawn((Mesh3d(shared.clone()), Transform::IDENTITY, ChildOf(tyre))).id();
        world.resource_mut::<BukhankaRegistry>().parts_by_name.insert("Part_Wheel_Tire_FL".to_owned(), tyre);
        world.resource_mut::<VehicleTiresState>().tires[0].pressure_bar = 0.0;
        let shape = world.register_system(shape_flat_tyres);
        world.run_system(shape).unwrap();
        world.run_system(shape).unwrap();
        let drawn = world.get::<Mesh3d>(primitive).unwrap().0.clone();
        assert_ne!(drawn, shared, "the other wheels keep the shared mesh");
        let lowest = |world: &World, mesh: &Handle<Mesh>| {
            let turn = Quat::from_rotation_x(2.0);
            let points = world.resource::<Assets<Mesh>>().get(mesh).unwrap();
            let points = points.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
            points.iter().map(|&p| (turn * Vec3::from(p)).y).fold(f32::MAX, f32::min)
        };
        let (flat, round) = (lowest(&world, &drawn), lowest(&world, &shared));
        assert!((flat - round - FLAT_SINK_M).abs() < 1e-3, "{round} -> {flat}");
        world.resource_mut::<VehicleTiresState>().tires[0].pressure_bar = 2.2;
        world.run_system(shape).unwrap();
        assert_eq!(world.get::<Mesh3d>(primitive).unwrap().0, shared);
    }

    #[test]
    fn only_a_mounted_wheel_wears_and_punctures() {
        let (mounted, _) = over_nails(true);
        assert!(mounted.installed && mounted.punctured && mounted.tread_wear > 0.04);
        let (off, shown) = over_nails(false);
        assert!(!off.installed && !off.punctured && off.tread_wear == 0.04 && off.pressure_bar == 2.2);
        assert_eq!(shown, 2.2);
    }
}
