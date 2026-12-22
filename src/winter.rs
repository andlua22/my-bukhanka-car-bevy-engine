use crate::car_loader::GolfCarRoot;
use crate::driving::DrivingState;
use crate::mechanic::{MainCamera, MechanicState};
use crate::powertrain::PowertrainState;
use crate::GameMode;
use bevy::picking::Pickable;
use bevy::prelude::*;
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadSurface {
    WinterAsphalt,
    SnowPack,
    BlackIce,
}

impl RoadSurface {
    pub fn grip(self) -> f32 {
        match self {
            RoadSurface::WinterAsphalt => 0.88,
            RoadSurface::SnowPack => 0.50,
            RoadSurface::BlackIce => 0.30,
        }
    }

    pub fn label_uk(self) -> &'static str {
        match self {
            RoadSurface::WinterAsphalt => "Асфальт",
            RoadSurface::SnowPack => "Сніг",
            RoadSurface::BlackIce => "Ожеледиця",
        }
    }
}

/// Evaluates winter road surface grip under world XZ coordinate (pure function, used in tests!).
pub fn surface_at(pos: Vec3) -> RoadSurface {
    // Inside heated garage concrete floor
    if pos.x.abs() < 5.7 && pos.z > -6.4 && pos.z < 6.4 {
        return RoadSurface::WinterAsphalt;
    }
    // Black-ice patches on the curves & entry of main straight
    let ice_zones = [
        (Vec3::new(0.0, 0.0, -148.0), 11.0_f32),
        (Vec3::new(55.0, 0.0, -300.0), 16.0_f32),
        (Vec3::new(55.0, 0.0, 30.0), 16.0_f32),
        (Vec3::new(110.0, 0.0, -135.0), 12.0_f32),
    ];
    for (center, r) in ice_zones {
        if Vec2::new(pos.x - center.x, pos.z - center.z).length() < r {
            return RoadSurface::BlackIce;
        }
    }
    // Main cleared straightaway (x near 0) & back straightaway (x near 110)
    if (pos.x.abs() < 6.8 && pos.z <= -6.4 && pos.z >= -245.0)
        || ((pos.x - 110.0).abs() < 6.8 && pos.z <= -25.0 && pos.z >= -245.0)
    {
        return RoadSurface::WinterAsphalt;
    }
    // Curved ends of the stadium track
    for cz in [-245.0_f32, -25.0] {
        let d = Vec2::new(pos.x - 55.0, pos.z - cz).length();
        if (d - 55.0).abs() < 7.2 {
            return RoadSurface::SnowPack;
        }
    }
    RoadSurface::SnowPack
}

#[derive(Resource, Debug, Clone)]
pub struct WinterWorldState {
    pub outside_temp_c: f32,
    pub garage_temp_c: f32,
    pub ambient_temp_c: f32,
    pub cabin_temp_c: f32,
    pub garage_door_open: bool,
    pub garage_door_progress: f32, // 0.0 = closed, 1.0 = open overhead
    pub cabin_heater_on: bool,
    pub wipers_on: bool,
    pub wiper_phase: f32,
    pub windshield_frost: f32, // 0.0 = crystal clear, 1.0 = iced over
    pub player_warmth: f32,    // 0..100%
    pub player_energy: f32,    // 0..100%
    pub money_uah: i32,
    pub show_passport: bool,
    // Winter circuit delivery / lap job
    pub active_checkpoint: usize,
    pub lap_timer: f32,
    pub best_lap_s: Option<f32>,
    pub laps_completed: u32,
}

impl Default for WinterWorldState {
    fn default() -> Self {
        Self {
            outside_temp_c: -14.0,
            garage_temp_c: 17.5,
            ambient_temp_c: 17.5,
            cabin_temp_c: 15.0,
            garage_door_open: false,
            garage_door_progress: 0.0,
            cabin_heater_on: true,
            wipers_on: false,
            wiper_phase: 0.0,
            windshield_frost: 0.08,
            player_warmth: 95.0,
            player_energy: 92.0,
            money_uah: 4850,
            show_passport: false,
            active_checkpoint: 0,
            lap_timer: 0.0,
            best_lap_s: None,
            laps_completed: 0,
        }
    }
}

pub const CHECKPOINTS: [Vec3; 4] = [
    Vec3::new(0.0, 0.5, -135.0),
    Vec3::new(55.0, 0.5, -300.0),
    Vec3::new(110.0, 0.5, -135.0),
    Vec3::new(0.0, 0.5, -42.0),
];

#[derive(Component)]
pub struct GarageOverheadDoor;

#[derive(Component)]
pub struct SnowflakeParticle {
    pub seed: f32,
    pub speed: f32,
}

#[derive(Component)]
pub struct ExhaustVaporPuff {
    pub age: f32,
    pub life: f32,
    pub drift: Vec3,
}

#[derive(Component)]
pub struct CheckpointBeacon(pub usize);

pub fn setup_winter_fx(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Insulated sectional garage overhead door at z = -6.32 (between workshop and snowy track)
    let door_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.24, 0.28, 0.34),
        metallic: 0.35,
        perceptual_roughness: 0.52,
        ..default()
    });
    commands.spawn((
        Name::new("Garage_OverheadDoor"),
        GarageOverheadDoor,
        Mesh3d(meshes.add(Cuboid::new(10.8, 3.85, 0.14))),
        MeshMaterial3d(door_mat),
        Transform::from_xyz(0.0, 1.925, -6.32),
        Pickable::IGNORE,
    ));

    // Falling 3D snowflakes (lightweight spheres wrapped around camera, hidden inside closed garage)
    let flake_mesh = meshes.add(Sphere::new(0.042));
    let flake_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.98, 1.0),
        emissive: LinearRgba::new(0.55, 0.65, 0.80, 1.0),
        unlit: true,
        ..default()
    });
    for i in 0..160usize {
        let f = i as f32;
        let x = ((f * 13.37).sin()) * 19.0;
        let y = (f * 0.71) % 12.0 + 0.5;
        let z = -22.0 + ((f * 9.17).cos()) * 19.0;
        commands.spawn((
            Name::new("Snowflake"),
            SnowflakeParticle {
                seed: f * 1.93,
                speed: 1.55 + (i % 5) as f32 * 0.28,
            },
            Mesh3d(flake_mesh.clone()),
            MeshMaterial3d(flake_mat.clone()),
            Transform::from_xyz(x, y, z),
            Pickable::IGNORE,
        ));
    }

    // Cold-weather exhaust condensation puffs (attached in world space, emitted from rear-left twin tailpipe)
    let puff_mesh = meshes.add(Sphere::new(0.11));
    let puff_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.92, 0.95, 1.0, 0.42),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    for i in 0..16usize {
        commands.spawn((
            Name::new("ExhaustVapor"),
            ExhaustVaporPuff {
                age: i as f32 * 0.11,
                life: 1.75,
                drift: Vec3::new(((i as f32) * 2.1).sin() * 0.18, 0.48, 0.15),
            },
            Mesh3d(puff_mesh.clone()),
            MeshMaterial3d(puff_mat.clone()),
            Transform::from_xyz(0.0, -50.0, 0.0),
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
    }

    // 4 Winter delivery / time-trial checkpoint beacons
    let beacon_mesh = meshes.add(Cylinder::new(0.32, 4.5));
    let beacon_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.15, 0.85, 0.45, 0.35),
        emissive: LinearRgba::new(0.15, 1.8, 0.65, 1.0),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    for (idx, pos) in CHECKPOINTS.iter().enumerate() {
        commands.spawn((
            Name::new(format!("Checkpoint_{}", idx)),
            CheckpointBeacon(idx),
            Mesh3d(beacon_mesh.clone()),
            MeshMaterial3d(beacon_mat.clone()),
            Transform::from_xyz(pos.x, 2.25, pos.z),
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
    }
}

pub fn update_winter_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut winter: ResMut<WinterWorldState>,
    mut mech: ResMut<MechanicState>,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        winter.show_passport = !winter.show_passport;
    } else if keys.just_pressed(KeyCode::Escape) && winter.show_passport {
        winter.show_passport = false;
    }
    if keys.just_pressed(KeyCode::KeyO) {
        winter.garage_door_open = !winter.garage_door_open;
        mech.notify(if winter.garage_door_open {
            "Ворота гаража: ВІДЧИНЯЮТЬСЯ (увага, заходить мороз -14°C!)"
        } else {
            "Ворота гаража: ЗАЧИНЯЮТЬСЯ (обігрівач тримає +18°C)"
        });
    }
    if keys.just_pressed(KeyCode::KeyH) {
        winter.cabin_heater_on = !winter.cabin_heater_on;
        mech.notify(if winter.cabin_heater_on {
            "Пічка / обдув скла: УВІМКНЕНО"
        } else {
            "Пічка / обдув скла: ВИМКНЕНО"
        });
    }
    if keys.just_pressed(KeyCode::KeyX) {
        winter.wipers_on = !winter.wipers_on;
        mech.notify(if winter.wipers_on {
            "Двірники: УВІМКНЕНО"
        } else {
            "Двірники: ВИМКНЕНО"
        });
    }
    if keys.just_pressed(KeyCode::KeyK) {
        winter.player_warmth = (winter.player_warmth + 35.0).min(100.0);
        winter.player_energy = (winter.player_energy + 40.0).min(100.0);
        mech.notify("Гаряча кава з термоса! Тепло і бадьорість відновлено.");
    }
}

pub fn update_winter_simulation(
    time: Res<Time>,
    mode: Res<State<GameMode>>,
    mut winter: ResMut<WinterWorldState>,
    pt: Res<PowertrainState>,
    drv: Res<DrivingState>,
    mut mech: ResMut<MechanicState>,
    mut door_q: Query<&mut Transform, With<GarageOverheadDoor>>,
    mut beacon_q: Query<(&CheckpointBeacon, &mut Visibility)>,
) {
    let dt = time.delta_secs().min(0.05);

    // Auto-open overhead door when transitioning to Driving mode
    if *mode.get() == GameMode::Driving && !winter.garage_door_open {
        winter.garage_door_open = true;
    }

    // Animate insulated sectional overhead garage door
    let target_open = if winter.garage_door_open { 1.0 } else { 0.0 };
    winter.garage_door_progress += (target_open - winter.garage_door_progress) * (dt * 2.8).min(1.0);
    if let Ok(mut dtf) = door_q.single_mut() {
        let p = winter.garage_door_progress;
        dtf.translation = Vec3::new(0.0, 1.925 + p * 2.55, -6.32 + p * 1.65);
        dtf.rotation = Quat::from_rotation_x(p * 1.52);
    }

    // Thermal simulation: garage, ambient, cabin, and frost
    let target_garage = if winter.garage_door_open { -6.0 } else { 18.0 };
    winter.garage_temp_c += (target_garage - winter.garage_temp_c) * (dt * 0.14).min(1.0);
    winter.ambient_temp_c = if *mode.get() == GameMode::Mechanic {
        winter.garage_temp_c
    } else {
        winter.outside_temp_c
    };

    let heater_target = if winter.cabin_heater_on && pt.engine_running && pt.coolant_temp_c > 42.0 {
        22.5
    } else {
        winter.ambient_temp_c
    };
    winter.cabin_temp_c += (heater_target - winter.cabin_temp_c) * (dt * 0.12).min(1.0);

    // Windshield frost builds outside in -14°C unless heater/wipers clear it
    if *mode.get() == GameMode::Driving {
        if winter.cabin_heater_on && pt.coolant_temp_c > 45.0 {
            winter.windshield_frost = (winter.windshield_frost - dt * 0.09).max(0.0);
        } else if winter.cabin_temp_c < 4.0 {
            winter.windshield_frost = (winter.windshield_frost + dt * 0.018).min(0.62);
        }
        if winter.wipers_on {
            winter.windshield_frost = (winter.windshield_frost - dt * 0.055).max(0.0);
        }
    } else {
        winter.windshield_frost = (winter.windshield_frost - dt * 0.08).max(0.0);
    }

    // Wiper sweep animation phase
    if winter.wipers_on {
        winter.wiper_phase = (winter.wiper_phase + dt * 4.2) % TAU;
    } else {
        // Gently park wipers at 0
        if winter.wiper_phase > 0.04 && winter.wiper_phase < TAU - 0.04 {
            winter.wiper_phase = (winter.wiper_phase + dt * 3.8).min(TAU);
            if winter.wiper_phase >= TAU - 0.05 {
                winter.wiper_phase = 0.0;
            }
        } else {
            winter.wiper_phase = 0.0;
        }
    }

    // Player survival (gentle & cozy, never frustrating)
    let local_temp = if *mode.get() == GameMode::Driving {
        winter.cabin_temp_c
    } else {
        winter.garage_temp_c
    };
    if local_temp < 2.0 {
        winter.player_warmth = (winter.player_warmth - dt * 0.35).max(15.0);
    } else {
        winter.player_warmth = (winter.player_warmth + dt * 0.65).min(100.0);
    }
    winter.player_energy = (winter.player_energy - dt * 0.05).max(20.0);

    // Winter delivery circuit checkpoints (only active in Driving mode)
    if *mode.get() == GameMode::Driving {
        winter.lap_timer += dt;
        let tgt = CHECKPOINTS[winter.active_checkpoint];
        if Vec2::new(drv.position.x - tgt.x, drv.position.z - tgt.z).length() < 9.5 {
            winter.active_checkpoint += 1;
            if winter.active_checkpoint >= CHECKPOINTS.len() {
                winter.active_checkpoint = 0;
                winter.laps_completed += 1;
                winter.money_uah += 650;
                let lap = winter.lap_timer;
                winter.best_lap_s = Some(winter.best_lap_s.map_or(lap, |b| b.min(lap)));
                winter.lap_timer = 0.0;
                mech.notify(format!(
                    "Доставку виконано! +650 грн (Коло: {:.1} с)",
                    lap
                ));
            }
        }
    }
    for (cp, mut vis) in &mut beacon_q {
        *vis = if *mode.get() == GameMode::Driving && cp.0 == winter.active_checkpoint {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

pub fn animate_snow_and_exhaust(
    time: Res<Time>,
    pt: Res<PowertrainState>,
    winter: Res<WinterWorldState>,
    car_q: Query<&Transform, (With<GolfCarRoot>, Without<SnowflakeParticle>, Without<ExhaustVaporPuff>, Without<MainCamera>)>,
    cam_q: Query<&Transform, (With<MainCamera>, Without<SnowflakeParticle>, Without<ExhaustVaporPuff>, Without<GolfCarRoot>)>,
    mut snow_q: Query<(&SnowflakeParticle, &mut Transform, &mut Visibility), (Without<ExhaustVaporPuff>, Without<GolfCarRoot>, Without<MainCamera>)>,
    mut puff_q: Query<(&mut ExhaustVaporPuff, &mut Transform, &mut Visibility), (Without<SnowflakeParticle>, Without<GolfCarRoot>, Without<MainCamera>)>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    let cam_pos = cam_q.single().map(|c| c.translation).unwrap_or(Vec3::ZERO);

    // Falling 3D snow wrapped around camera, never clipping inside heated workshop interior
    for (sf, mut tf, mut vis) in &mut snow_q {
        tf.translation.y -= sf.speed * dt;
        tf.translation.x += (t * 0.9 + sf.seed).sin() * 0.65 * dt;
        tf.translation.z += 0.45 * dt;

        if tf.translation.y < 0.05 {
            tf.translation.y = 11.5;
            tf.translation.x = cam_pos.x + (sf.seed * 3.1 + t).sin() * 18.0;
            tf.translation.z = cam_pos.z + (sf.seed * 2.3 + t * 0.7).cos() * 18.0;
        }
        let dx = tf.translation.x - cam_pos.x;
        let dz = tf.translation.z - cam_pos.z;
        if dx.abs() > 22.0 {
            tf.translation.x = cam_pos.x - dx.signum() * 18.0;
        }
        if dz.abs() > 22.0 {
            tf.translation.z = cam_pos.z - dz.signum() * 18.0;
        }
        let inside_garage = tf.translation.x.abs() < 5.65 && tf.translation.z > -6.30 && tf.translation.z < 6.40;
        *vis = if inside_garage && !winter.garage_door_open {
            Visibility::Hidden
        } else if inside_garage && tf.translation.z > -5.5 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }

    // Cold-weather white exhaust vapor plume from left-rear twin tailpipe
    let car_tf = car_q.single().ok();
    let plume_scale = if pt.coolant_temp_c < 65.0 { 1.35 } else { 0.72 };
    for (mut puff, mut tf, mut vis) in &mut puff_q {
        let (true, Some(ctf)) = (pt.engine_running, car_tf) else {
            *vis = Visibility::Hidden;
            continue;
        };
        puff.age += dt;
        if puff.age >= puff.life {
            puff.age = 0.0;
            // Rear-left tailpipe in GolfCarRoot local coords (+Z is rear because -Z is forward)
            let tailpipe_world = ctf.translation + ctf.rotation * Vec3::new(-0.48, 0.16, 2.08);
            tf.translation = tailpipe_world;
        }
        let frac = puff.age / puff.life;
        let rear_push = ctf.rotation * Vec3::new(0.0, 0.0, 1.8 * dt);
        tf.translation += (puff.drift * dt) + rear_push;
        let s = (0.45 + frac * 2.2) * plume_scale;
        tf.scale = Vec3::splat(s);
        *vis = if frac < 0.92 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}
