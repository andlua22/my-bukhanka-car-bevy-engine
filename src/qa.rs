use crate::car_loader::{CarAssemblyRegistry, CarPart, GolfCarRoot};
use crate::driving::{DriveCameraMode, DrivingState};
use crate::mechanic::{MainCamera, MechanicState};
use crate::powertrain::{Gear02K, PowertrainState};
use crate::winter::WinterWorldState;
use crate::world::GarageLift;
use crate::GameMode;
use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Capturing, Screenshot, save_to_disk};
use std::path::PathBuf;

#[derive(Resource, Debug, Clone)]
pub struct QaCaptureConfig {
    pub output_dir: PathBuf,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct QaCaptureState {
    pub stage: u32,
    pub wait_frames: u32,
    pub wait_secs: f32,
    pub awaiting_save: Option<PathBuf>,
}

pub fn run_qa_screenshot_sequence(
    mut commands: Commands,
    time: Res<Time>,
    cfg: Option<Res<QaCaptureConfig>>,
    mut qa: ResMut<QaCaptureState>,
    registry: Res<CarAssemblyRegistry>,
    capturing_q: Query<Entity, With<Capturing>>,
    mut next_mode: ResMut<NextState<GameMode>>,
    mut mech: ResMut<MechanicState>,
    mut lift: ResMut<GarageLift>,
    mut drv: ResMut<DrivingState>,
    mut pt: ResMut<PowertrainState>,
    mut winter: ResMut<WinterWorldState>,
    mut parts_q: Query<&mut CarPart>,
    mut car_root_q: Query<&mut Transform, (With<GolfCarRoot>, Without<MainCamera>)>,
    mut cam_q: Query<&mut Transform, (With<MainCamera>, Without<GolfCarRoot>)>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(cfg) = cfg else {
        return;
    };
    if !registry.loaded {
        return;
    }
    if parts_q.iter().count() < crate::catalog::ALL_PARTS.len() {
        return;
    }

    if let Some(ref path) = qa.awaiting_save {
        if capturing_q.is_empty() && path.exists() {
            info!("QA screenshot saved: {}", path.display());
            qa.awaiting_save = None;
            qa.stage += 1;
            qa.wait_frames = 0;
            qa.wait_secs = 0.0;
        }
        return;
    }

    match qa.stage {
        // Stage 0: 1:1 2001 VW Golf Mk4 closed-hood front-left 3/4 beauty shot inside winter garage
        0 => {
            if qa.wait_frames == 0 {
                let _ = std::fs::create_dir_all(&cfg.output_dir);
                next_mode.set_if_different(GameMode::Mechanic);
                mech.orbit_mode = true;
                mech.orbit_focus = Vec3::new(0.0, 0.56, -0.92);
                mech.orbit_yaw = std::f32::consts::PI + 0.56;
                mech.orbit_pitch = 0.19;
                mech.orbit_dist = 3.85;
                mech.exploded_target = 0.0;
                mech.exploded_current = 0.0;
                lift.target_height = 0.0;
                lift.current_height = 0.0;
                winter.garage_door_open = false;
                winter.garage_door_progress = 0.0;
                winter.show_passport = false;
                mech.selected_part = Some("Part_Golf4_Headlight_L".to_owned());
                mech.notify("2001 VW Golf IV 1.6 16V AZD • Натисніть [P] для Техпаспорта ТЗ");

                for mut p in &mut parts_q {
                    if let Some(ref mut h) = p.hinge {
                        h.target_open = false;
                        h.angle = 0.0;
                    }
                }
            }
            qa.wait_frames += 1;
            qa.wait_secs += time.delta_secs();
            if qa.wait_secs >= 7.5 && qa.wait_frames >= 45 {
                let path = cfg.output_dir.join("bevy_qa_1_winter_garage_1to1_front.png");
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()));
                qa.awaiting_save = Some(path);
            }
        }
        // Stage 1: Open hood + exploded AZD 16V on lift + open garage door showing snowy pines outside!
        1 => {
            if qa.wait_frames == 0 {
                mech.orbit_mode = true;
                lift.target_height = 0.55;
                lift.current_height = 0.55;
                mech.exploded_target = 0.72;
                mech.exploded_current = 0.72;
                winter.garage_door_open = true;
                winter.garage_door_progress = 1.0;
                winter.show_passport = false;
                mech.orbit_focus = Vec3::new(0.0, 0.90, -0.82);
                mech.orbit_yaw = std::f32::consts::PI - 0.82;
                mech.orbit_pitch = 0.28;
                mech.orbit_dist = 5.35;
                mech.selected_part = Some("Part_AZD_IgnitionCoil_1".to_owned());
                mech.notify("Вибух-схема AZD 16V + КПП 02K ERT • Ворота відчинено");
                if let Ok(mut ctf) = car_root_q.single_mut() {
                    ctf.translation = Vec3::new(0.0, 0.55, 0.0);
                }
            }
            qa.wait_frames += 1;
            if qa.wait_frames >= 22 {
                let path = cfg.output_dir.join("bevy_qa_2_open_hood_and_exploded_azd.png");
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()));
                qa.awaiting_save = Some(path);
            }
        }
        // Stage 2: 1st-person driver's cockpit view (3D steering wheel, blue gauges, wipers & snowy track)
        2 => {
            if qa.wait_frames == 0 {
                next_mode.set_if_different(GameMode::Driving);
                mech.exploded_target = 0.0;
                mech.exploded_current = 0.0;
                lift.target_height = 0.0;
                lift.current_height = 0.0;
                winter.garage_door_open = true;
                winter.garage_door_progress = 1.0;
                winter.wipers_on = true;
                winter.wiper_phase = 0.85;
                winter.windshield_frost = 0.14;
                winter.cabin_temp_c = 19.0;
                winter.show_passport = false;
                for mut p in &mut parts_q {
                    if let Some(ref mut h) = p.hinge {
                        h.target_open = false;
                        h.angle = 0.0;
                    }
                }
                drv.position = Vec3::new(0.0, 0.0, -56.0);
                drv.heading_rad = 0.0;
                drv.speed_mps = 16.5; // ~59 km/h
                drv.steer_angle_rad = -0.06;
                drv.gear = Gear02K::Third;
                drv.headlights_on = true;
                drv.camera_mode = DriveCameraMode::Cockpit;
                pt.ignition_on = true;
                pt.engine_running = true;
                pt.rpm = 2680.0;
                pt.coolant_temp_c = 84.0;
                pt.firing_cylinders = 4;
                pt.dtc_codes.clear();
            }
            qa.wait_frames += 1;
            if qa.wait_frames >= 18 {
                let path = cfg.output_dir.join("bevy_qa_3_cockpit_first_person_winter.png");
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()));
                qa.awaiting_save = Some(path);
            }
        }
        // Stage 3: Exterior winter driving chase shot (snowbanks, pines, cold exhaust vapor, rear plate & Tech Passport!)
        3 => {
            if qa.wait_frames == 0 {
                drv.position = Vec3::new(0.0, 0.0, -78.0);
                drv.heading_rad = 0.0;
                drv.speed_mps = 21.8;
                drv.gear = Gear02K::Fourth;
                drv.camera_mode = DriveCameraMode::Chase;
                winter.wipers_on = false;
                winter.windshield_frost = 0.0;
                winter.show_passport = true; // Verify Tech Passport [P] Ukrainian certificate rendering!
                pt.rpm = 2850.0;
                pt.coolant_temp_c = 52.0; // Shows thick white cold-weather exhaust vapor plume!
                if let Ok(mut cam_tf) = cam_q.single_mut() {
                    cam_tf.translation = Vec3::new(0.55, 1.92, -72.8);
                    cam_tf.look_at(Vec3::new(0.0, 0.68, -81.5), Vec3::Y);
                }
            }
            qa.wait_frames += 1;
            if qa.wait_frames >= 22 {
                let path = cfg.output_dir.join("bevy_qa_4_winter_driving_snow_exhaust.png");
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()));
                qa.awaiting_save = Some(path);
            }
        }
        _ => {
            info!("All 4 Bevy Winter QA screenshots captured — exiting cleanly.");
            exit.write(AppExit::Success);
        }
    }
}
