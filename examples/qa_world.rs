//! Runs the real game, points the camera at places in the garage and yard under chosen weather,
//! and saves screenshots.
//!
//! `cargo run --example qa_world -- OUT_DIR [NAME_PREFIX ...]`

use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::BukhankaRegistry;
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use my_golf_4_car::bukhanka::player::PlayerCamera;

/// A view in world coordinates.
#[derive(Clone, Copy)]
struct Shot {
    name: &'static str,
    eye: Vec3,
    look: Vec3,
    preset: WeatherPreset,
    hour: f32,
    fog: bool,
}

const fn shot(name: &'static str, eye: Vec3, look: Vec3) -> Shot {
    Shot { name, eye, look, preset: WeatherPreset::Clear, hour: 13.0, fog: true }
}

const SHOTS: &[Shot] = &[
    // Eye and look equal: the player's own camera, untouched.
    shot("player", Vec3::ZERO, Vec3::ZERO),
    shot("floor_pit_edge", Vec3::new(2.6, 1.9, 2.2), Vec3::new(0.2, 0.0, -0.6)),
    shot("floor_left", Vec3::new(-2.9, 2.3, 2.9), Vec3::new(-0.9, 0.0, 0.0)),
    shot("floor_apron", Vec3::new(2.4, 2.2, 11.5), Vec3::new(-0.3, 0.0, 7.4)),
    shot("van_side", Vec3::new(4.3, 1.5, 0.6), Vec3::new(0.0, 1.0, 0.0)),
    shot("van_front", Vec3::new(2.0, 1.7, 5.0), Vec3::new(0.0, 0.9, 1.0)),
    shot("van_far", Vec3::new(3.6, 2.4, 14.0), Vec3::new(0.0, 0.8, 0.0)),
    shot("graze_brick", Vec3::new(-4.55, 1.5, -2.2), Vec3::new(-4.9, 1.35, 1.0)),
    shot("graze_floor", Vec3::new(2.0, 0.45, 3.6), Vec3::new(3.0, 0.0, -1.0)),
    shot("yard_road", Vec3::new(2.5, 3.0, 13.0), Vec3::new(0.0, 0.0, 24.0)),
    Shot { fog: false, ..shot("yard_road_fog_off", Vec3::new(2.5, 3.0, 13.0), Vec3::new(0.0, 0.0, 24.0)) },
    Shot { preset: WeatherPreset::FoggyMorning, hour: 6.4, ..shot("yard_foggy", Vec3::new(2.5, 3.0, 13.0), Vec3::new(0.0, 0.0, 24.0)) },
    Shot { preset: WeatherPreset::FoggyMorning, hour: 6.4, fog: false, ..shot("yard_foggy_fog_off", Vec3::new(2.5, 3.0, 13.0), Vec3::new(0.0, 0.0, 24.0)) },
];

/// Frames after the weather and the view change before the picture is taken.
const SETTLE: u32 = 90;
/// Seconds before the first view: atmos makes its cloud noise for about 12 s, and until then the sky
/// lights nothing.
const WARMUP_S: f32 = 22.0;

#[derive(Resource)]
struct Qa {
    dir: String,
    shots: Vec<Shot>,
    step: usize,
    frame: u32,
    primed: bool,
}

#[derive(Resource, Default)]
struct View(Option<GlobalTransform>);

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("output directory");
    let wanted: Vec<String> = args.collect();
    // Named views are taken in the order they are asked for.
    let shots = if wanted.is_empty() {
        SHOTS.to_vec()
    } else {
        wanted.iter().flat_map(|w| SHOTS.iter().filter(move |s| s.name.starts_with(w.as_str())).copied()).collect()
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bukhanka world QA".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(Qa { dir, shots, step: 0, frame: 0, primed: false })
        .init_resource::<View>()
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        .add_systems(RunFixedMainLoop, hold_view.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop))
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

fn drive(
    mut qa: ResMut<Qa>,
    mut commands: Commands,
    mut held: ResMut<View>,
    registry: Res<BukhankaRegistry>,
    mut atmos: ResMut<AtmosControlState>,
    mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(mut view) = cam.single_mut() else { return };
    if !registry.vehicle_ready || time.elapsed_secs() < WARMUP_S {
        return;
    }
    qa.frame += 1;
    let Some(s) = qa.shots.get(qa.step).copied() else {
        if qa.frame > 60 {
            exit.write(AppExit::Success);
        }
        return;
    };
    let own_view = s.eye == s.look;
    held.0 = None;
    if !own_view {
        *view = Transform::from_translation(s.eye).looking_at(s.look, Vec3::Y).into();
        held.0 = Some(*view);
    }
    if qa.frame == 1 && !own_view {
        atmos.fog_enabled = s.fog;
        atmos.hour = s.hour;
        apply_weather_preset(&mut atmos, s.preset);
        atmos.hour = s.hour;
    }
    // The first frame taken from a moved camera comes out without most of the lamp light (the
    // player's own view does not), so it is thrown away.
    if qa.frame == SETTLE && !qa.primed {
        (qa.primed, qa.frame) = (true, 0);
        return;
    }
    if qa.frame == SETTLE {
        println!("QA shot {}", s.name);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}/{}.png", qa.dir, s.name)));
        (qa.step, qa.frame) = (qa.step + 1, 0);
    }
}
