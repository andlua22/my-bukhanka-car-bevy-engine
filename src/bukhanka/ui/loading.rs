//! The boot screen: the GLB modules are parsed off the main thread, and until then there is nothing
//! to see but an empty garage.

use bevy::picking::Pickable;
use bevy::prelude::*;

use super::theme::{ALERT, AMBER, BORDER, Fonts, MUTED, RADIUS, TEXT, Tr, header, panel, text, text_in};
use crate::bukhanka::assets::BukhankaRegistry;
use crate::bukhanka::i18n::{LocKey, Msg};
use crate::bukhanka::state::{AppState, PlayState};

#[derive(Component)]
struct LoadingFill;

#[derive(Component)]
struct LoadingStatus;

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Boot), spawn)
            .add_systems(OnEnter(PlayState::Loading), spawn_for_a_save)
            .add_systems(Update, show_progress);
    }
}

/// What covers the view while the world is not to be seen.
fn cover() -> impl Bundle {
    (
        Name::new("LoadingScreen"),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgb(0.035, 0.042, 0.038)),
        GlobalZIndex(100),
        Pickable::IGNORE,
    )
}

fn spawn_for_a_save(mut commands: Commands, fonts: Res<Fonts>) {
    commands.spawn((
        cover(),
        DespawnOnExit(PlayState::Loading),
        children![(
            panel(Node {
                width: px(520),
                padding: UiRect::all(px(24)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            }),
            children![header(&fonts, LocKey::GameTitle, 26.0), text(&fonts, LocKey::LoadingSave, 13.0, TEXT)],
        )],
    ));
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>) {
    commands.spawn((
        cover(),
        DespawnOnExit(AppState::Boot),
        children![(
            panel(Node {
                width: px(520),
                padding: UiRect::all(px(24)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            }),
            children![
                header(&fonts, LocKey::GameTitle, 26.0),
                text(&fonts, LocKey::GameSubtitle, 13.0, MUTED),
                (
                    Node { width: percent(100), height: px(8), border_radius: BorderRadius::all(px(RADIUS)), ..default() },
                    BackgroundColor(BORDER),
                    Pickable::IGNORE,
                    children![(
                        LoadingFill,
                        Node { width: percent(4), height: percent(100), border_radius: BorderRadius::all(px(RADIUS)), ..default() },
                        BackgroundColor(AMBER),
                        Pickable::IGNORE,
                    )],
                ),
                (LoadingStatus, text_in(&fonts.mono, LocKey::Empty, 12.0, TEXT)),
                text(&fonts, LocKey::LoadingList, 11.0, MUTED),
            ],
        )],
    ));
}

/// Status line of the loading screen. A file that failed is named: without it the screen would wait
/// forever.
pub(crate) fn loading_status(registry: &BukhankaRegistry, pct: f32) -> Msg {
    if registry.vehicle_ready && registry.tools_ready {
        LocKey::LoadingReady.into()
    } else if !registry.failed_files.is_empty() {
        LocKey::LoadingFailed.with(registry.failed_files.join(", "))
    } else {
        LocKey::LoadingModules
            .with(registry.modules_loaded)
            .with(registry.parts_count)
            .with(format!("{pct:.0}"))
    }
}

fn show_progress(
    registry: Res<BukhankaRegistry>,
    mut fill: Query<&mut Node, With<LoadingFill>>,
    mut status: Query<(&mut Tr, &mut TextColor), With<LoadingStatus>>,
) {
    let Ok((mut line, mut color)) = status.single_mut() else { return };
    let modules = registry.modules_loaded.min(9) as f32;
    let parts = (registry.parts_count as f32 / 420.0).clamp(0.0, 1.0);
    let pct = if registry.vehicle_ready && registry.tools_ready {
        100.0
    } else {
        (modules / 9.0 * 70.0 + parts * 30.0).clamp(4.0, 96.0)
    };
    if let Ok(mut fill) = fill.single_mut() {
        let width = percent(pct);
        if fill.width != width {
            fill.width = width;
        }
    }
    line.set_if_neq(Tr(loading_status(&registry, pct)));
    color.set_if_neq(TextColor(if registry.failed_files.is_empty() { TEXT } else { ALERT }));
}
