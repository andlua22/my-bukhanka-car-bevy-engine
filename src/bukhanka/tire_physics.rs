use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, DetachablePart, WheelCorner};
use super::engine_sim::EngineSimState;
use super::environment::terrain_height_at;
use super::inventory::{HandsState, MechanicSfx};
use super::surface::Surface;
use super::wheels::{index_of, mount_world, spec_for, tyre_of};

/// What is actually bolted onto the rim. Winter is the default: the game is set in a cold yard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
        }
    }
}

impl TireState {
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
    pub hiss_cooldown: f32,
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
            hiss_cooldown: 0.0,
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

/// Marker on `Part_Wheel_Tire_*` child meshes so we visually deform/squish flat tires.
#[derive(Component)]
pub struct TireVisualMesh {
    pub corner: WheelCorner,
    pub rest_scale: Vec3,
    pub rest_pos: Vec3,
}

/// Per-wheel tire pressure, tread wear, road hazards, air-leak punctures,
/// visual flat-tire squish deformation, driving pull/shake, and repair/pump workflow.
pub struct TirePhysicsPlugin;

impl Plugin for TirePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VehicleTiresState>()
            .add_systems(Startup, spawn_road_hazards)
            .add_systems(Update, attach_tire_components)
            .add_systems(
                FixedUpdate,
                (
                    step_tire_hazards_and_wear,
                    apply_tire_deformation_and_forces,
                )
                    .chain()
                    .before(PhysicsSystems::First),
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
    tf_q: Query<&Transform>,
) {
    if state.attached_entities || !registry.vehicle_ready {
        return;
    }
    let rim_map = [
        ("Part_Wheel_Rim_FL", "Part_Wheel_Tire_FL", WheelCorner::FrontLeft),
        ("Part_Wheel_Rim_FR", "Part_Wheel_Tire_FR", WheelCorner::FrontRight),
        ("Part_Wheel_Rim_RL", "Part_Wheel_Tire_RL", WheelCorner::RearLeft),
        ("Part_Wheel_Rim_RR", "Part_Wheel_Tire_RR", WheelCorner::RearRight),
    ];
    let mut attached = 0usize;
    for (rim_name, tire_name, corner) in rim_map {
        if let Some(&rim_ent) = registry.parts_by_name.get(rim_name) {
            commands.entity(rim_ent).insert(TireState {
                corner,
                ..default()
            });
            attached += 1;
        }
        if let Some(&tire_ent) = registry.parts_by_name.get(tire_name) {
            let tf = tf_q.get(tire_ent).copied().unwrap_or(Transform::IDENTITY);
            commands.entity(tire_ent).insert(TireVisualMesh {
                corner,
                rest_scale: tf.scale,
                rest_pos: tf.translation,
            });
        }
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
                    hands.notify(format!("PUNCTURE! {:?} hit a sharp rock/nail!", ts.corner));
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
                hands.notify(format!("BLOWOUT! Worn {:?} tire blew!", ts.corner));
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
            compound: ts.compound,
            tyred,
        };
    }

    state.any_hissing = any_hiss;
    if any_hiss {
        state.hiss_cooldown -= dt;
        if state.hiss_cooldown <= 0.0 {
            state.hiss_cooldown = 1.35;
            hands.push_sfx(MechanicSfx::TireHiss);
        }
    }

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

fn apply_tire_deformation_and_forces(
    time: Res<Time>,
    state: Res<VehicleTiresState>,
    mut visuals_q: Query<
        (&TireVisualMesh, &mut Transform, Option<&super::assets::DetachablePart>),
        Without<super::inventory::PhysicalItem>,
    >,
) {
    let dt = time.delta_secs().min(0.05);
    // NOTE: the chassis lean from a deflated corner is produced by `suspension_physics`, which
    // shrinks that wheel's effective radius. Writing into `sim.veh_pitch/roll` here was dead code:
    // `sync_sim_state_from_dynamic_body` overwrites both from the rigid body every PostUpdate.

    // Squish visual tire meshes when deflated ONLY while installed on the wheel rim!
    // Detached/held/dropped tires are managed by PhysicalInventoryPlugin + Avian3D.
    for (tv, mut tf, part_opt) in &mut visuals_q {
        if part_opt.is_some_and(|p| !p.installed) {
            continue;
        }
        let idx = VehicleTiresState::corner_index(tv.corner);
        let flat = 1.0 - (state.tires[idx].pressure_bar / 2.2).clamp(0.0, 1.0);
        let want_scale = Vec3::new(
            tv.rest_scale.x * (1.0 + flat * 0.14),
            tv.rest_scale.y * (1.0 - flat * 0.085),
            tv.rest_scale.z * (1.0 - flat * 0.085),
        );
        tf.scale = tf.scale.lerp(want_scale, (dt * 8.0).min(1.0));
        tf.translation = tv.rest_pos;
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
        hands.notify(format!("Patched {:?} puncture & pumped to {:.1} bar!", tire.corner, tire.pressure_bar));
    } else {
        tire.pressure_bar = (tire.pressure_bar + 0.45).min(tire.target_bar);
        hands.use_anim_timer = 0.30;
        hands.push_sfx(MechanicSfx::TireHiss);
        hands.notify(format!("Pumped {:?} -> {:.1} / {:.1} bar", tire.corner, tire.pressure_bar, tire.target_bar));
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
    fn only_a_mounted_wheel_wears_and_punctures() {
        let (mounted, _) = over_nails(true);
        assert!(mounted.installed && mounted.punctured && mounted.tread_wear > 0.04);
        let (off, shown) = over_nails(false);
        assert!(!off.installed && !off.punctured && off.tread_wear == 0.04 && off.pressure_bar == 2.2);
        assert_eq!(shown, 2.2);
    }
}
