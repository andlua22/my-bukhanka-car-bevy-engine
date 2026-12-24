pub mod controls;
pub mod credits;
pub mod hud;
mod icons;
mod loading;
pub mod main_menu;
pub mod overlay;
pub mod settings_panel;
pub mod tabs;
pub mod theme;

#[cfg(test)]
pub(crate) use loading::loading_status;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::i18n::{Loc, LocKey};

/// The game's own screens, in native `bevy_ui`.
pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            theme::ThemePlugin,
            loading::LoadingPlugin,
            main_menu::MainMenuPlugin,
            settings_panel::SettingsPanelPlugin,
            hud::HudPlugin,
            overlay::OverlayPlugin,
            tabs::TabsPlugin,
            controls::ControlsPlugin,
            credits::CreditsPlugin,
        ))
        .add_systems(Update, translate_window_title);
    }
}

fn translate_window_title(loc: Res<Loc>, mut window: Query<&mut Window, With<PrimaryWindow>>) {
    if loc.is_changed()
        && let Ok(mut window) = window.single_mut()
    {
        window.title = loc.text(LocKey::WindowTitle).to_owned();
    }
}
