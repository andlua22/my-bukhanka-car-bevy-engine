//! Runs the real game, holds the axles and steering in chosen poses and saves screenshots of the
//! running gear.
//!
//! `cargo run --example qa_gear -- OUT_DIR`

use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, DetachablePart};
use my_golf_4_car::bukhanka::axle_visuals::animate_running_gear;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::player::PlayerCamera;
use my_golf_4_car::bukhanka::suspension_physics::SuspensionState;

#[derive(Clone, Copy)]
struct Shot {
    name: &'static str,
    eye: Vec3,
    look: Vec3,
    /// Hub heights `[FL, FR, RL, RR]`; the resting height is 0.374.
    hubs: [f32; 4],
    steer: f32,
    /// Hides wheels and body, to see the linkage.
    bare: bool,
}

const REST: [f32; 4] = [0.374; 4];
const TWIST: [f32; 4] = [0.47, 0.29, 0.29, 0.47];
const FRONT: (Vec3, Vec3) = (Vec3::new(0.7, 0.75, 2.55), Vec3::new(0.0, 0.42, 1.15));
const SIDE: (Vec3, Vec3) = (Vec3::new(2.0, 0.7, 1.15), Vec3::new(0.3, 0.45, 1.1));
/// From inside the pit, looking up.
const UNDER: (Vec3, Vec3) = (Vec3::new(0.05, -0.85, 1.6), Vec3::new(0.0, 0.45, 0.6));
const REAR: (Vec3, Vec3) = (Vec3::new(1.0, 0.8, -2.6), Vec3::new(0.0, 0.45, -1.15));

const fn shot(name: &'static str, view: (Vec3, Vec3), hubs: [f32; 4], steer: f32, bare: bool) -> Shot {
    Shot { name, eye: view.0, look: view.1, hubs, steer, bare }
}

const SHOTS: &[Shot] = &[
    shot("gear_front_rest", FRONT, REST, 0.0, true),
    shot("gear_front_twist_left_lock", FRONT, TWIST, 0.5, true),
    shot("gear_front_twist_right_lock", FRONT, TWIST, -0.5, true),
    shot("gear_side_rest", SIDE, REST, 0.0, true),
    shot("gear_side_up", SIDE, [0.46; 4], 0.0, true),
    shot("gear_side_droop", SIDE, [0.26; 4], 0.0, true),
    shot("gear_rear_twist", REAR, TWIST, 0.0, true),
    shot("gear_under_rest", UNDER, REST, 0.0, true),
    shot("gear_under_droop_left_lock", UNDER, [0.26; 4], 0.5, true),
    shot("gear_wheels_twist", FRONT, TWIST, 0.4, false),
];

#[derive(Resource)]
struct Qa {
    dir: String,
    step: usize,
    frame: u32,
}

#[derive(Resource, Default)]
struct View(Option<GlobalTransform>);

fn main() {
    let dir = std::env::args().nth(1).expect("output directory");
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>().set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bukhanka running gear QA".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Qa { dir, step: 0, frame: 0 })
        .init_resource::<View>()
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        .add_systems(RunFixedMainLoop, hold_view.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop))
        .add_systems(PostUpdate, pose.before(animate_running_gear))
        .add_systems(PostUpdate, drive.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .run();
}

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

fn pose(qa: Res<Qa>, mut susp: ResMut<SuspensionState>, mut sim: ResMut<EngineSimState>) {
    let Some(s) = SHOTS.get(qa.step) else { return };
    for (wheel, hub) in susp.wheels.iter_mut().zip(s.hubs) {
        wheel.hub_local_y = hub;
    }
    sim.steer_angle = s.steer;
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut qa: ResMut<Qa>,
    mut commands: Commands,
    mut held: ResMut<View>,
    registry: Res<BukhankaRegistry>,
    time: Res<Time<Real>>,
    mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>,
    mut visibility: Query<&mut Visibility, With<DetachablePart>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(mut view) = cam.single_mut() else { return };
    // Atmos makes its cloud noise for about 12 s after start.
    if !registry.vehicle_ready || time.elapsed_secs() < 22.0 {
        return;
    }
    qa.frame += 1;
    let Some(s) = SHOTS.get(qa.step).copied() else {
        if qa.frame > 60 {
            exit.write(AppExit::Success);
        }
        return;
    };
    *view = Transform::from_translation(s.eye).looking_at(s.look, Vec3::Y).into();
    held.0 = Some(*view);
    for (name, &ent) in &registry.parts_by_name {
        let shown = ["Part_Frame_Ladder", "Part_Susp_", "Part_Axle_", "Part_Drive_FrontDriveshaft", "Part_Drive_RearDriveshaft", "Part_Drive_TransferCase"];
        let hidden = s.bare && !shown.iter().any(|p| name.starts_with(p));
        if let Ok(mut v) = visibility.get_mut(ent) {
            v.set_if_neq(if hidden { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    if qa.frame == 90 {
        println!("QA shot {}", s.name);
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{}.png", qa.dir, s.name)));
        (qa.step, qa.frame) = (qa.step + 1, 0);
    }
}
