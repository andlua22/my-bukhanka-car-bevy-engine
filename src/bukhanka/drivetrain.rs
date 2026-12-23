//! Real power chain for the UMZ-4178 Bukhanka: torque curve -> clutch -> 4-speed gearbox ->
//! transfer case -> open differentials -> per-wheel angular velocity -> tire slip.
//!
//! Before this module the wheel force was `throttle * const` and the displayed RPM was invented
//! from the body speed, so the van could not bog, bog down, stall, spin a wheel or engine-brake.
//! Everything here is driven by one state machine whose only inputs are pedal position, gear,
//! transfer mode and the actual wheel speeds.

use bevy::prelude::*;

use super::engine_sim::DriveMode;

/// How much faster it idles on full choke.
pub const CHOKE_IDLE_RPM: f32 = 500.0;

/// Starter motor: its torque at rest, and the crank speed at which it has none left.
pub const STARTER_STALL_NM: f32 = 55.0;
pub const STARTER_FREE_RPM: f32 = 220.0;

/// UMZ-4178 (UAZ-452) ratings used as the curve anchors.
pub const PEAK_TORQUE_NM: f32 = 168.0;
pub const PEAK_TORQUE_RPM: f32 = 2400.0;
pub const REDLINE_RPM: f32 = 4200.0;
pub const IDLE_RPM: f32 = 760.0;

/// 4-speed UAZ gearbox + RK transfer case ratios.
pub const FINAL_DRIVE: f32 = 4.11;
pub const WHEEL_INERTIA: f32 = 2.6; // kg·m² (28 kg wheel + tire, r = 0.372 m)
pub const ENGINE_INERTIA: f32 = 0.30; // kg·m² (crank + flywheel)


pub fn gear_ratio(gear: i8) -> f32 {
    match gear {
        -1 => -3.60,
        1 => 3.78,
        2 => 2.52,
        3 => 1.68,
        4 => 1.24,
        _ => 0.0,
    }
}

pub fn transfer_mul(mode: DriveMode) -> f32 {
    match mode {
        DriveMode::TwoWd => 1.0,
        DriveMode::FourWdHigh => 1.08,
        DriveMode::FourWdLow => 1.95,
    }
}

/// Torque the engine makes at a given crank speed: flat-ish carb engine, peak at 2400 rpm,
/// soft cut at the redline, no torque below a few hundred rpm.
pub fn umz417_torque_nm(rpm: f32) -> f32 {
    let rpm = rpm.clamp(0.0, REDLINE_RPM + 40.0);
    if rpm > REDLINE_RPM {
        return 0.0;
    }
    let x = rpm / PEAK_TORQUE_RPM;
    let shape = (1.0 - 0.45 * (x - 1.0).powi(2)).clamp(0.25, 1.0);
    PEAK_TORQUE_NM * shape
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WheelDynamics {
    /// Wheel angular velocity, rad/s (positive = rolling forward).
    pub omega: f32,
    /// Accumulated rotation for the visual mesh, rad.
    pub spin_angle: f32,
    /// Torque delivered by the drivetrain to this wheel, N·m.
    pub drive_torque: f32,
    /// Brake torque currently applied, N·m (always opposes rotation).
    pub brake_torque: f32,
    /// Drag of the carcass and the ground at the tyre, N: a torque against the wheel's turning.
    pub rolling_resistance: f32,
    pub slip_ratio: f32,
    pub slip_angle: f32,
    pub normal_force: f32,
    /// Surface friction coefficient actually used this step.
    pub mu: f32,
}

/// Live drivetrain state shared by the physics step, HUD, audio and wheel visuals.
#[derive(Resource, Debug, Clone)]
pub struct DrivetrainState {
    pub engine_omega: f32,
    pub rpm: f32,
    pub clutch_slip: f32,
    pub wheels: [WheelDynamics; 4],
    /// True while the clutch is transmitting torque.
    pub engaged: bool,
    /// 0..1 mechanical bite point: ramps up when the pedal is released, drops instantly when pressed.
    pub clutch_engage: f32,
    /// Speed of the gearbox input shaft, rad/s: what a gear about to go in has to match.
    pub input_shaft_omega: f32,
    /// How fast it runs down once the clutch is out and no gear holds it, rad/s².
    shaft_coast: f32,
}

impl Default for DrivetrainState {
    fn default() -> Self {
        Self {
            engine_omega: IDLE_RPM * std::f32::consts::TAU / 60.0,
            rpm: IDLE_RPM,
            clutch_slip: 0.0,
            wheels: [WheelDynamics::default(); 4],
            engaged: false,
            clutch_engage: 1.0,
            input_shaft_omega: 0.0,
            shaft_coast: 0.0,
        }
    }
}

impl DrivetrainState {
    pub fn wheel(&self, index: usize) -> &WheelDynamics {
        &self.wheels[index.min(3)]
    }

    /// Speed of the gearbox output as the driven wheels turn it, rad/s.
    pub fn output_omega(&self, mode: DriveMode) -> f32 {
        self.input_omega(driven_wheels(mode), transfer_mul(mode) * FINAL_DRIVE)
    }

    /// Average driven-wheel speed converted back to an engine-side rpm (what the tach shows
    /// while the clutch is locked).
    fn input_omega(&self, driven: &[usize], ratio_total: f32) -> f32 {
        if driven.is_empty() || ratio_total.abs() < 0.01 {
            return 0.0;
        }
        let avg = driven.iter().map(|i| self.wheels[*i].omega).sum::<f32>() / driven.len() as f32;
        avg * ratio_total
    }
}

/// Which wheel indices are driven in the current transfer mode (2WD = rear axle only).
pub(crate) fn driven_wheels(mode: DriveMode) -> &'static [usize] {
    match mode {
        DriveMode::TwoWd => &[2, 3],
        _ => &[0, 1, 2, 3],
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EngineInputs {
    pub running: bool,
    pub throttle: f32,
    pub clutch_pedal: f32,
    pub gear: i8,
    pub drive_mode: DriveMode,
    pub starter_cranking: bool,
    /// The choke knob, 0 in to 1 out.
    pub choke: f32,
    pub filter_power: f32,
    /// The crank is welded to its bearings and turns for nothing.
    pub seized: bool,
}

/// One fixed-step update of engine speed, clutch lock, axle torque and per-wheel drive torque.
///
/// `mu` and `normal_force` per wheel come from the suspension pass of the previous step and are
/// used to cap each wheel's torque at its own traction limit, which is what makes an open
/// differential spin the unloaded wheel instead of dragging the van forward.
pub fn step_engine_and_clutch(
    state: &mut DrivetrainState,
    input: EngineInputs,
    normal_force: [f32; 4],
    mu: [f32; 4],
    radius: f32,
    dt: f32,
) {
    let dt = dt.clamp(0.0005, 0.05);
    let ratio = gear_ratio(input.gear);
    let ratio_total = ratio * transfer_mul(input.drive_mode) * FINAL_DRIVE;
    let driven = driven_wheels(input.drive_mode);
    let input_omega = state.input_omega(driven, ratio_total);
    let idle_omega = IDLE_RPM * std::f32::consts::TAU / 60.0;

    // The clutch pedal is a real bite point: releasing it starts the drive over ~0.25 s.
    let pedal = input.clutch_pedal.clamp(0.0, 1.0);
    let target_engage = 1.0 - pedal;
    if target_engage > state.clutch_engage {
        state.clutch_engage = (state.clutch_engage + dt * 4.0).min(target_engage);
    } else {
        state.clutch_engage = target_engage;
    }

    let engaged = input.gear != 0
        && input.running
        && state.clutch_engage > 0.6
        && !input.starter_cranking;

    let rpm_now = state.engine_omega * 60.0 / std::f32::consts::TAU;
    let mut engine_torque = if input.running {
        umz417_torque_nm(rpm_now) * input.throttle * input.filter_power
    } else if input.starter_cranking {
        // It pushes hardest at rest and not at all once the crank outruns it.
        STARTER_STALL_NM * (1.0 - rpm_now / STARTER_FREE_RPM).max(0.0)
    } else {
        0.0
    };

    if engaged {
        // Rigidly coupled driveline: the crank speed is dictated by the wheels through the ratios.
        // A slip-spring here rings at 60 Hz once multiplied by the 15.5:1 first-gear ratio, which is
        // what made the tach and the wheels twitch during take-off.
        let target = if input.throttle > 0.12 {
            // The driver keeps the engine alive: it never drops below a fast idle, so a launch from
            // standstill is a slipping-clutch take-off at ~800 rpm instead of an instant stall.
            input_omega.max(idle_omega * 1.05)
        } else {
            // Lifting off lets the wheels drag the crank down: lugging and stalling still happen.
            input_omega
        };
        let rate = if target > state.engine_omega { 20.0 } else { 10.0 };
        state.engine_omega += (target - state.engine_omega) * (dt * rate).min(1.0);
        state.clutch_slip = state.engine_omega - input_omega;

        // Internal friction still eats part of the torque.
        let friction = -(6.0 + state.engine_omega * 60.0 / std::f32::consts::TAU * 0.006);
        engine_torque = (engine_torque + friction).max(-60.0);
    } else {
        state.clutch_slip = state.engine_omega - input_omega;
        let friction = -(6.0 + rpm_now * 0.006);
        let idle_boost = if input.running && input.throttle < 0.05 {
            // A pulled choke holds the throttle open a crack with it.
            ((IDLE_RPM + CHOKE_IDLE_RPM * input.choke.clamp(0.0, 1.0) - rpm_now) * 0.35).clamp(0.0, 45.0)
        } else {
            0.0
        };
        if !input.running && !input.starter_cranking {
            engine_torque = -(10.0 + rpm_now * 0.02);
        } else {
            engine_torque += friction + idle_boost;
        }
        state.engine_omega += engine_torque / ENGINE_INERTIA * dt;
    }

    state.engine_omega = state.engine_omega.clamp(0.0, REDLINE_RPM * std::f32::consts::TAU / 60.0 * 1.05);
    if input.seized {
        state.engine_omega = 0.0;
    }
    state.rpm = state.engine_omega * 60.0 / std::f32::consts::TAU;
    state.engaged = engaged;

    // The input shaft turns with the engine, with the wheels through a gear, or on its own for the
    // second it takes to run down.
    if pedal < 0.5 {
        state.input_shaft_omega = state.engine_omega;
    } else if input.gear != 0 {
        state.input_shaft_omega = input_omega;
    }
    if pedal < 0.5 || input.gear != 0 {
        state.shaft_coast = state.input_shaft_omega.abs();
    } else {
        let lost = (state.shaft_coast * dt).min(state.input_shaft_omega.abs());
        state.input_shaft_omega -= lost * state.input_shaft_omega.signum();
    }

    // --- Axle torque -> per wheel (open differentials) -----------------------
    let axle_torque = if engaged {
        engine_torque * ratio_total * state.clutch_engage
    } else {
        0.0
    };
    for w in state.wheels.iter_mut() {
        w.drive_torque = 0.0;
    }
    if axle_torque.abs() > 0.01 {
        let axles: &[&[usize]] = match input.drive_mode {
            DriveMode::TwoWd => &[&[2, 3]],
            _ => &[&[0, 1], &[2, 3]],
        };
        // 4WD splits the axle torque between both axles, 2WD sends all of it to the rear.
        let per_axle = axle_torque / axles.len() as f32;
        for axle in axles {
            let per_wheel = per_axle * 0.5;
            // Open differential: both wheels of one axle always receive the SAME torque, capped by
            // the wheel with the least grip, so a wheel on ice simply spins.
            let mut limit = per_wheel.abs();
            for &i in axle.iter() {
                let traction_cap =
                    (mu[i].max(0.05) * normal_force[i].max(0.0) * radius).max(60.0);
                limit = limit.min(traction_cap);
            }
            for &i in axle.iter() {
                state.wheels[i].drive_torque = limit * per_wheel.signum();
            }
        }
    }

    for (i, w) in state.wheels.iter_mut().enumerate() {
        w.normal_force = normal_force[i];
        w.mu = mu[i];
    }
}

/// Semi-empirical Magic Formula: returns the normalised force in [-1, 1] for a slip input.
fn magic_formula(slip: f32, stiffness: f32, shape: f32, curvature: f32) -> f32 {
    let s = stiffness * slip;
    (shape * (s - curvature * (s - s.atan())).atan()).sin()
}

/// Combined longitudinal/lateral tire force for one wheel, capped by the friction circle.
pub fn tire_force(
    slip_ratio: f32,
    slip_angle: f32,
    mu: f32,
    normal_force: f32,
) -> (f32, f32) {
    let peak = (mu * normal_force).max(1.0);
    let fx = peak * magic_formula(slip_ratio, 9.0, 2.30, 0.97);
    let fy = peak * -magic_formula(slip_angle.tan(), 6.5, 2.10, 0.95);

    // Friction circle: a tire sliding sideways cannot also pull full longitudinal force.
    let total = (fx * fx + fy * fy).sqrt();
    if total > peak && total > 1e-3 {
        let k = peak / total;
        (fx * k, fy * k)
    } else {
        (fx, fy)
    }
}

/// Integrate one wheel's angular velocity after the tire force is known.
pub fn integrate_wheel(
    wheel: &mut WheelDynamics,
    longitudinal_force: f32,
    brake_torque: f32,
    radius: f32,
    dt: f32,
) {
    integrate_wheel_with_stiffness(wheel, longitudinal_force, 0.0, 0.0, brake_torque, radius, dt);
}

/// Same integration, but linearised around the current slip so a stiff tire cannot make the
/// wheel speed oscillate at the fixed-step rate (that oscillation is what shook the whole van).
///
/// `d_fx_d_kappa` is dFx/dκ at the operating point and `v_ref` the reference speed used inside
/// the slip ratio; the implicit denominator removes the stiff term from the explicit update.
#[allow(clippy::too_many_arguments)]
pub fn integrate_wheel_with_stiffness(
    wheel: &mut WheelDynamics,
    longitudinal_force: f32,
    d_fx_d_kappa: f32,
    v_ref: f32,
    brake_torque: f32,
    radius: f32,
    dt: f32,
) {
    let dt = dt.clamp(0.0005, 0.05);
    // Inside `net`, so that the implicit denominator treats it as it treats the drive: the sign
    // fades out below 1 rad/s and a standing wheel is not pushed either way.
    let drag = wheel.rolling_resistance * radius * (wheel.omega / 1.0).tanh();
    let net = wheel.drive_torque - longitudinal_force * radius - drag;

    let omega = {
        let delta = net / WHEEL_INERTIA * dt;
        if d_fx_d_kappa.abs() > 1.0 && v_ref > 0.05 {
            let denom = 1.0 + dt * (radius * radius * d_fx_d_kappa) / (WHEEL_INERTIA * v_ref);
            // The damping applies to the *increment* only: dividing the whole wheel speed would
            // bleed off real rotation and make the van crawl. Capped at 4x so a stiff tire still
            // converges in a few steps instead of feeling like a plough.
            wheel.omega + delta / denom.clamp(0.2, 4.0)
        } else {
            wheel.omega + delta
        }
    };

    wheel.omega = braked(omega, brake_torque, dt).clamp(-220.0, 220.0);
    wheel.spin_angle = (wheel.spin_angle + wheel.omega * dt) % std::f32::consts::TAU;
}

/// Wheel speed after `dt` of braking. Pads can only slow a wheel: they may stop it, never turn it
/// backwards.
fn braked(omega: f32, brake_torque: f32, dt: f32) -> f32 {
    let lost = brake_torque.abs() / WHEEL_INERTIA * dt;
    if omega.abs() <= lost { 0.0 } else { omega - omega.signum() * lost }
}

/// What bearings, oil and air take from a wheel spinning free, N·m per rad/s.
const FREE_SPIN_DRAG: f32 = 0.6;

/// A wheel with no ground contact still obeys engine torque, its brake and its own inertia.
pub fn heavy_air_spin(wheel: &mut WheelDynamics, dt: f32) {
    let dt = dt.clamp(0.0005, 0.05);
    let net = wheel.drive_torque - FREE_SPIN_DRAG * wheel.omega;
    wheel.omega = braked(wheel.omega + net / WHEEL_INERTIA * dt, wheel.brake_torque, dt).clamp(-220.0, 220.0);
    wheel.slip_ratio *= 0.9;
    wheel.slip_angle *= 0.8;
    wheel.spin_angle = (wheel.spin_angle + wheel.omega * dt) % std::f32::consts::TAU;
}

/// Low-pass the slip value so the stiff Magic Formula does not oscillate at 60 Hz.
pub fn relax_slip(current: &mut f32, target: f32, dt: f32, rate: f32) {
    let k = (dt * rate).clamp(0.0, 1.0);
    *current += (target - *current) * k;
}

/// Tyre relaxation length, m: how far the wheel rolls while the contact patch builds its force.
const RELAXATION_M: f32 = 0.25;
/// Inner wheel steps per physics step; the slip curve is too stiff for one.
const WHEEL_SUBSTEPS: usize = 4;

/// What one wheel stands on and how it moves over it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Contact {
    /// Speed of the contact patch along and across the wheel, m/s.
    pub v_long: f32,
    pub v_lat: f32,
    pub mu: f32,
    pub normal_force: f32,
    /// Drag of the carcass and the ground, N.
    pub rolling_resistance: f32,
}

/// Steps one wheel on the ground and returns what the ground pushes the van with, along and across
/// the wheel. `wheel.drive_torque` is the drivetrain's, set beforehand.
pub fn step_wheel(wheel: &mut WheelDynamics, contact: &Contact, brake_torque: f32, radius: f32, dt: f32) -> (f32, f32) {
    let Contact { v_long, v_lat, mu, normal_force, rolling_resistance } = *contact;
    let v_ref = v_long.abs().max(2.2);
    // Relaxation is what damps the wheel-slip loop; without it a stiff tyre rings at any step size.
    let relax_rate = (v_long.abs() / RELAXATION_M).clamp(9.0, 70.0);
    let h = dt / WHEEL_SUBSTEPS as f32;
    wheel.rolling_resistance = rolling_resistance;
    let (mut fx, mut fy) = (0.0, 0.0);
    for _ in 0..WHEEL_SUBSTEPS {
        let kappa_target = (wheel.omega * radius - v_long) / v_ref;
        let alpha_target = (v_lat / v_long.abs().max(1.2)).atan();
        relax_slip(&mut wheel.slip_ratio, kappa_target, h, relax_rate);
        relax_slip(&mut wheel.slip_angle, alpha_target, h, relax_rate);
        (fx, fy) = tire_force(wheel.slip_ratio, wheel.slip_angle, mu, normal_force);
        let probe = 0.02_f32;
        let (fx_probe, _) = tire_force(wheel.slip_ratio + probe, wheel.slip_angle, mu, normal_force);
        integrate_wheel_with_stiffness(wheel, fx, (fx_probe - fx) / probe, v_ref, brake_torque, radius, h);
    }
    (fx, fy)
}

/// What a tyre drags with per newton on it, dry asphalt.
const ROLLING_COEFFICIENT: f32 = 0.014;
/// What mud holds each wheel in it back with on top of that, N.
const MUD_DRAG_N: f32 = 150.0;

/// Rolling resistance of one wheel, N. `ground` is the surface's multiplier and `flat` runs from
/// 0 at full pressure to 1 at none.
pub fn rolling_resistance(normal_force: f32, ground: f32, flat: f32, in_mud: bool) -> f32 {
    let mud = if in_mud { MUD_DRAG_N } else { 0.0 };
    (normal_force * ROLLING_COEFFICIENT * ground * (1.0 + flat * 2.2) + mud).clamp(0.0, 1400.0)
}

/// Air drag along the van's own axis at `speed` m/s along it, N.
pub fn aero_drag(speed: f32) -> f32 {
    -speed * speed.abs() * 0.95
}

/// Below this speed of the contact patch a tyre can stand still on the ground, m/s.
const STICK_SPEED: f32 = 0.3;
/// How stiffly a standing tyre holds its patch, N/m.
const STICK_STIFFNESS: f32 = 40_000.0;

/// What a tyre that is all but standing holds the van with. The slip model has grip only against
/// movement, so by itself it lets a parked van creep down any slope. The patch is tied to where it
/// stopped, sideways always and along the wheel while it is `braked`, and slides once the pull
/// would pass `limit` newtons.
pub fn stick(anchor: &mut Option<Vec3>, at: Vec3, speed: f32, fwd: Vec3, right: Vec3, braked: bool, limit: f32) -> Vec3 {
    if speed > STICK_SPEED {
        *anchor = None;
        return Vec3::ZERO;
    }
    let off = *anchor.get_or_insert(at) - at;
    let along = if braked { off.dot(fwd) } else { 0.0 };
    let force = ((fwd * along + right * off.dot(right)) * STICK_STIFFNESS).clamp_length_max(limit);
    // What was not held has moved the anchor with it.
    *anchor = Some(at + force / STICK_STIFFNESS);
    force
}
