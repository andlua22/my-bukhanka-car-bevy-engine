use crate::car_loader::{
    CarLightMaterials, CarPart, GolfCarRoot, GolfCarSuspensionBody, HeadlightBeamLight,
};
use crate::catalog::SpinRole;
use crate::mechanic::MainCamera;
use crate::passport::GOLF4_2001_PASSPORT;
use crate::powertrain::{Gear02K, PowertrainState, azd_engine_torque_nm, azd_idle_target_rpm};
use crate::winter::{RoadSurface, WinterWorldState, surface_at};
use crate::GameMode;
use bevy::prelude::*;

pub const WHEEL_RADIUS_M: f32 = 0.317;
// 2001 VW Golf IV 1.6 16V AZD curb weight (1125 kg) + driver (75 kg) = 1200 kg
pub const GOLF4_MASS_KG: f32 = GOLF4_2001_PASSPORT.curb_weight_kg + GOLF4_2001_PASSPORT.driver_weight_kg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DriveCameraMode {
    #[default]
    Chase,
    Cockpit,
    EngineBay,
}

impl DriveCameraMode {
    pub fn next(self) -> Self {
        match self {
            DriveCameraMode::Chase => DriveCameraMode::Cockpit,
            DriveCameraMode::Cockpit => DriveCameraMode::EngineBay,
            DriveCameraMode::EngineBay => DriveCameraMode::Chase,
        }
    }

    pub fn label_uk(self) -> &'static str {
        match self {
            DriveCameraMode::Chase => "Ззовні",
            DriveCameraMode::Cockpit => "Салон",
            DriveCameraMode::EngineBay => "Моторний відсік",
        }
    }
}

#[derive(Resource, Debug, Clone, Default)]
pub struct DriveInput {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub handbrake: bool,
}

#[derive(Resource, Debug, Clone)]
pub struct DrivingState {
    pub position: Vec3,
    pub heading_rad: f32,
    pub speed_mps: f32,
    pub steer_angle_rad: f32,
    pub wheel_spin_rad: f32,
    pub gear: Gear02K,
    pub auto_shift: bool,
    pub shift_cooldown: f32,
    pub pitch_rad: f32,
    pub roll_rad: f32,
    pub headlights_on: bool,
    pub hazards_on: bool,
    pub camera_mode: DriveCameraMode,
    pub sprint_timer: f32,
    pub sprint_armed: bool,
    pub best_0_100_s: Option<f32>,
    pub surface: RoadSurface,
    pub wheel_slip: bool,
}

impl Default for DrivingState {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            heading_rad: 0.0,
            speed_mps: 0.0,
            steer_angle_rad: 0.0,
            wheel_spin_rad: 0.0,
            gear: Gear02K::Neutral,
            auto_shift: true,
            shift_cooldown: 0.0,
            pitch_rad: 0.0,
            roll_rad: 0.0,
            headlights_on: true,
            hazards_on: false,
            camera_mode: DriveCameraMode::Chase,
            sprint_timer: 0.0,
            sprint_armed: true,
            best_0_100_s: None,
            surface: RoadSurface::WinterAsphalt,
            wheel_slip: false,
        }
    }
}

impl DrivingState {
    pub fn speed_kmh(&self) -> f32 {
        self.speed_mps * 3.6
    }
}

pub fn on_enter_driving(
    mut drv: ResMut<DrivingState>,
    mut pt: ResMut<PowertrainState>,
    mut parts_q: Query<&mut CarPart>,
) {
    // Close hood/doors gently when entering driving mode for clean silhouette
    for mut p in &mut parts_q {
        if let Some(ref mut h) = p.hinge {
            h.target_open = false;
        }
    }
    // Start smoothly just outside the garage apron facing down the main straight (-Z)
    if drv.position.distance(Vec3::ZERO) < 1.0 {
        drv.position = Vec3::new(0.0, 0.0, -14.0);
        drv.heading_rad = 0.0;
        drv.speed_mps = 0.0;
    }
    if drv.gear == Gear02K::Neutral && drv.auto_shift {
        drv.gear = Gear02K::First;
    }
    // Auto-start engine if it's fully assembled and ready to crank
    if !pt.engine_running && pt.can_crank && pt.firing_cylinders >= 3 {
        pt.ignition_on = true;
        pt.engine_running = true;
        pt.rpm = 820.0;
    }
}

pub fn on_enter_mechanic(mut drv: ResMut<DrivingState>, mut car_root_q: Query<&mut Transform, With<GolfCarRoot>>) {
    drv.position = Vec3::ZERO;
    drv.heading_rad = 0.0;
    drv.speed_mps = 0.0;
    drv.steer_angle_rad = 0.0;
    drv.pitch_rad = 0.0;
    drv.roll_rad = 0.0;
    drv.gear = Gear02K::Neutral;
    if let Ok(mut tf) = car_root_q.single_mut() {
        tf.translation = Vec3::ZERO;
        tf.rotation = Quat::IDENTITY;
    }
}

pub fn gather_drive_input(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<State<GameMode>>,
    mut input: ResMut<DriveInput>,
    mut drv: ResMut<DrivingState>,
) {
    if *mode.get() != GameMode::Driving {
        input.throttle = 0.0;
        input.brake = 0.0;
        input.steer = 0.0;
        input.handbrake = false;
        return;
    }

    input.throttle = if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        1.0
    } else {
        0.0
    };
    input.brake = if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        1.0
    } else {
        0.0
    };
    let mut s = 0.0;
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        s += 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        s -= 1.0;
    }
    input.steer = s;
    input.handbrake = keys.pressed(KeyCode::Space);

    if keys.just_pressed(KeyCode::KeyM) {
        drv.auto_shift = !drv.auto_shift;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        drv.gear = drv.gear.shift_up();
    }
    if keys.just_pressed(KeyCode::KeyQ) {
        drv.gear = drv.gear.shift_down();
    }
    if keys.just_pressed(KeyCode::KeyL) {
        drv.headlights_on = !drv.headlights_on;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        drv.hazards_on = !drv.hazards_on;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        drv.camera_mode = drv.camera_mode.next();
    }
    if keys.just_pressed(KeyCode::KeyR) {
        drv.position = Vec3::new(0.0, 0.0, -14.0);
        drv.heading_rad = 0.0;
        drv.speed_mps = 0.0;
        drv.gear = if drv.auto_shift {
            Gear02K::First
        } else {
            Gear02K::Neutral
        };
        drv.sprint_timer = 0.0;
        drv.sprint_armed = true;
    }
}

/// Deterministic 60 Hz FixedUpdate vehicle physics step (shared by game and headless cargo tests!).
pub fn step_driving_physics_fixed(
    time: Res<Time<Fixed>>,
    mode: Res<State<GameMode>>,
    input: Res<DriveInput>,
    mut drv: ResMut<DrivingState>,
    mut pt: ResMut<PowertrainState>,
) {
    if *mode.get() != GameMode::Driving {
        return;
    }
    let dt = time.delta_secs();
    pt.throttle = input.throttle;

    // Speed-sensitive steering (33° low speed -> 9° highway)
    let speed_abs = drv.speed_mps.abs();
    let max_steer = (33.0_f32 - speed_abs * 0.55).clamp(9.0, 33.0).to_radians();
    let target_steer = input.steer * max_steer;
    drv.steer_angle_rad += (target_steer - drv.steer_angle_rad) * (dt * 7.0).min(1.0);

    if drv.shift_cooldown > 0.0 {
        drv.shift_cooldown = (drv.shift_cooldown - dt).max(0.0);
    }

    // Auto reverse / auto gear shifting when in Auto mode
    if drv.auto_shift {
        if input.brake > 0.5 && drv.speed_mps < 0.8 && input.throttle < 0.1 {
            drv.gear = Gear02K::Reverse;
        } else if input.throttle > 0.2 && drv.gear == Gear02K::Reverse && drv.speed_mps > -0.8 {
            drv.gear = Gear02K::First;
        } else if drv.gear == Gear02K::Neutral && input.throttle > 0.1 {
            drv.gear = Gear02K::First;
        }
    }

    let gear_ratio = drv.gear.ratio();
    let total_ratio = gear_ratio * Gear02K::FINAL_DRIVE;

    // Compute engine drive force + winter surface grip & ASR slip check
    let surface = surface_at(drv.position);
    drv.surface = surface;
    let max_traction = surface.grip() * GOLF4_MASS_KG * 9.81;
    let mut drive_force = 0.0_f32;
    drv.wheel_slip = false;
    let coupled = pt.engine_running && pt.can_drive && gear_ratio != 0.0;

    if coupled {
        let wheel_omega = drv.speed_mps / WHEEL_RADIUS_M;
        let wheel_rpm = (wheel_omega * total_ratio * 60.0 / std::f32::consts::TAU).abs();
        let base_idle = azd_idle_target_rpm(pt.coolant_temp_c);
        let idle_floor = if pt.firing_cylinders == 3 {
            base_idle + (pt.crank_angle * 1.5).sin() * 115.0
        } else {
            base_idle
        };
        let target_rpm = wheel_rpm.max(idle_floor + input.throttle * 1400.0).min(6550.0);
        pt.rpm += (target_rpm - pt.rpm) * (dt * 12.0).min(1.0);

        let torque_nm = azd_engine_torque_nm(pt.rpm, input.throttle, pt.firing_cylinders);
        let eff = 0.90;
        let throttle_axis = if drv.gear == Gear02K::Reverse {
            input.brake.max(input.throttle)
        } else {
            input.throttle
        };
        let effective_torque = if drv.gear == Gear02K::Reverse {
            azd_engine_torque_nm(pt.rpm, throttle_axis, pt.firing_cylinders)
        } else {
            torque_nm
        };
        let raw_drive = (effective_torque * total_ratio * eff) / WHEEL_RADIUS_M;
        if raw_drive.abs() > max_traction {
            drv.wheel_slip = true;
            drive_force = raw_drive.signum() * max_traction;
        } else {
            drive_force = raw_drive;
        }

        // Auto upshift / downshift on 02K ratios
        if drv.auto_shift && drv.shift_cooldown <= 0.0 && drv.gear != Gear02K::Reverse {
            let upshift_rpm = if input.throttle > 0.7 { 5850.0 } else { 3200.0 };
            if pt.rpm > upshift_rpm && drv.gear != Gear02K::Fifth {
                drv.gear = drv.gear.shift_up();
                drv.shift_cooldown = 0.35;
            } else if pt.rpm < 1650.0 && drv.gear != Gear02K::First && drv.speed_mps > 0.5 {
                drv.gear = drv.gear.shift_down();
                drv.shift_cooldown = 0.35;
            }
        }
    } else if pt.engine_running {
        let base_idle = azd_idle_target_rpm(pt.coolant_temp_c);
        let idle_target = if pt.firing_cylinders == 3 {
            base_idle + (pt.crank_angle * 1.5).sin() * 115.0
        } else {
            base_idle
        };
        let rev_target = idle_target + input.throttle * 5600.0;
        pt.rpm += (rev_target - pt.rpm) * (dt * 5.0).min(1.0);
    }

    // Braking (capped by winter tire grip -> ABS!), aero drag (2001 passport Cx=0.31, A=2.13 m²), rolling resistance
    let mut brake_force = 0.0_f32;
    let braking_now = if drv.gear == Gear02K::Reverse && drv.speed_mps < -0.1 {
        input.throttle
    } else {
        input.brake
    };
    if braking_now > 0.01 && drv.speed_mps.abs() > 0.05 {
        let raw_brake = 9800.0 * braking_now;
        if raw_brake > max_traction {
            drv.wheel_slip = true;
        }
        brake_force = -drv.speed_mps.signum() * raw_brake.min(max_traction);
    }
    if input.handbrake && drv.speed_mps.abs() > 0.05 {
        brake_force += -drv.speed_mps.signum() * (6800.0_f32).min(max_traction * 0.85);
    }

    let aero_drag = -0.5
        * 1.225
        * GOLF4_2001_PASSPORT.drag_cx
        * GOLF4_2001_PASSPORT.frontal_area_m2
        * drv.speed_mps
        * drv.speed_mps.abs();
    let rolling = if drv.speed_mps.abs() > 0.02 {
        -drv.speed_mps.signum() * 155.0
    } else {
        0.0
    };
    let engine_brake = if coupled && input.throttle < 0.05 && drv.gear != Gear02K::Reverse {
        -drv.speed_mps * 45.0
    } else {
        0.0
    };

    let accel = (drive_force + brake_force + aero_drag + rolling + engine_brake) / GOLF4_MASS_KG;
    drv.speed_mps += accel * dt;

    // Prevent tiny crawl jitter when stopped & braking
    if braking_now > 0.2 && input.throttle < 0.05 && drv.speed_mps.abs() < 0.25 && drv.gear != Gear02K::Reverse {
        drv.speed_mps = 0.0;
    }
    drv.speed_mps = drv.speed_mps.clamp(-14.0, 56.0);

    // Bicycle model steering kinematics (wheelbase = 2.511 m)
    if drv.speed_mps.abs() > 0.05 {
        let yaw_rate = (drv.speed_mps / 2.511) * drv.steer_angle_rad.tan();
        drv.heading_rad += yaw_rate * dt;
    }

    let forward = Vec3::new(-drv.heading_rad.sin(), 0.0, -drv.heading_rad.cos());
    let spd = drv.speed_mps;
    drv.position += forward * spd * dt;
    // Keep within the expansive test circuit grounds
    drv.position.x = drv.position.x.clamp(-120.0, 210.0);
    drv.position.z = drv.position.z.clamp(-330.0, 35.0);

    // Live wheel spin angle (forward roll = +X rotation in raw glTF space)
    drv.wheel_spin_rad = (drv.wheel_spin_rad + (drv.speed_mps / WHEEL_RADIUS_M) * dt) % (std::f32::consts::TAU * 64.0);

    // Suspension pitch & cornering roll spring-damper
    let lateral_g = (drv.speed_mps * drv.speed_mps / 2.511) * drv.steer_angle_rad.tan() / 9.81;
    let target_pitch = (-accel * 0.0085).clamp(-0.045, 0.045);
    let target_roll = (-lateral_g * 0.042).clamp(-0.065, 0.065);
    drv.pitch_rad += (target_pitch - drv.pitch_rad) * (dt * 7.5).min(1.0);
    drv.roll_rad += (target_roll - drv.roll_rad) * (dt * 7.5).min(1.0);

    // 0–100 km/h sprint timer
    let kmh = drv.speed_kmh();
    if kmh < 1.0 {
        drv.sprint_armed = true;
        if input.throttle < 0.1 {
            drv.sprint_timer = 0.0;
        }
    } else if drv.sprint_armed && kmh >= 1.5 && kmh < 100.0 {
        drv.sprint_timer += dt;
    } else if drv.sprint_armed && kmh >= 100.0 {
        drv.sprint_armed = false;
        let t = drv.sprint_timer;
        drv.best_0_100_s = Some(drv.best_0_100_s.map_or(t, |prev| prev.min(t)));
    }
}

pub fn sync_driving_transforms_and_lights(
    time: Res<Time>,
    mode: Res<State<GameMode>>,
    drv: Res<DrivingState>,
    input: Res<DriveInput>,
    winter: Res<WinterWorldState>,
    light_mats: Res<CarLightMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut car_root_q: Query<&mut Transform, (With<GolfCarRoot>, Without<GolfCarSuspensionBody>, Without<CarPart>, Without<MainCamera>)>,
    mut susp_q: Query<&mut Transform, (With<GolfCarSuspensionBody>, Without<GolfCarRoot>, Without<CarPart>, Without<MainCamera>)>,
    mut parts_q: Query<(&CarPart, &mut Transform), (Without<GolfCarRoot>, Without<GolfCarSuspensionBody>, Without<MainCamera>)>,
    mut beam_q: Query<&mut Visibility, With<HeadlightBeamLight>>,
    mut cam_q: Query<&mut Transform, (With<MainCamera>, Without<GolfCarRoot>, Without<GolfCarSuspensionBody>, Without<CarPart>)>,
) {
    let dt = time.delta_secs().min(0.05);

    if *mode.get() == GameMode::Driving {
        if let Ok(mut root_tf) = car_root_q.single_mut() {
            root_tf.translation = drv.position;
            root_tf.rotation = Quat::from_rotation_y(drv.heading_rad);
        }
        if let Ok(mut susp_tf) = susp_q.single_mut() {
            susp_tf.rotation = Quat::from_euler(EulerRot::YXZ, 0.0, drv.pitch_rad, drv.roll_rad);
        }
        // Camera follow
        if let Ok(mut cam_tf) = cam_q.single_mut() {
            let car_rot = Quat::from_rotation_y(drv.heading_rad);
            match drv.camera_mode {
                DriveCameraMode::Chase => {
                    let desired_pos = drv.position + car_rot * Vec3::new(0.0, 2.05, 5.45);
                    let look_target = drv.position + car_rot * Vec3::new(0.0, 0.72, -3.5);
                    cam_tf.translation = cam_tf.translation.lerp(desired_pos, (dt * 7.0).min(1.0));
                    cam_tf.look_at(look_target, Vec3::Y);
                }
                DriveCameraMode::Cockpit => {
                    // Seat eye directly behind the 3D VW steering wheel (Bevy GolfCarRoot space: X=+0.37, Y=0.86, Z=-0.39)
                    // Wait: verify live coordinate via car_tf + R_y(PI) -> driver side is X=+0.37 (or -0.37 for LHD)
                    let eye = drv.position + car_rot * Vec3::new(0.37, 1.12, 0.22);
                    let look_target = drv.position + car_rot * Vec3::new(0.37, 0.90, -2.5);
                    cam_tf.translation = eye;
                    cam_tf.look_at(look_target, Vec3::Y);
                }
                DriveCameraMode::EngineBay => {
                    let eye = drv.position + car_rot * Vec3::new(-0.75, 1.85, -3.15);
                    let look_target = drv.position + car_rot * Vec3::new(0.05, 0.65, -1.25);
                    cam_tf.translation = eye;
                    cam_tf.look_at(look_target, Vec3::Y);
                }
            }
        }
    } else if let Ok(mut susp_tf) = susp_q.single_mut() {
        susp_tf.rotation = Quat::IDENTITY;
    }

    // Apply wheel steer + forward roll spin + live 3D cockpit controls + wipers
    let wiper_sweep = if winter.wiper_phase > 0.001 {
        (0.5 - 0.5 * winter.wiper_phase.cos()) * 1.22
    } else {
        0.0
    };
    for (part, mut tf) in &mut parts_q {
        match part.spin_role {
            Some(SpinRole::WheelFront { .. }) => {
                tf.rotation = part.base_rotation
                    * Quat::from_rotation_y(drv.steer_angle_rad)
                    * Quat::from_rotation_x(drv.wheel_spin_rad);
            }
            Some(SpinRole::WheelRear { .. }) => {
                tf.rotation = part.base_rotation * Quat::from_rotation_x(drv.wheel_spin_rad);
            }
            Some(SpinRole::SteeringWheel) => {
                tf.rotation = part.base_rotation * Quat::from_rotation_z(-drv.steer_angle_rad * 7.5);
            }
            Some(SpinRole::GearStick) => {
                let (gx, gz) = match drv.gear {
                    Gear02K::First => (0.14, 0.14),
                    Gear02K::Second => (-0.14, 0.14),
                    Gear02K::Third => (0.14, 0.0),
                    Gear02K::Fourth => (-0.14, 0.0),
                    Gear02K::Fifth => (0.14, -0.14),
                    Gear02K::Reverse => (-0.16, -0.18),
                    Gear02K::Neutral => (0.0, 0.0),
                };
                tf.rotation = part.base_rotation * Quat::from_euler(EulerRot::XYZ, gx, 0.0, gz);
            }
            Some(SpinRole::Handbrake) => {
                let pull = if input.handbrake { -0.45 } else { 0.0 };
                tf.rotation = part.base_rotation * Quat::from_rotation_x(pull);
            }
            Some(SpinRole::Wiper { left: _ }) => {
                tf.rotation = part.base_rotation * Quat::from_rotation_y(wiper_sweep);
            }
            _ => {}
        }
    }

    // Headlight SpotLight beams
    let beam_vis = if drv.headlights_on && *mode.get() == GameMode::Driving {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut beam_q {
        *v = beam_vis;
    }

    // Dynamic emissive taillight / brake / reverse / hazard materials
    let braking = *mode.get() == GameMode::Driving && (input.brake > 0.1 || input.handbrake);
    if let Some(ref h) = light_mats.taillight_red
        && let Some(mut mat) = materials.get_mut(h)
    {
        mat.emissive = if braking {
            LinearRgba::new(2.8, 0.06, 0.04, 1.0)
        } else if drv.headlights_on {
            LinearRgba::new(0.48, 0.015, 0.01, 1.0)
        } else {
            LinearRgba::BLACK
        };
    }
    if let Some(ref h) = light_mats.reverse_white
        && let Some(mut mat) = materials.get_mut(h)
    {
        mat.emissive = if drv.gear == Gear02K::Reverse && *mode.get() == GameMode::Driving {
            LinearRgba::new(4.5, 4.4, 4.0, 1.0)
        } else {
            LinearRgba::BLACK
        };
    }
    if let Some(ref h) = light_mats.turn_amber
        && let Some(mut mat) = materials.get_mut(h)
    {
        let blink = (time.elapsed_secs() * 2.2).sin() > 0.0;
        mat.emissive = if drv.hazards_on && blink {
            LinearRgba::new(5.5, 2.2, 0.08, 1.0)
        } else {
            LinearRgba::BLACK
        };
    }
}
