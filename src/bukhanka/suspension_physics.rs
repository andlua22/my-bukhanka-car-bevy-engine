use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_atmos::weather::Weather;

use super::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use super::axle_visuals::animate_running_gear;
use super::engine_sim::EngineSimState;
use super::environment::{MudPatchZones, is_in_mud};
use super::inventory::{HandsState, JackState, MechanicSfx, SimLayer};
use super::surface;
use super::drivetrain::{self, DrivetrainState};
use super::tire_physics::VehicleTiresState;

/// Wheel hub positions live in `wheels.rs` (single source of truth, verified against the GLB).
pub use super::wheels::{WHEEL_SPECS, WheelSpec};

// Tuned authentic soft Soviet UAZ-452 leaf-spring suspension (~1,880 kg curb weight, eq compression = 0.152 m).
pub const SPRING_FREE_LEN: f32 = 0.500;
pub const MAX_TRAVEL: f32 = 0.240;
pub const BUMP_STOP_START: f32 = MAX_TRAVEL * 0.85; // final 15% of travel
const FRONT_SPRING_K: f32 = 34_500.0; // N/m (slightly stiffer for UMZ-417 engine weight!)
const REAR_SPRING_K: f32 = 28_500.0;
const COMP_DAMPING: f32 = 3_400.0; // softer compression absorbs ruts smoothly
const REBOUND_DAMPING: f32 = 6_400.0; // stronger rebound (відбій) prevents endless bouncing!
const BUMP_STOP_K: f32 = 165_000.0;
const FRONT_ARB_K: f32 = 7_500.0;
const REAR_ARB_K: f32 = 4_800.0;
/// What is left of the rate without the leaf spring, and of the damping without the shock.
const MISSING_PART_SHARE: f32 = 0.15;

/// One corner's spring and shock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {
    pub rate: f32,
    pub comp_damping: f32,
    pub rebound_damping: f32,
}

impl SpringParams {
    pub fn corner(front: bool, leaf_fitted: bool, shock_fitted: bool) -> Self {
        let share = |fitted: bool| if fitted { 1.0 } else { MISSING_PART_SHARE };
        Self {
            rate: share(leaf_fitted) * if front { FRONT_SPRING_K } else { REAR_SPRING_K },
            comp_damping: share(shock_fitted) * COMP_DAMPING,
            rebound_damping: share(shock_fitted) * REBOUND_DAMPING,
        }
    }
}

/// Upward force of one corner in N. `velocity` is the rate of change of `compression`, positive
/// while the spring shortens.
pub fn spring_force(compression: f32, velocity: f32, params: &SpringParams) -> f32 {
    // Hooke's Law soft leaf spring + asymmetric hydraulic shock absorber (softer comp, firmer rebound!)
    let damping = if velocity >= 0.0 { params.comp_damping } else { params.rebound_damping };
    let mut force = compression * params.rate + velocity * damping;
    // Progressive rubber bump-stop (відбійник) in final 15% of travel!
    if compression > BUMP_STOP_START {
        let excess = compression - BUMP_STOP_START;
        force += excess * excess * BUMP_STOP_K * 14.0 + excess * BUMP_STOP_K * 0.45;
    }
    force.clamp(0.0, 24_000.0)
}

/// What the front and rear anti-roll bars add to each corner, `[FL, FR, RL, RR]`. A bar with a
/// wheel in the air has nothing to push against.
pub fn anti_roll(compression: [f32; 4], grounded: [bool; 4]) -> [f32; 4] {
    let bar = |l: usize, r: usize, k: f32| {
        if grounded[l] && grounded[r] { (compression[l] - compression[r]) * k } else { 0.0 }
    };
    let (front, rear) = (bar(0, 1, FRONT_ARB_K), bar(2, 3, REAR_ARB_K));
    [front, -front, rear, -rear]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WheelTelemetry {
    pub grounded: bool,
    pub installed: bool,
    pub compression: f32,
    pub prev_compression: f32,
    pub hub_local_y: f32,
    pub normal_force: f32,
    pub slip_lat: f32,
    /// True when the spring is riding on its bump stop (final 15% of travel).
    pub bottomed_out: bool,
}

/// Live 4-wheel suspension telemetry consumed by visuals (solid axles, driveshafts, wheels) & HUD.
#[derive(Resource, Debug, Clone)]
pub struct SuspensionState {
    pub wheels: [WheelTelemetry; 4], // [FL, FR, RL, RR]
    pub bump_sfx_cooldown: f32,
}

impl Default for SuspensionState {
    fn default() -> Self {
        let def = WheelTelemetry {
            grounded: false,
            installed: true,
            compression: 0.152,
            prev_compression: 0.152,
            hub_local_y: 0.372,
            normal_force: 4600.0,
            slip_lat: 0.0,
            bottomed_out: false,
        };
        Self {
            wheels: [def; 4],
            bump_sfx_cooldown: 0.0,
        }
    }
}

/// True `avian3d` `RigidBody::Dynamic` 4-wheel raycast leaf-spring & asymmetric hydraulic shock suspension,
/// Pacejka-like longitudinal/lateral tire grip & slip, missing-wheel real drop,
/// hydraulic Bottle Jack physical lift, solid live axle articulation, and driveshaft tracking!
pub struct SuspensionPhysicsPlugin;

impl Plugin for SuspensionPhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SuspensionState>()
            .add_systems(
                FixedUpdate,
                step_dynamic_suspension_and_tires.before(PhysicsSystems::First),
            )
            .add_systems(
                PostUpdate,
                (
                    sync_sim_state_from_dynamic_body,
                    animate_running_gear,
                )
                    .chain()
                    .after(PhysicsSystems::Writeback)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

#[allow(clippy::too_many_arguments)]
fn step_dynamic_suspension_and_tires(
    time: Res<Time<Fixed>>,
    keys: Res<ButtonInput<KeyCode>>,
    spatial_query: SpatialQuery,
    sensors_q: Query<(), With<Sensor>>,
    (items_q, cargo_q): (Query<&super::inventory::PhysicalItem>, Query<(), With<super::cargo::CargoLocked>>),
    registry: Res<BukhankaRegistry>,
    mut sim: ResMut<EngineSimState>,
    tires: Res<VehicleTiresState>,
    jack: Res<JackState>,
    ground: (Res<MudPatchZones>, Res<surface::SurfaceState>),
    weather: Option<Res<Weather>>,
    mut hands: ResMut<HandsState>,
    parts_q: Query<&DetachablePart>,
    mut susp: ResMut<SuspensionState>,
    mut drive: ResMut<DrivetrainState>,
    mut body_q: Query<
        (
            Entity,
            &Position,
            &Rotation,
            Forces,
        ),
        With<BukhankaRoot>,
    >,
) {
    let (mud, surf_state) = (&ground.0, &ground.1);
    let dt = time.delta_secs().max(0.001);
    if susp.bump_sfx_cooldown > 0.0 {
        susp.bump_sfx_cooldown = (susp.bump_sfx_cooldown - dt).max(0.0);
    }
    let Some(root_ent) = registry.root else {
        return;
    };
    let Ok((veh_ent, pos, rot, mut forces)) = body_q.get_mut(root_ent) else {
        return;
    };

    let veh_pos = pos.0;
    let veh_rot = rot.0;
    let lin_vel = forces.linear_velocity();
    let ang_vel = forces.angular_velocity();
    let up = (veh_rot * Vec3::Y).normalize_or(Vec3::Y);
    let fwd = (veh_rot * Vec3::Z).normalize_or(Vec3::Z);
    let right = (veh_rot * Vec3::X).normalize_or(Vec3::X);

    // Speed-sensitive steering (32° low speed -> 16° at highway speed) + flat-tire pull & shake!
    let speed_abs = lin_vel.dot(fwd).abs();
    let max_steer = (0.56 - (speed_abs / 22.0) * 0.28).clamp(0.26, 0.56);
    let steer_target = if sim.driving_mode {
        let mut s = 0.0_f32;
        if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            s += max_steer;
        }
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            s -= max_steer;
        }
        (s + tires.steering_pull + tires.steering_shake).clamp(-0.60, 0.60)
    } else {
        0.0
    };
    sim.steer_angle = sim.steer_angle.lerp(steer_target, (dt * 6.0).min(1.0));

    let _ = weather;
    let mud_here = is_in_mud(veh_pos.x, veh_pos.z, mud);

    // Raycast against world geometry plus heavy dropped items, so the van climbs a plank or a
    // brick instead of sinking through it. Bolts, sockets and hand tools stay intangible.
    let filter = SpatialQueryFilter::from_mask([SimLayer::World, SimLayer::Item])
        .with_excluded_entities([veh_ent]);
    const MIN_RIDE_OVER_KG: f32 = 6.0;
    let down_dir = Dir3::new(-up).unwrap_or(Dir3::NEG_Y);

    let mut comps = [0.0_f32; 4];
    let mut normals = [0.0_f32; 4];
    let mut hit_pts = [Vec3::ZERO; 4];
    let mut hit_norms = [Vec3::Y; 4];
    let mut grounded = [false; 4];

    // Helper: cast ray strictly ignoring all Sensors (bolts, seats, wires, fluid points) & self!
    let cast_world_ray = |origin: Vec3, max_d: f32| -> Option<RayHitData> {
        let mut hits = spatial_query.ray_hits(origin, down_dir, max_d, 16, true, &filter);
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits.into_iter().find(|h| {
            sensors_q.get(h.entity).is_err()
                && cargo_q.get(h.entity).is_err()
                && items_q
                    .get(h.entity)
                    .map(|item| item.weight_kg >= MIN_RIDE_OVER_KG)
                    .unwrap_or(true)
        })
    };

    // PASS 0: Apply ALL active hydraulic jacks (2T Bottle, 5T Heavy Bottle, Rolling Trolley Floor Jack)!
    // Each jack applies a rock-solid critically-damped vertical spring-damper + lateral friction hold
    // directly at its exact placed world point (and Trolley Jack can lift an ENTIRE axle pair at once!).
    let any_jack_lifting = jack.max_lift_any() > 0.02;
    for aj in &jack.jacks {
        if aj.lift_height <= 0.02 {
            continue;
        }
        let target_world_pt = if let Some(is_front) = aj.lift_axle_pair {
            let az = if is_front { 1.15 } else { -1.15 };
            veh_pos + veh_rot * Vec3::new(0.0, 0.34, az)
        } else if let Some(corner) = aj.placed_corner {
            let sp = WHEEL_SPECS
                .iter()
                .find(|s| s.corner == corner)
                .unwrap_or(&WHEEL_SPECS[0]);
            veh_pos + veh_rot * Vec3::new(sp.mount_local.x * 0.72, 0.34, sp.mount_local.z)
        } else {
            continue;
        };

        let vel_at_pt = forces.velocity_at_point(target_world_pt);
        // Base height above floor when rested on springs is ~0.34 m; lift raises it cleanly by `aj.lift_height`!
        let desired_y = 0.34 + aj.lift_height;
        let err_y = desired_y - target_world_pt.y;
        let k_jack = if aj.lift_axle_pair.is_some() { 95_000.0 } else { 72_000.0 };
        let d_jack = if aj.lift_axle_pair.is_some() { 9_800.0 } else { 7_600.0 };
        let f_up = (5_200.0 + err_y * k_jack - vel_at_pt.y * d_jack).clamp(0.0, aj.max_force);
        forces.apply_force_at_point(Vec3::Y * f_up, target_world_pt);

        // Static horizontal saddle pin friction so the jacked Bukhanka NEVER slides off the jack head!
        let f_hold_xz = -Vec3::new(vel_at_pt.x, 0.0, vel_at_pt.z) * 16_000.0;
        forces.apply_force_at_point(f_hold_xz, target_world_pt);
    }

    // PASS 1: 4-wheel raycast leaf springs + asymmetric compression/rebound shocks + bump stops!
    for (i, spec) in WHEEL_SPECS.iter().enumerate() {
        let installed = registry
            .parts_by_name
            .get(spec.rim_part_name)
            .and_then(|e| parts_q.get(*e).ok())
            .is_none_or(|p| p.installed);
        susp.wheels[i].installed = installed;

        let mount_w = veh_pos + veh_rot * spec.mount_local;
        let flat = 1.0 - (tires.tires[i].pressure_bar / 2.2).clamp(0.0, 1.0);
        // Missing wheel drops hub down onto bare brake drum (radius ~0.16m)!
        let eff_radius = if installed {
            spec.radius - flat * 0.085
        } else {
            0.160
        };
        let max_ray = SPRING_FREE_LEN + eff_radius;

        let prev_c = susp.wheels[i].compression;
        susp.wheels[i].prev_compression = prev_c;

        if !installed {
            let axle_nm = if i < 2 { "Part_Axle_Front" } else { "Part_Axle_Rear" };
            let axle_installed = registry
                .parts_by_name
                .get(axle_nm)
                .and_then(|e| parts_q.get(*e).ok())
                .is_none_or(|p| p.installed);
            // Wheel removed! Drop onto bare brake drum ONLY if the axle itself is still mounted!
            if axle_installed && let Some(hit) = cast_world_ray(mount_w, 0.56 + eff_radius) {
                let drum_comp = (0.56 + eff_radius - hit.distance).clamp(0.0, 0.32);
                let f_drum = (drum_comp * 95_000.0 - lin_vel.y * 6_000.0).clamp(0.0, 22_000.0);
                forces.apply_force_at_point(Vec3::Y * f_drum, mount_w - up * hit.distance);
                susp.wheels[i].hub_local_y = -(hit.distance - eff_radius) + spec.mount_local.y;
                susp.wheels[i].grounded = true;
            } else {
                susp.wheels[i].hub_local_y = spec.mount_local.y - SPRING_FREE_LEN;
                susp.wheels[i].grounded = false;
            }
            susp.wheels[i].compression = 0.0;
            susp.wheels[i].normal_force = 0.0;
            continue;
        }

        let Some(hit) = cast_world_ray(mount_w, max_ray) else {
            susp.wheels[i].grounded = false;
            susp.wheels[i].compression = 0.0;
            susp.wheels[i].normal_force = 0.0;
            let hub_min = spec.mount_local.y - SPRING_FREE_LEN;
            susp.wheels[i].hub_local_y = susp.wheels[i]
                .hub_local_y
                .lerp(hub_min, (dt * 12.0).min(1.0))
                .max(hub_min);
            susp.wheels[i].bottomed_out = false;
            continue;
        };

        let spring_len = (hit.distance - eff_radius).clamp(SPRING_FREE_LEN - MAX_TRAVEL, SPRING_FREE_LEN);
        let compression = (SPRING_FREE_LEN - spring_len).clamp(0.0, MAX_TRAVEL);
        let comp_vel = if !susp.wheels[i].grounded {
            0.0
        } else {
            ((compression - prev_c) / dt).clamp(-5.0, 5.0)
        };

        let fitted = |name: &str| {
            let part = registry.parts_by_name.get(name).and_then(|e| parts_q.get(*e).ok());
            part.is_none_or(|p| p.installed)
        };
        let params = SpringParams::corner(spec.is_front, fitted(spec.spring_part_name), fitted(spec.shock_part_name));
        let f_vert = spring_force(compression, comp_vel, &params);
        if compression > BUMP_STOP_START && comp_vel > 1.35 && susp.bump_sfx_cooldown <= 0.0 {
            susp.bump_sfx_cooldown = 0.45;
            hands.push_sfx(MechanicSfx::DoorSlam);
        }
        let contact_pt = mount_w - up * hit.distance;

        comps[i] = compression;
        normals[i] = f_vert;
        hit_pts[i] = contact_pt;
        hit_norms[i] = hit.normal.normalize_or(Vec3::Y);
        grounded[i] = true;

        susp.wheels[i].grounded = true;
        susp.wheels[i].compression = compression;
        susp.wheels[i].normal_force = f_vert;
        susp.wheels[i].bottomed_out = compression > BUMP_STOP_START;
        // Hard travel limit: the hub can never travel past the bump stop or hang below full droop.
        let hub_min = spec.mount_local.y - SPRING_FREE_LEN;
        let hub_max = spec.mount_local.y - (SPRING_FREE_LEN - MAX_TRAVEL);
        susp.wheels[i].hub_local_y = (spec.mount_local.y - spring_len).clamp(hub_min, hub_max);
    }

    // Apply vertical spring forces + front/rear anti-roll bar!
    let arb_deltas = anti_roll(comps, grounded);

    for i in 0..4 {
        if !grounded[i] {
            continue;
        }
        let fn_total = (normals[i] + arb_deltas[i]).clamp(0.0, 26_000.0);
        let force_v = hit_norms[i] * fn_total;
        forces.apply_force_at_point(force_v, hit_pts[i]);
    }

    // PASS 2: drivetrain -> per-wheel torque, then a real slip-based tire model.
    let braking = sim.driving_mode && (keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown));
    let filter_pwr = (0.55 + sim.air_filter_ok * 0.45).clamp(0.55, 1.0)
        * (0.45 + sim.fuel_filter_ok * 0.55).clamp(0.45, 1.0);

    // Friction coefficient per wheel from the real surface under that wheel:
    // asphalt / wet / dirt / grass / mud / packed snow / deep snow / ice comes from `surface.rs`,
    // then the tire itself (pressure, wear, compound) scales it.
    let mut wheel_mu = [0.0_f32; 4];
    let mut wheel_roll = [1.0_f32; 4];
    let mut wheel_fz = [0.0_f32; 4];
    for (i, spec) in WHEEL_SPECS.iter().enumerate() {
        let wp = veh_pos + veh_rot * spec.mount_local;
        let surf = surface::sample(wp.x, wp.z, surf_state, mud);
        let wetness = surf_state.wetness;
        let compound = tires.tires[i].compound;
        let grip = tires.tires[i].grip_multiplier
            * compound.mu_mul(surf).lerp(compound.mu_mul(surf.soaked()), wetness);
        wheel_mu[i] = (surf.mu_at(wetness) * grip).clamp(0.05, 1.15);
        wheel_roll[i] = surf.rolling_resistance_at(wetness);
        wheel_fz[i] = if grounded[i] { normals[i].max(300.0) } else { 0.0 };
    }
    sim.surface = surface::sample(veh_pos.x, veh_pos.z, surf_state, mud);

    drivetrain::step_engine_and_clutch(
        &mut drive,
        drivetrain::EngineInputs {
            running: sim.running,
            throttle: sim.throttle,
            clutch_pedal: sim.clutch,
            gear: sim.gear,
            drive_mode: sim.drive_mode,
            starter_cranking: sim.starter_cranking,
            filter_power: filter_pwr,
        },
        wheel_fz,
        wheel_mu,
        0.372,
        dt,
    );

    // Brake torque per wheel (Nm): foot pedal on all four, handbrake on the rear axle only.
    let foot_brake = if braking { 2_600.0 } else { 0.0 };
    let hand_brake = if sim.handbrake { 2_200.0 } else { 0.0 };

    for (i, spec) in WHEEL_SPECS.iter().enumerate() {
        let installed = susp.wheels[i].installed;
        let brake_torque = if !installed || !sim.driving_mode {
            0.0
        } else {
            foot_brake + if spec.is_front { 0.0 } else { hand_brake }
        };
        drive.wheels[i].brake_torque = brake_torque;

        if !grounded[i] || !installed {
            // Free-spinning wheel in the air: no tire force, just drivetrain torque and inertia.
            drivetrain::heavy_air_spin(&mut drive.wheels[i], dt);
            continue;
        }

        let cp = hit_pts[i];
        let pt_vel = forces.velocity_at_point(cp);

        let steer_q = if spec.is_front {
            Quat::from_axis_angle(up, sim.steer_angle)
        } else {
            Quat::IDENTITY
        };
        let w_fwd = (steer_q * fwd).normalize_or(fwd);
        let w_right = (steer_q * right).normalize_or(right);

        let v_long = pt_vel.dot(w_fwd);
        let v_lat = pt_vel.dot(w_right);

        let wheel = &mut drive.wheels[i];
        let mu = wheel_mu[i];
        let fz = wheel_fz[i];
        let v_ref = v_long.abs().max(2.2);

        // Tire relaxation length (~0.25 m) sets how fast the contact patch builds force. This is
        // what physically damps the wheel-slip loop; without it a stiff tire rings at any step size.
        let relax_rate = (v_long.abs() / 0.25).clamp(9.0, 70.0);

        // Rolling resistance of the carcass grows with a deflated tire and in mud.
        let flat = 1.0 - (tires.tires[i].pressure_bar / 2.2).clamp(0.0, 1.0);
        let roll_res =
            (fz * 0.014 * wheel_roll[i] * (1.0 + flat * 2.2) + mud_here * 260.0).clamp(0.0, 1400.0);

        // Sub-stepped wheel/tire loop: 4 inner steps keep the stiff slip curve stable at 60 Hz.
        const SUBSTEPS: usize = 4;
        let h = dt / SUBSTEPS as f32;
        let mut fx_total = 0.0_f32;
        let mut fy = 0.0_f32;
        for _ in 0..SUBSTEPS {
            let kappa_target = (wheel.omega * spec.radius - v_long) / v_ref;
            let alpha_target = (v_lat / v_long.abs().max(1.2)).atan();
            drivetrain::relax_slip(&mut wheel.slip_ratio, kappa_target, h, relax_rate);
            drivetrain::relax_slip(&mut wheel.slip_angle, alpha_target, h, relax_rate);
            let (fx, fy_step) = drivetrain::tire_force(wheel.slip_ratio, wheel.slip_angle, mu, fz);
            let probe = 0.02_f32;
            let (fx_probe, _) =
                drivetrain::tire_force(wheel.slip_ratio + probe, wheel.slip_angle, mu, fz);
            let d_fx_d_kappa = (fx_probe - fx) / probe;
            fx_total = fx - v_long.signum() * roll_res;
            fy = fy_step;
            drivetrain::integrate_wheel_with_stiffness(
                wheel,
                fx_total,
                d_fx_d_kappa,
                v_ref,
                brake_torque,
                spec.radius,
                h,
            );
        }
        susp.wheels[i].slip_lat = v_lat;

        let total_tire_f = w_fwd * fx_total + w_right * fy;
        forces.apply_force_at_point(total_tire_f, cp);
    }

    // Aerodynamic drag + gentle yaw stability damping so heavy 1.95t loaf drives planted and composed!
    let fwd_v = lin_vel.dot(fwd);
    let aero_drag = -fwd * fwd_v * fwd_v.abs() * 0.95;
    forces.apply_force(aero_drag);
    forces.apply_torque(Vec3::Y * (-ang_vel.y * 1_900.0));

    // Real viscous parked handbrake hold damping so parked van sits rock-solid with zero micro-creep!
    if sim.handbrake && lin_vel.length() < 0.45 && !any_jack_lifting {
        forces.apply_force(-Vec3::new(lin_vel.x, 0.0, lin_vel.z) * 14_500.0);
        forces.apply_torque(Vec3::Y * (-ang_vel.y * 5_500.0));
    }
}

fn sync_sim_state_from_dynamic_body(
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    mass: Res<super::vehicle_mass::VehicleMassReadout>,
    susp: Res<SuspensionState>,
    mut sim: ResMut<EngineSimState>,
    body_q: Query<(&Transform, &LinearVelocity), With<BukhankaRoot>>,
    mut settle_logged: Local<bool>,
) {
    let Some(root_ent) = registry.root else {
        return;
    };
    let Ok((tf, lv)) = body_q.get(root_ent) else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let (yaw, pitch, roll) = tf.rotation.to_euler(EulerRot::YXZ);
    let fwd = (tf.rotation * Vec3::Z).normalize_or(Vec3::Z);
    sim.veh_pos = tf.translation;
    sim.veh_yaw = yaw;
    sim.veh_pitch = pitch;
    sim.veh_roll = roll;
    sim.veh_speed = lv.0.dot(fwd);
    sim.wheel_spin += (sim.veh_speed / 0.372) * dt;

    if !*settle_logged && time.elapsed_secs() > 3.5 {
        *settle_logged = true;
        info!(
            "Dynamic Bukhanka settled: pos=({:.3}, {:.3}, {:.3}) pitch={:.2}° roll={:.2}° mass={:.0}kg com=({:.2},{:.2},{:.2}) comps=[{:.3},{:.3},{:.3},{:.3}]",
            tf.translation.x,
            tf.translation.y,
            tf.translation.z,
            pitch.to_degrees(),
            roll.to_degrees(),
            mass.total_mass_kg,
            mass.com_local.x,
            mass.com_local.y,
            mass.com_local.z,
            susp.wheels[0].compression,
            susp.wheels[1].compression,
            susp.wheels[2].compression,
            susp.wheels[3].compression,
        );
    }
}
