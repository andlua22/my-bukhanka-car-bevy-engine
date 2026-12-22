//! Runs the real game, points the player's camera at the van, opens the doors, runs the wipers,
//! saves screenshots and prints what the crosshair reports on every door handle.
//!
//! `cargo run --example qa_shots -- OUT_DIR`

use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, HingeKind, HingePart};
use my_golf_4_car::bukhanka::cab_controls::{CabControlsState, IgnitionPos, WiperMode};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::inventory::InteractionTarget;
use my_golf_4_car::bukhanka::player::PlayerCamera;

/// Vehicle-space Bevy point from Blender axes (front -Y, up +Z), as used in the .blend and the plan.
const fn b(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, -y)
}

struct Shot {
    name: &'static str,
    eye: Vec3,
    look: Vec3,
    doors: bool,
    wipers: bool,
    lights: bool,
}

const fn shot(name: &'static str, eye: Vec3, look: Vec3) -> Shot {
    Shot { name, eye, look, doors: false, wipers: false, lights: false }
}

const SHOTS: &[Shot] = &[
    shot("01_front_q", b(1.7, -4.3, 1.6), b(0.0, -0.4, 1.0)),
    shot("02_rear_q", b(-3.4, 4.2, 1.8), b(0.0, 0.3, 1.0)),
    shot("03_nose", b(0.7, -3.9, 1.35), b(0.0, -1.9, 1.05)),
    shot("04_driver_eye", b(0.615, -1.05, 1.62), b(0.40, -2.2, 1.30)),
    Shot { lights: true, ..shot("05_lights", b(2.0, -4.6, 1.3), b(0.0, -1.9, 0.95)) },
    Shot { wipers: true, ..shot("06_wipers", b(0.6, -3.6, 1.75), b(0.0, -1.8, 1.55)) },
    Shot { doors: true, ..shot("07_doors_left", b(-4.2, -2.6, 1.8), b(0.0, 0.0, 0.95)) },
    Shot { doors: true, ..shot("08_doors_rear", b(2.6, 4.6, 1.8), b(0.0, 0.6, 0.95)) },
];

const HANDLES: &[(&str, Vec3)] = &[
    ("Anchor_DoorHandle_FL", b(-1.0, -0.25, 0.10)),
    ("Anchor_DoorHandle_FR", b(1.0, -0.25, 0.10)),
    ("Anchor_DoorHandle_CargoR", b(-1.0, 0.25, 0.10)),
    ("Anchor_DoorHandle_RearL", b(0.0, 1.0, 0.10)),
    ("Anchor_DoorHandle_RearR", b(0.0, 1.0, 0.10)),
];

const SETTLE: u32 = 150;

#[derive(Resource)]
struct Qa {
    dir: String,
    step: usize,
    frame: u32,
    /// Frames to wait for the loading screen to fade.
    warmup: u32,
}

fn main() {
    let dir = std::env::args().nth(1).expect("output directory");
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bukhanka QA".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(Qa { dir, step: 0, frame: 0, warmup: 400 })
        .init_resource::<View>()
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        // The physics step recomputes the camera from the player, and the crosshair ray reads it in Update.
        .add_systems(RunFixedMainLoop, hold_view.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop))
        .add_systems(PostUpdate, drive.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .run();
}

/// Pose set for the current frame.
#[derive(Resource, Default)]
struct View(Option<GlobalTransform>);

fn hold_view(view: Res<View>, mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>) {
    if let (Some(v), Ok(mut g)) = (view.0, cam.single_mut()) {
        *g = v;
    }
}

/// Keys and clicks meant for other windows must not reach the game.
fn ignore_input(mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>) {
    keys.reset_all();
    mouse.reset_all();
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut qa: ResMut<Qa>,
    mut commands: Commands,
    mut held: ResMut<View>,
    registry: Res<BukhankaRegistry>,
    target: Res<InteractionTarget>,
    mut cab: ResMut<CabControlsState>,
    mut sim: ResMut<EngineSimState>,
    mut hinges: Query<&mut HingePart>,
    mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>,
    globals: Query<&GlobalTransform, Without<PlayerCamera>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(van) = registry.root.and_then(|r| globals.get(r).ok()).copied() else { return };
    if !registry.vehicle_ready {
        return;
    }
    let Ok(mut view) = cam.single_mut() else { return };
    // The game has already placed the camera for this frame; this replaces the final pose.
    let mut aim = |eye: Vec3, look: Vec3| {
        *view = Transform::from_translation(eye).looking_at(look, Vec3::Y).into();
        held.0 = Some(*view);
    };
    qa.frame += 1;
    if qa.warmup > 0 {
        qa.warmup -= 1;
        qa.frame = 0;
        return;
    }
    if let Some(s) = SHOTS.get(qa.step) {
        aim(van.transform_point(s.eye), van.transform_point(s.look));
        for mut h in &mut hinges {
            if !matches!(h.kind, HingeKind::EngineDoghouse | HingeKind::GloveboxLid) {
                h.is_open = s.doors;
            }
        }
        sim.headlights_on = s.lights;
        if s.wipers {
            (cab.ignition_pos, cab.wiper_mode) = (IgnitionPos::Acc, WiperMode::Slow);
        } else {
            (cab.ignition_pos, cab.wiper_mode) = (IgnitionPos::Off, WiperMode::Off);
        }
        let ready = qa.frame > SETTLE && (!s.wipers || cab.wiper_angle > 0.90);
        if ready {
            println!("QA shot {} wiper {:.2}", s.name, cab.wiper_angle);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(format!("{}/{}.png", qa.dir, s.name)));
            (qa.step, qa.frame) = (qa.step + 1, 0);
        }
        return;
    }
    for mut h in &mut hinges {
        h.is_open = false;
    }
    if let Some((name, off)) = HANDLES.get(qa.step - SHOTS.len()) {
        let Some(at) = registry.anchors_by_name.get(*name).and_then(|a| globals.get(a.entity).ok()) else {
            println!("QA handle {name}: ANCHOR MISSING");
            (qa.step, qa.frame) = (qa.step + 1, 0);
            return;
        };
        aim(at.translation() + van.rotation() * *off, at.translation());
        if qa.frame > SETTLE {
            println!("QA handle {name}: kind {:?} title {:?}", target.kind, target.title);
            (qa.step, qa.frame) = (qa.step + 1, 0);
        }
    } else if qa.frame > 60 {
        exit.write(AppExit::Success);
    }
}
