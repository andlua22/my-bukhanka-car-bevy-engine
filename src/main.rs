use bevy::prelude::*;
use bevy::window::WindowResolution;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::panic_log;

fn main() {
    // Before anything that can fail to start.
    panic_log::install(panic_log::usual_dir());
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "UAZ-452 Bukhanka — Mechanic & 4x4 Simulator".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .run();
}
