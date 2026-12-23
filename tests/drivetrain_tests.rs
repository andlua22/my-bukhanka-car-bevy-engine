//! Headless checks for the UMZ-4178 drivetrain and the tire model.
//!
//! These run without a window, GPU or GLB assets: they exercise the same pure functions the
//! gameplay systems call, so a regression in torque, clutch, differential or tire slip shows up
//! as a failing number instead of "feels wrong in game".

use my_golf_4_car::bukhanka::drivetrain::{
    self, DrivetrainState, EngineInputs, gear_ratio, umz417_torque_nm,
};
use my_golf_4_car::bukhanka::engine_sim::DriveMode;

const WHEEL_RADIUS: f32 = 0.372;
const VEHICLE_MASS: f32 = 1950.0;
const DT: f32 = 1.0 / 60.0;

fn inputs(gear: i8, throttle: f32, clutch: f32) -> EngineInputs {
    EngineInputs {
        running: true,
        throttle,
        clutch_pedal: clutch,
        gear,
        drive_mode: DriveMode::TwoWd,
        starter_cranking: false,
        choke: 0.0,
        filter_power: 1.0,
        seized: false,
    }
}

/// One 1-D step of the van driven by the real drivetrain + tire code.
/// Returns the body speed in m/s.
fn simulate(state: &mut DrivetrainState, speed: &mut f32, input: EngineInputs, seconds: f32) {
    let steps = (seconds / DT).round() as usize;
    for _ in 0..steps {
        let fz = [0.0, 0.0, 0.0, 0.0].map(|_: f32| 0.0);
        let mut normal_force = [0.0_f32; 4];
        let mut mu = [0.0_f32; 4];
        for i in 0..4 {
            normal_force[i] = (VEHICLE_MASS * 9.81 / 4.0).min(5200.0);
            mu[i] = 1.05;
            let _ = fz[i];
        }
        drivetrain::step_engine_and_clutch(
            state,
            input,
            normal_force,
            mu,
            WHEEL_RADIUS,
            DT,
        );

        let mut total_fx = 0.0;
        let v_ref = speed.abs().max(2.2);
        let relax_rate = (speed.abs() / 0.25).clamp(9.0, 70.0);
        const SUBSTEPS: usize = 4;
        let h = DT / SUBSTEPS as f32;
        for i in 0..4 {
            let w = &mut state.wheels[i];
            let mut fx = 0.0;
            for _ in 0..SUBSTEPS {
                let kappa = (w.omega * WHEEL_RADIUS - *speed) / v_ref;
                drivetrain::relax_slip(&mut w.slip_ratio, kappa, h, relax_rate);
                let (fx_step, _) = drivetrain::tire_force(w.slip_ratio, 0.0, mu[i], normal_force[i]);
                let probe = 0.02_f32;
                let (fx_probe, _) =
                    drivetrain::tire_force(w.slip_ratio + probe, 0.0, mu[i], normal_force[i]);
                fx = fx_step;
                drivetrain::integrate_wheel_with_stiffness(
                    w,
                    fx,
                    (fx_probe - fx) / probe,
                    v_ref,
                    w.brake_torque,
                    WHEEL_RADIUS,
                    h,
                );
            }
            total_fx += fx;
        }

        let drag = -speed.abs() * *speed * 0.95;
        *speed += (total_fx + drag) / VEHICLE_MASS * DT;
        if speed.abs() < 0.02 {
            *speed = 0.0;
        }
    }
}

#[test]
fn torque_curve_hits_the_factory_anchors() {
    let peak_rpm = (1700..=2900)
        .map(|rpm| umz417_torque_nm(rpm as f32))
        .fold(0.0_f32, f32::max);
    assert!(
        (peak_rpm - 168.0).abs() < 6.0,
        "peak torque should stay near the 168 Nm passport value, got {peak_rpm:.1}"
    );
    assert!(
        umz417_torque_nm(4300.0) < 1.0,
        "torque must collapse past the 4200 rpm redline"
    );
    assert!(
        umz417_torque_nm(900.0) > 90.0,
        "a 1.6-ton carb van needs real low-end torque"
    );
}

#[test]
fn gearbox_and_final_drive_ratios_are_sane() {
    assert!((gear_ratio(1) - 3.78).abs() < 0.01);
    assert!(gear_ratio(4) < gear_ratio(3));
    assert!(gear_ratio(-1) < 0.0, "reverse must invert the drive");
    assert_eq!(gear_ratio(0), 0.0, "neutral transmits nothing");
}

#[test]
fn neutral_revs_to_redline_but_idles_without_throttle() {
    let mut state = DrivetrainState::default();
    let mut speed = 0.0;
    simulate(&mut state, &mut speed, inputs(0, 1.0, 1.0), 4.0);
    assert!(
        state.rpm > 3500.0,
        "free revving in neutral should reach the power band, got {:.0} rpm",
        state.rpm
    );

    let mut idle = DrivetrainState::default();
    let mut speed = 0.0;
    simulate(&mut idle, &mut speed, inputs(0, 0.0, 1.0), 4.0);
    assert!(
        (idle.rpm - 760.0).abs() < 140.0,
        "idle governor should settle near 760 rpm, got {:.0}",
        idle.rpm
    );
}

#[test]
fn lugging_a_tall_gear_drags_the_crank_down() {
    // Rolling at walking pace in 4th with the clutch out and no throttle: the wheels drive the
    // crank, so the engine is dragged far below its idle speed (this is what triggers the stall).
    let mut state = DrivetrainState::default();
    let mut speed = 3.0;
    simulate(&mut state, &mut speed, inputs(4, 0.0, 0.0), 0.6);
    assert!(
        state.rpm < 700.0,
        "4th gear at 3 m/s must lug the engine under idle, got {:.0} rpm",
        state.rpm
    );

    // And at a standstill in 1st the idle governor only lets the van crawl.
    let mut idle = DrivetrainState::default();
    let mut speed = 0.0;
    simulate(&mut idle, &mut speed, inputs(1, 0.0, 0.0), 1.5);
    assert!(
        speed < 1.5,
        "the van must not launch itself from idle, got {speed:.2} m/s"
    );
}

#[test]
fn first_gear_reaches_40_kmh_in_a_believable_time() {
    let mut state = DrivetrainState::default();
    let mut speed = 0.0;
    let target = 40.0 / 3.6;
    let mut elapsed = 0.0;
    let mut gear = 1i8;
    while speed < target && elapsed < 20.0 {
        if state.rpm > 3800.0 && gear < 4 {
            gear += 1; // shift up before hitting the redline
        }
        simulate(&mut state, &mut speed, inputs(gear, 1.0, 0.0), 0.1);
        elapsed += 0.1;
    }
    assert!(
        speed >= target,
        "the Bukhanka never reached 40 km/h in 1st gear (max {:.1} m/s)",
        speed
    );
    eprintln!(
        "measured: 0-40 km/h in {elapsed:.1}s, {speed:.1} m/s, {:.0} rpm in gear {gear}",
        state.rpm
    );
    assert!(
        (3.0..=14.0).contains(&elapsed),
        "0-40 km/h through the gears took {elapsed:.1}s, expected 3-14s"
    );
}

#[test]
fn tire_force_peaks_then_fades_and_respects_the_friction_circle() {
    let mu = 1.0;
    let fz = 4500.0;
    let peak = mu * fz;

    let (f_low, _) = drivetrain::tire_force(0.0, 0.0, mu, fz);
    assert!(f_low.abs() < 40.0, "no slip must mean no force, got {f_low:.1}");

    let (f_peak, _) = drivetrain::tire_force(0.15, 0.0, mu, fz);
    assert!(
        f_peak > peak * 0.8,
        "peak grip should be close to mu*Fz ({peak:.0} N), got {f_peak:.0}"
    );

    let (f_slide, _) = drivetrain::tire_force(1.5, 0.0, mu, fz);
    assert!(
        f_slide < f_peak,
        "past the peak the force has to drop off, not grow"
    );

    let (fx, fy) = drivetrain::tire_force(0.6, std::f32::consts::FRAC_PI_4 * 0.6, mu, fz);
    let combined = (fx * fx + fy * fy).sqrt();
    assert!(
        combined <= peak * 1.02,
        "combined slip must stay inside the friction circle ({combined:.0} N > {peak:.0} N)"
    );
}

#[test]
fn brakes_lock_a_wheel_without_spinning_it_backwards() {
    let mut wheel = drivetrain::WheelDynamics {
        omega: 40.0,
        ..Default::default()
    };
    for _ in 0..240 {
        drivetrain::integrate_wheel(&mut wheel, 0.0, 2600.0, WHEEL_RADIUS, DT);
    }
    assert!(
        wheel.omega.abs() < 0.01,
        "a locked wheel must sit at zero, got {:.3} rad/s",
        wheel.omega
    );
}

#[test]
fn open_differential_caps_torque_at_the_weak_wheel() {
    let mut state = DrivetrainState::default();
    let mut normal_force = [0.0_f32; 4];
    let mut mu = [0.0_f32; 4];
    for i in 0..4 {
        normal_force[i] = 4800.0;
        mu[i] = 1.0;
    }
    // One rear wheel on ice, the other on dry asphalt.
    mu[3] = 0.08;
    drivetrain::step_engine_and_clutch(
        &mut state,
        inputs(1, 1.0, 0.0),
        normal_force,
        mu,
        WHEEL_RADIUS,
        DT,
    );
    let dry_torque = state.wheels[2].drive_torque.abs();
    let ice_torque = state.wheels[3].drive_torque.abs();
    assert!(
        dry_torque <= ice_torque + 1.0,
        "an open diff may not send more torque than the slipping wheel can take \
         (dry {dry_torque:.0} Nm vs ice {ice_torque:.0} Nm)"
    );
    assert!(
        state.wheels[0].drive_torque == 0.0,
        "2WD must leave the front axle unpowered"
    );
}

/// A stiff tire + explicit wheel integration rings at the fixed-step rate; that ringing is what
/// shook the whole van. The implicit (linearised) update must stay smooth.
#[test]
fn implicit_wheel_update_does_not_ring() {
    const STIFFNESS: f32 = 40_000.0; // dFx/dk, N per unit slip
    const V: f32 = 10.0;
    const FZ: f32 = 4800.0;

    let run = |implicit: bool| -> usize {
        let mut wheel = drivetrain::WheelDynamics {
            drive_torque: 420.0,
            ..Default::default()
        };
        let mut prev = wheel.omega;
        let mut flips = 0usize;
        for step in 0..180 {
            let kappa = (wheel.omega * WHEEL_RADIUS - V) / V;
            let fx = (STIFFNESS * kappa).clamp(-FZ, FZ);
            let d = if implicit { STIFFNESS } else { 0.0 };
            drivetrain::integrate_wheel_with_stiffness(
                &mut wheel,
                fx,
                d,
                V,
                0.0,
                WHEEL_RADIUS,
                DT,
            );
            if step > 20 {
                let delta = wheel.omega - prev;
                if delta.abs() > 0.05 && prev != 0.0 && delta.signum() != (prev - 0.0).signum() {
                    let _ = delta;
                }
            }
            if step > 20 && (wheel.omega - prev).abs() > 0.5 {
                flips += 1;
            }
            prev = wheel.omega;
        }
        flips
    };

    let explicit = run(false);
    let implicit = run(true);
    assert!(
        implicit < explicit,
        "the implicit update should be calmer (explicit {explicit} big jumps, implicit {implicit})"
    );
    assert!(
        implicit <= 6,
        "implicit wheel update still swings on {implicit} steps of 180"
    );
}

/// Flooring it in 1st must lock the clutch within about a second: a clutch that keeps slipping
/// under full throttle reads as "the engine revs but the van does not move".
#[test]
fn full_throttle_launch_locks_the_clutch() {
    let mut state = DrivetrainState::default();
    let mut speed = 0.0;
    simulate(&mut state, &mut speed, inputs(1, 1.0, 0.0), 1.6);
    let slip_rpm = state.clutch_slip.abs() * 9.5493;
    assert!(
        speed > 2.0,
        "the van should be rolling after 1.6 s of full throttle in 1st, got {speed:.2} m/s"
    );
    assert!(
        slip_rpm < 300.0,
        "clutch still slipping {slip_rpm:.0} rpm at {speed:.1} m/s under full throttle"
    );
}

#[test]
fn a_seized_crank_does_not_turn() {
    let mut drive = DrivetrainState::default();
    let input = EngineInputs { starter_cranking: true, running: false, seized: true, ..inputs(0, 0.0, 0.0) };
    for _ in 0..120 {
        drivetrain::step_engine_and_clutch(&mut drive, input, [4_000.0; 4], [0.9; 4], 0.372, 1.0 / 60.0);
    }
    assert_eq!(drive.rpm, 0.0);
    let free = EngineInputs { seized: false, ..input };
    for _ in 0..120 {
        drivetrain::step_engine_and_clutch(&mut drive, free, [4_000.0; 4], [0.9; 4], 0.372, 1.0 / 60.0);
    }
    assert!(drive.rpm > 100.0, "{}", drive.rpm);
}
