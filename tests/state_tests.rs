//! The states without a window: what a key held down does to the overlay, and whose the pointer is
//! while the game loads.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use my_golf_4_car::bukhanka::assets::BukhankaRegistry;
use my_golf_4_car::bukhanka::player::LookCaptureState;
use my_golf_4_car::bukhanka::state::{AppState, AppStatePlugin, OverlayAsked, PlayState};

fn game() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, AppStatePlugin))
        .init_resource::<BukhankaRegistry>()
        .init_resource::<LookCaptureState>();
    app.update();
    app
}

/// One frame with the key going down or up; `repeat` as the desktop says it of a key held.
fn send(app: &mut App, key_code: KeyCode, state: ButtonState, repeat: bool) {
    let logical_key = match key_code {
        KeyCode::Tab => Key::Tab,
        _ => Key::Escape,
    };
    let window = Entity::PLACEHOLDER;
    app.world_mut().write_message(KeyboardInput { key_code, logical_key, state, text: None, repeat, window });
    app.update();
}

fn playing(app: &App) -> PlayState {
    *app.world().resource::<State<PlayState>>().get()
}

#[test]
fn a_key_held_down_opens_or_shuts_the_overlay_once() {
    for (key, asked) in [(KeyCode::Tab, OverlayAsked::LastTab), (KeyCode::Escape, OverlayAsked::Settings)] {
        let mut app = game();
        app.world_mut().resource_mut::<NextState<AppState>>().set(AppState::InGame);
        app.update();
        assert_eq!(playing(&app), PlayState::Running);
        for (then, was) in [(PlayState::Overlay, PlayState::Running), (PlayState::Running, PlayState::Overlay)] {
            assert_eq!(playing(&app), was);
            send(&mut app, key, ButtonState::Pressed, false);
            for held in 0..8 {
                send(&mut app, key, ButtonState::Pressed, true);
                assert_eq!(playing(&app), then, "{key:?}, repeat {held}");
            }
            send(&mut app, key, ButtonState::Released, false);
            assert_eq!(playing(&app), then);
        }
        assert_eq!(*app.world().resource::<OverlayAsked>(), asked);
    }
}

#[test]
fn the_pointer_is_free_while_loading() {
    let app = game();
    assert_eq!(*app.world().resource::<State<AppState>>().get(), AppState::Boot);
    let look = app.world().resource::<LookCaptureState>();
    assert!(!look.captured && look.menu_open);
}
