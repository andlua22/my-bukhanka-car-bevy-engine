//! The pages of the overlay, and the pieces they are made of.

mod backpack;
mod diagnostics;
mod manual;
pub mod map;

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use bevy::ui_widgets::{ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb};

use super::overlay::{FillPage, Page, Tab};
use super::settings_panel;
use super::theme::{BORDER, CARD, Fonts, GAP, MUTED, RADIUS, bold, header, text};
use crate::bukhanka::i18n::Msg;

pub struct TabsPlugin;

impl Plugin for TabsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            diagnostics::DiagnosticsPlugin,
            backpack::BackpackPlugin,
            map::MapPlugin,
            manual::ManualPlugin,
        ))
        .add_systems(Update, fill_settings.in_set(FillPage))
            .add_systems(PostUpdate, hide_idle_bars.after(UiSystems::Layout));
    }
}

fn fill_settings(mut commands: Commands, pages: Query<(Entity, &Page), Added<Page>>) {
    for (page, &Page(tab)) in &pages {
        if tab == Tab::Settings {
            commands.entity(page).with_child(settings_panel::panel());
        }
    }
}

/// A plate with its title; what is in it goes under the title.
pub(super) fn card<'a>(
    parent: &'a mut ChildSpawnerCommands,
    fonts: &Fonts,
    title: impl Into<Msg>,
    mut node: Node,
) -> EntityCommands<'a> {
    node.flex_direction = FlexDirection::Column;
    node.padding = UiRect::all(px(GAP));
    node.row_gap = px(5);
    node.border = UiRect::all(px(1));
    node.border_radius = BorderRadius::all(px(RADIUS));
    let mut card = parent.spawn((node, BackgroundColor(CARD.with_alpha(0.55)), BorderColor::all(BORDER), Pickable::IGNORE));
    card.with_child(header(fonts, title, 13.0));
    card
}

/// A stack of cards or of lines.
fn column(width: Val) -> impl Bundle {
    (
        Node { width, flex_direction: FlexDirection::Column, row_gap: px(GAP), min_width: px(0), ..default() },
        Pickable::IGNORE,
    )
}

/// A list that takes the height it is given and scrolls what does not fit: by the wheel, by the bar
/// beside it, and by up and down from the tab buttons (`overlay`). Returns the list itself.
pub(super) fn scrolling(parent: &mut ChildSpawnerCommands, fill: impl FnOnce(&mut ChildSpawnerCommands)) -> Entity {
    let frame = Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), column_gap: px(4), ..default() };
    let mut made = Entity::PLACEHOLDER;
    parent.spawn((frame, Pickable::IGNORE)).with_children(|frame| {
        let list = Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_width: px(0),
            row_gap: px(GAP),
            overflow: Overflow::scroll_y(),
            ..default()
        };
        // Neither this nor the bar is ignored by the pointer: the wheel is turned over the one and
        // the other is dragged.
        let list = frame.spawn((list, ScrollArea)).with_children(fill).id();
        frame.spawn((
            Node { width: px(6), flex_shrink: 0.0, ..default() },
            Scrollbar::new(list, ControlOrientation::Vertical, 24.0),
            BackgroundColor(CARD),
            Visibility::Hidden,
            children![(ScrollbarThumb::default(), BackgroundColor(MUTED))],
        ));
        made = list;
    });
    made
}

/// A bar is there only where there is something to scroll to.
fn hide_idle_bars(mut bars: Query<(&Scrollbar, &mut Visibility)>, lists: Query<&ComputedNode>) {
    for (bar, mut seen) in &mut bars {
        let Ok(list) = lists.get(bar.target) else { continue };
        let want = if list.content_size().y > list.size().y + 1.0 { Visibility::Inherited } else { Visibility::Hidden };
        seen.set_if_neq(want);
    }
}

/// A name on the left and what it reads on the right.
fn row(fonts: &Fonts, label: impl Into<Msg>, value: impl Into<Msg>, color: Color) -> impl Bundle {
    (
        Node { justify_content: JustifyContent::SpaceBetween, column_gap: px(GAP), ..default() },
        Pickable::IGNORE,
        children![
            (text(fonts, label, 12.0, MUTED), Node { flex_shrink: 1.0, ..default() }),
            (bold(fonts, value, 12.0, color), Node { flex_shrink: 0.0, ..default() }),
        ],
    )
}

/// How full something is, 0..1.
fn bar(share: f32, color: Color) -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: px(8),
            flex_shrink: 0.0,
            border: UiRect::all(px(1)),
            ..default()
        },
        BorderColor::all(BORDER),
        Pickable::IGNORE,
        children![(
            Node { width: percent(share.clamp(0.0, 1.0) * 100.0), height: percent(100), ..default() },
            BackgroundColor(color),
            Pickable::IGNORE,
        )],
    )
}
