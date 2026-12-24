//! The tabs over a stopped world: the frame, its row of tab buttons and the page under them, which
//! the tab's own system fills.

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::{AutoFocus, InputFocus, InputFocusVisible};
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ScrollArea};

use super::theme::{Chosen, Fonts, GAP, button, editor_has_the_pad, panel};
use crate::bukhanka::i18n::LocKey;
use crate::bukhanka::state::{OverlayAsked, PlayState};

/// How far one press of up or down scrolls.
const SCROLL_STEP_PX: f32 = 80.0;

/// The tab on show, or the one that was last.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Diagnostics,
    Backpack,
    Map,
    Manual,
    Settings,
}

impl Tab {
    pub const ALL: [Self; 5] = [Self::Diagnostics, Self::Backpack, Self::Map, Self::Manual, Self::Settings];

    pub fn key(self) -> LocKey {
        match self {
            Self::Diagnostics => LocKey::TabDiagnostics,
            Self::Backpack => LocKey::TabBackpack,
            Self::Map => LocKey::TabMap,
            Self::Manual => LocKey::TabManual,
            Self::Settings => LocKey::MenuSettings,
        }
    }
}

/// The room under the tab buttons.
#[derive(Component)]
struct Body;

/// One tab's contents. Each is made anew when its tab is turned to, and built from the game as it
/// stands then: the world does not move under it.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Page(pub Tab);

#[derive(Component, Debug, Clone, Copy)]
pub struct TabButton(pub Tab);

/// Where a new [`Page`] is filled.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FillPage;

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tab>()
            .init_resource::<OverlayAsked>()
            .add_systems(OnEnter(PlayState::Overlay), open)
            .add_systems(Update, (scroll_by_keys, turn_page.before(FillPage)).run_if(in_state(PlayState::Overlay)))
            .configure_sets(Update, FillPage.run_if(in_state(PlayState::Overlay)));
    }
}

fn open(
    mut commands: Commands,
    fonts: Res<Fonts>,
    asked: Res<OverlayAsked>,
    mut tab: ResMut<Tab>,
    mut ring: ResMut<InputFocusVisible>,
) {
    if *asked == OverlayAsked::Settings {
        tab.set_if_neq(Tab::Settings);
    }
    ring.0 = true;
    let shown = *tab;
    let root = commands
        .spawn((
            Name::new("Overlay"),
            DespawnOnExit(PlayState::Overlay),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            GlobalZIndex(10),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(root),
        panel(Node {
            width: percent(96),
            max_width: px(1240),
            height: percent(95),
            max_height: px(690),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(12),
            ..default()
        }),
        Children::spawn((
            SpawnWith({
                let fonts = fonts.clone();
                move |frame: &mut ChildSpawner| {
                    let row = Node { column_gap: px(GAP), align_items: AlignItems::Center, ..default() };
                    frame.spawn((row, Pickable::IGNORE)).with_children(|row| {
                        for tab in Tab::ALL {
                            let mut made = row.spawn((button(&fonts, tab.key()), TabButton(tab), Chosen(tab == shown)));
                            made.observe(move |_: On<Activate>, mut now: ResMut<Tab>| {
                                now.set_if_neq(tab);
                            });
                            if tab == shown {
                                made.insert(AutoFocus);
                            }
                        }
                        row.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
                        // The way back for the pointer.
                        row.spawn(button(&fonts, LocKey::TabClose)).observe(
                            |_: On<Activate>, mut next: ResMut<NextState<PlayState>>| next.set(PlayState::Running),
                        );
                    });
                }
            }),
            Spawn((
                Body,
                Node {
                    flex_grow: 1.0,
                    min_height: px(0),
                    overflow: Overflow::clip(),
                    // Rounding can put a card's edge a pixel past the body's own.
                    overflow_clip_margin: OverflowClipMargin::padding_box().with_margin(1.0),
                    ..default()
                },
                Pickable::IGNORE,
            )),
        )),
    ));
}

fn turn_page(
    mut commands: Commands,
    tab: Res<Tab>,
    body: Query<(Entity, Ref<Body>)>,
    mut buttons: Query<(&TabButton, &mut Chosen)>,
) {
    let Ok((body, added)) = body.single() else { return };
    if !(tab.is_changed() || added.is_added()) {
        return;
    }
    commands.entity(body).despawn_related::<Children>().with_child((
        Page(*tab),
        Node { width: percent(100), height: percent(100), column_gap: px(10), ..default() },
        Pickable::IGNORE,
    ));
    for (button, mut chosen) in &mut buttons {
        chosen.set_if_neq(Chosen(button.0 == *tab));
    }
}

/// The wheel has no key of its own: with the focus on a tab button, where up and down lead nowhere
/// on a page without widgets, they scroll the page's lists. So does the d-pad.
fn scroll_by_keys(
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    focus: Res<InputFocus>,
    buttons: Query<(), With<TabButton>>,
    mut lists: Query<(&ComputedNode, &mut ScrollPosition), With<ScrollArea>>,
    mut editor: Local<bool>,
) {
    if editor_has_the_pad(&mut editor) {
        keys.clear();
        return;
    }
    let mut steps = 0.0;
    for key in keys.read().filter(|k| k.state == ButtonState::Pressed) {
        match key.key_code {
            KeyCode::ArrowDown => steps += 1.0,
            KeyCode::ArrowUp => steps -= 1.0,
            _ => {}
        }
    }
    // With Select held the d-pad is the editor's chord, as in `theme::navigate`.
    for pad in pads.iter().filter(|p| !p.pressed(GamepadButton::Select)) {
        steps += f32::from(i8::from(pad.just_pressed(GamepadButton::DPadDown)));
        steps -= f32::from(i8::from(pad.just_pressed(GamepadButton::DPadUp)));
    }
    if steps == 0.0 || !focus.get().is_some_and(|e| buttons.contains(e)) {
        return;
    }
    for (node, mut at) in &mut lists {
        let max = ((node.content_size().y - node.size().y) * node.inverse_scale_factor).max(0.0);
        at.y = (at.y + steps * SCROLL_STEP_PX).clamp(0.0, max);
    }
}
