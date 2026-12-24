//! Runs the real game, points the camera at places in the garage and yard under chosen weather,
//! and saves screenshots.
//!
//! `cargo run --example qa_world -- OUT_DIR [NAME_PREFIX ...]`
//!
//! The look saved by F9 is read from `looks/` under the current directory. Start the built program
//! elsewhere, with `BEVY_ASSET_ROOT` set to the repository, to see the game's own look.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use bevy_atmos::knobs;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::BukhankaRegistry;
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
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
    /// Degrees the camera turns each frame. It passes through the named view as the picture is
    /// taken, so a turning shot and a still one differ only by what the motion does.
    pan: f32,
    /// Runs the engine, for the exhaust smoke.
    engine: bool,
    /// Temporal anti-aliasing, to tell what it does to rain and smoke.
    taa: bool,
    settle: u32,
}

const fn shot(name: &'static str, eye: Vec3, look: Vec3) -> Shot {
    Shot { name, eye, look, preset: WeatherPreset::Clear, hour: 13.0, fog: true, pan: 0.0, engine: false, taa: true, settle: SETTLE }
}

/// Rain takes some seconds to build up.
const RAIN: Shot =
    Shot { preset: WeatherPreset::Rain, settle: 600, ..shot("rain_still", Vec3::new(3.6, 2.0, 13.0), Vec3::new(0.0, 1.0, 5.0)) };
const SMOKE: Shot =
    Shot { engine: true, settle: 240, ..shot("smoke_still", Vec3::new(-3.2, 1.3, -4.4), Vec3::new(-0.6, 0.7, -2.4)) };

const SHOTS: &[Shot] = &[
    // Eye and look equal: the player's own camera, untouched.
    shot("player", Vec3::ZERO, Vec3::ZERO),
    // No weather preset: the game as it starts, saved look and all.
    shot("as_saved", Vec3::new(2.5, 3.0, 13.0), Vec3::new(0.0, 0.0, 24.0)),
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
    RAIN,
    Shot { name: "rain_turning", pan: 1.5, settle: SETTLE, ..RAIN },
    Shot { name: "rain_without_taa", taa: false, settle: SETTLE, ..RAIN },
    SMOKE,
    Shot { name: "smoke_turning", pan: 1.5, ..SMOKE },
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
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>().set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bukhanka world QA".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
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
    mut cam: Query<(Entity, &mut GlobalTransform), With<PlayerCamera>>,
    time: Res<Time<Real>>,
    mut sim: ResMut<EngineSimState>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok((camera, mut view)) = cam.single_mut() else { return };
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
    if qa.frame == 1 && !s.taa {
        commands.entity(camera).remove::<TemporalAntiAliasing>();
    } else if qa.frame == 1 {
        commands.entity(camera).insert_if_new(TemporalAntiAliasing::default());
    }
    held.0 = None;
    if s.engine {
        (sim.ignition_on, sim.running) = (true, true);
    }
    if !own_view {
        let turn = Quat::from_rotation_y((s.pan * (qa.frame as f32 - s.settle as f32)).to_radians());
        *view = Transform::from_translation(s.eye).looking_at(s.eye + turn * (s.look - s.eye), Vec3::Y).into();
        held.0 = Some(*view);
    }
    if qa.frame == 1 && !own_view && s.name != "as_saved" {
        atmos.fog_enabled = s.fog;
        atmos.hour = s.hour;
        apply_weather_preset(&mut atmos, s.preset);
        atmos.hour = s.hour;
        if s.preset == WeatherPreset::Rain {
            // A saved look may hide the streaks (rain.opacity = 0), and they are what is looked at.
            knobs::set("rain.opacity", Some(0.35));
        }
    }
    // The first frame taken from a moved camera comes out without most of the lamp light (the
    // player's own view does not), so it is thrown away.
    if qa.frame == s.settle && !qa.primed {
        (qa.primed, qa.frame) = (true, 0);
        return;
    }
    if qa.frame == s.settle {
        println!("QA shot {} (engine running: {}, {:.0} rpm)", s.name, sim.running, sim.rpm);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}/{}.png", qa.dir, s.name)));
        (qa.step, qa.frame) = (qa.step + 1, 0);
    }
}
