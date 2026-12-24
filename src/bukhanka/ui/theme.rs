//! The look of every screen, texts that follow the language, and the widgets the screens share.

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::directional_navigation::{AutoNavigationConfig, DirectionalNavigationPlugin};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{AutoFocus, FocusCause, InputFocus, InputFocusVisible};
use bevy::math::CompassOctant;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};
use bevy::ui::auto_directional_navigation::{AutoDirectionalNavigation, AutoDirectionalNavigator};
use bevy::ui::{Checked, InteractionDisabled, Pressed};
use bevy::ui_widgets::{
    Activate, Button, Checkbox, SetSliderValue, Slider, SliderRange, SliderStep, SliderThumb, SliderValue,
    SliderValueChange, ToggleChecked, TrackClick, checkbox_self_update, slider_self_update,
};

use crate::bukhanka::i18n::{Loc, Msg};

pub const BACKGROUND: Color = Color::srgba(0.078, 0.086, 0.059, 0.92);
pub const CARD: Color = Color::srgb(0.118, 0.129, 0.094);
pub const BORDER: Color = Color::srgb(0.227, 0.251, 0.188);
pub const AMBER: Color = Color::srgb(0.851, 0.643, 0.255);
pub const SAGE: Color = Color::srgb(0.561, 0.647, 0.455);
pub const ALERT: Color = Color::srgb(0.784, 0.271, 0.184);
pub const TEXT: Color = Color::srgb(0.902, 0.890, 0.839);
pub const MUTED: Color = Color::srgb(0.604, 0.612, 0.549);
const HOVER: Color = Color::srgb(0.165, 0.184, 0.133);
const PRESSED: Color = Color::srgb(0.243, 0.275, 0.180);
const SHINE: Color = Color::srgb(0.32, 0.35, 0.26);
const SHADE: Color = Color::srgb(0.04, 0.045, 0.03);

pub const RADIUS: f32 = 2.0;
pub const GAP: f32 = 8.0;

#[derive(Resource, Clone)]
pub struct Fonts {
    pub regular: Handle<Font>,
    pub bold: Handle<Font>,
    /// For numbers, which must not jump about.
    pub mono: Handle<Font>,
}

impl FromWorld for Fonts {
    fn from_world(world: &mut World) -> Self {
        let assets = world.resource::<AssetServer>();
        Self {
            regular: assets.load("fonts/NotoSans-Regular.ttf"),
            bold: assets.load("fonts/NotoSans-Bold.ttf"),
            mono: assets.load("fonts/NotoSansMono-Bold.ttf"),
        }
    }
}

/// A text that reads as its message does in the language on screen.
#[derive(Component, Debug, Clone, PartialEq, Default)]
#[require(Text)]
pub struct Tr(pub Msg);

/// A button that stands for the choice now in force.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Chosen(pub bool);

#[derive(Component)]
struct CheckMark;

/// Where the texts are written from their messages: what changes them goes before it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawTexts;

pub fn font(handle: &Handle<Font>, size: f32) -> TextFont {
    TextFont { font: FontSource::Handle(handle.clone()), font_size: FontSize::Px(size), ..default() }
}

pub fn text_in(handle: &Handle<Font>, msg: impl Into<Msg>, size: f32, color: Color) -> impl Bundle {
    (Tr(msg.into()), font(handle, size), TextColor(color), Pickable::IGNORE)
}

pub fn text(fonts: &Fonts, msg: impl Into<Msg>, size: f32, color: Color) -> impl Bundle {
    text_in(&fonts.regular, msg, size, color)
}

pub fn bold(fonts: &Fonts, msg: impl Into<Msg>, size: f32, color: Color) -> impl Bundle {
    text_in(&fonts.bold, msg, size, color)
}

/// A framed box; its node is the caller's, with the frame and the corners set on it.
pub fn panel(mut node: Node) -> impl Bundle {
    node.border = UiRect::all(px(1));
    node.border_radius = BorderRadius::all(px(RADIUS));
    (node, BackgroundColor(BACKGROUND), BorderColor::all(BORDER), Pickable::IGNORE)
}

/// A title stamped into a plate: lit from above, an amber edge to the left.
pub fn header(fonts: &Fonts, msg: impl Into<Msg>, size: f32) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(12), px(6)),
            border: UiRect { left: px(3), right: px(1), top: px(1), bottom: px(1) },
            border_radius: BorderRadius::all(px(RADIUS)),
            align_self: AlignSelf::Stretch,
            ..default()
        },
        BackgroundColor(CARD),
        BorderColor { left: AMBER, top: SHINE, right: BORDER, bottom: SHADE },
        Pickable::IGNORE,
        children![bold(fonts, msg, size, TEXT)],
    )
}

fn looks(padding: UiRect) -> impl Bundle {
    (
        Node {
            padding,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(RADIUS)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: px(GAP),
            ..default()
        },
        BackgroundColor(CARD),
        BorderColor::all(BORDER),
        Outline { width: px(2), offset: px(1), color: Color::NONE },
        Hovered::default(),
    )
}

/// What the keys and the d-pad can reach.
fn frame(padding: UiRect) -> impl Bundle {
    (looks(padding), TabIndex(0), AutoDirectionalNavigation::default())
}

const BUTTON_PADDING: (f32, f32) = (16.0, 8.0);

/// Observe `Activate` on the entity this spawns.
pub fn button(fonts: &Fonts, msg: impl Into<Msg>) -> impl Bundle {
    let (x, y) = BUTTON_PADDING;
    (Button, frame(UiRect::axes(px(x), px(y))), children![bold(fonts, msg, 14.0, TEXT)])
}

/// A button that fits a line of a list.
pub fn small_button(fonts: &Fonts, msg: impl Into<Msg>) -> impl Bundle {
    (Button, frame(UiRect::axes(px(8), px(2))), children![text(fonts, msg, 12.0, TEXT)])
}

/// A button that cannot be pressed: the focus passes it by.
pub fn disabled_button(fonts: &Fonts, msg: impl Into<Msg>) -> impl Bundle {
    let (x, y) = BUTTON_PADDING;
    (Button, InteractionDisabled, looks(UiRect::axes(px(x), px(y))), children![bold(fonts, msg, 14.0, MUTED)])
}

/// Observe `ValueChange<bool>` on the entity this spawns.
pub fn checkbox(fonts: &Fonts, msg: impl Into<Msg>) -> impl Bundle {
    (
        Checkbox,
        frame(UiRect::axes(px(10), px(6))),
        bevy::ui_widgets::observe(checkbox_self_update),
        children![
            (
                Node { width: px(14), height: px(14), border: UiRect::all(px(1)), padding: UiRect::all(px(2)), ..default() },
                BorderColor::all(MUTED),
                Pickable::IGNORE,
                children![(
                    CheckMark,
                    Node { width: percent(100), height: percent(100), ..default() },
                    BackgroundColor(Color::NONE),
                    Pickable::IGNORE,
                )],
            ),
            text(fonts, msg, 13.0, TEXT),
        ],
    )
}

/// Observe `ValueChange<f32>` on the entity this spawns.
pub fn slider(value: f32, min: f32, max: f32, step: f32) -> impl Bundle {
    (
        Slider { track_click: TrackClick::Snap, ..default() },
        SliderValue(value),
        SliderRange::new(min, max),
        SliderStep(step),
        // As wide as its row leaves it.
        Node { flex_grow: 1.0, min_width: px(60), height: px(18), align_items: AlignItems::Center, ..default() },
        Outline { width: px(2), offset: px(2), color: Color::NONE },
        Hovered::default(),
        TabIndex(0),
        AutoDirectionalNavigation::default(),
        bevy::ui_widgets::observe(slider_self_update),
        children![
            (
                Node { width: percent(100), height: px(4), ..default() },
                BackgroundColor(BORDER),
                Pickable::IGNORE,
            ),
            // The travel is the track less the thumb's own width.
            (
                Node { position_type: PositionType::Absolute, left: px(0), right: px(10), height: percent(100), ..default() },
                Pickable::IGNORE,
                children![(
                    SliderThumb,
                    Node { position_type: PositionType::Absolute, width: px(10), height: percent(100), ..default() },
                    BackgroundColor(AMBER),
                )],
            ),
        ],
    )
}

pub struct ThemePlugin;

impl Plugin for ThemePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(DirectionalNavigationPlugin)
            // Left and right stay in the row, up and down in the column: with no overlap asked for, right
            // from the last button of a row drops to whatever is below.
            .insert_resource(AutoNavigationConfig { min_alignment_factor: 0.05, ..default() })
            .init_resource::<Fonts>()
            .add_systems(Update, (navigate, style_buttons, style_checks, place_thumbs))
            .add_systems(PostUpdate, draw_texts.in_set(DrawTexts).before(bevy::ui::UiSystems::Content));
    }
}

fn draw_texts(loc: Res<Loc>, mut texts: Query<(Ref<Tr>, &mut Text)>) {
    for (tr, mut text) in &mut texts {
        if loc.is_changed() || tr.is_changed() || text.is_added() {
            let now = loc.format(&tr.0);
            if text.0 != now {
                text.0 = now;
            }
        }
    }
}

type Framed<'a> = (
    &'a Hovered,
    Has<Pressed>,
    Has<InteractionDisabled>,
    Option<&'a Chosen>,
    &'a mut BackgroundColor,
    &'a mut BorderColor,
    &'a mut Outline,
    Has<Slider>,
);

fn style_buttons(
    focus: Res<InputFocus>,
    visible: Res<InputFocusVisible>,
    mut released: RemovedComponents<Pressed>,
    mut enabled: RemovedComponents<InteractionDisabled>,
    changed: Query<Entity, Or<(Changed<Hovered>, Changed<Chosen>, Added<Pressed>, Added<InteractionDisabled>)>>,
    mut widgets: Query<Framed, Or<(With<Button>, With<Checkbox>, With<Slider>)>>,
    all: Query<Entity, Or<(With<Button>, With<Checkbox>, With<Slider>)>>,
) {
    let again: Vec<Entity> = if focus.is_changed() || visible.is_changed() {
        released.clear();
        enabled.clear();
        all.iter().collect()
    } else {
        changed.iter().chain(released.read()).chain(enabled.read()).collect()
    };
    for entity in again {
        let Ok((hovered, pressed, disabled, chosen, mut background, mut border, mut outline, slider)) =
            widgets.get_mut(entity)
        else {
            continue;
        };
        let chosen = chosen.is_some_and(|c| c.0);
        let fill = if disabled {
            CARD.with_alpha(0.45)
        } else if pressed {
            PRESSED
        } else if hovered.get() {
            HOVER
        } else {
            CARD
        };
        // A slider is its track and thumb: it has no box to fill, only the focus ring.
        if !slider {
            background.set_if_neq(BackgroundColor(fill));
            border.set_if_neq(BorderColor::all(if chosen { AMBER } else { BORDER }));
        }
        let ring = if visible.0 && focus.get() == Some(entity) { AMBER } else { Color::NONE };
        if outline.color != ring {
            outline.color = ring;
        }
    }
}

fn style_checks(
    mut released: RemovedComponents<Checked>,
    changed: Query<Entity, Or<(Added<Checked>, Added<Checkbox>)>>,
    boxes: Query<(Has<Checked>, &Children), With<Checkbox>>,
    children: Query<&Children>,
    mut marks: Query<&mut BackgroundColor, With<CheckMark>>,
) {
    for entity in changed.iter().chain(released.read()) {
        let Ok((checked, parts)) = boxes.get(entity) else { continue };
        for part in parts.iter().flat_map(|c| children.get(c).into_iter().flat_map(|c| c.iter())) {
            if let Ok(mut fill) = marks.get_mut(part) {
                fill.0 = if checked { AMBER } else { Color::NONE };
            }
        }
    }
}

fn place_thumbs(
    sliders: Query<(Entity, &SliderValue, &SliderRange), Changed<SliderValue>>,
    children: Query<&Children>,
    mut thumbs: Query<&mut Node, With<SliderThumb>>,
) {
    for (slider, value, range) in &sliders {
        for child in children.iter_descendants(slider) {
            if let Ok(mut node) = thumbs.get_mut(child) {
                node.left = percent(range.thumb_position(value.0) * 100.0);
            }
        }
    }
}

type Widget<'a> = (
    Entity,
    Has<Button>,
    Has<Checkbox>,
    Has<Slider>,
    Has<InteractionDisabled>,
    Has<AutoFocus>,
    &'a InheritedVisibility,
    &'a ComputedNode,
    &'a UiGlobalTransform,
);

/// The widget nearest in height of those wholly to the left or the right of `from`. The columns of a
/// panel need not have their rows level with one another, and the navigator asks for that.
fn aside(from: Entity, east: bool, widgets: &Query<Widget, With<AutoDirectionalNavigation>>) -> Option<Entity> {
    let at = |node: &ComputedNode, place: &UiGlobalTransform| (place.translation, node.size().x / 2.0);
    let (.., node, place) = widgets.get(from).ok()?;
    let (here, half) = at(node, place);
    widgets
        .iter()
        .filter(|w| w.6.get() && !w.4)
        .filter_map(|w| {
            let (there, wide) = at(w.7, w.8);
            let past = if east { there.x - wide >= here.x + half - 1.0 } else { there.x + wide <= here.x - half + 1.0 };
            past.then(|| (w.0, (there.y - here.y).abs(), (there.x - here.x).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(entity, ..)| entity)
}

/// Whether the F9 editor has the arrows and the pad: while it is open, and for the very press that
/// shuts it. `was` is the caller's memory of the frame before.
pub fn editor_has_the_pad(was: &mut bool) -> bool {
    let open = bevy_atmos::editor::open();
    std::mem::replace(was, open) || open
}

/// Arrows and the d-pad move the focus; a pad's lower button presses what has it. Enter and Space
/// are the widgets' own.
#[allow(clippy::too_many_arguments)]
fn navigate(
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    mut navigator: AutoDirectionalNavigator,
    mut visible: ResMut<InputFocusVisible>,
    widgets: Query<Widget, With<AutoDirectionalNavigation>>,
    mut commands: Commands,
    mut editor: Local<bool>,
) {
    if editor_has_the_pad(&mut editor) {
        keys.clear();
        return;
    }
    let mut steps = Vec::new();
    for key in keys.read() {
        if key.state != ButtonState::Pressed {
            continue;
        }
        match key.key_code {
            KeyCode::ArrowUp => steps.push(CompassOctant::North),
            KeyCode::ArrowDown => steps.push(CompassOctant::South),
            KeyCode::ArrowLeft => steps.push(CompassOctant::West),
            KeyCode::ArrowRight => steps.push(CompassOctant::East),
            _ => {}
        }
    }
    let mut press = false;
    // With Select held the d-pad is the editor's chord, not a step.
    for pad in pads.iter().filter(|p| !p.pressed(GamepadButton::Select)) {
        for (button, step) in [
            (GamepadButton::DPadUp, CompassOctant::North),
            (GamepadButton::DPadDown, CompassOctant::South),
            (GamepadButton::DPadLeft, CompassOctant::West),
            (GamepadButton::DPadRight, CompassOctant::East),
        ] {
            if pad.just_pressed(button) {
                steps.push(step);
            }
        }
        press |= pad.just_pressed(GamepadButton::South);
    }
    if widgets.is_empty() {
        return;
    }
    let held = navigator.input_focus().and_then(|e| widgets.get(e).ok()).filter(|w| w.6.get());
    for step in steps {
        visible.0 = true;
        match held {
            // A slider takes left and right itself; its widget hears the keys, not the pad.
            Some((slider, _, _, true, ..)) if matches!(step, CompassOctant::West | CompassOctant::East) => {
                if pads.iter().any(|p| p.just_pressed(GamepadButton::DPadLeft) || p.just_pressed(GamepadButton::DPadRight)) {
                    let by = if step == CompassOctant::East { 1.0 } else { -1.0 };
                    commands.trigger(SetSliderValue { entity: slider, change: SliderValueChange::RelativeStep(by) });
                }
            }
            Some((from, ..)) => {
                let sideways = matches!(step, CompassOctant::West | CompassOctant::East);
                if navigator.navigate(step).is_err()
                    && sideways
                    && let Some(to) = aside(from, step == CompassOctant::East, &widgets)
                {
                    navigator.manual_directional_navigation.focus.set(to, FocusCause::Navigated);
                }
            }
            // A click beside everything drops the focus: a widget on screen takes it again, the one
            // the screen opened with if it has one.
            None => {
                if let Some(first) = widgets.iter().filter(|w| w.6.get() && !w.4).max_by_key(|w| w.5) {
                    navigator.manual_directional_navigation.focus.set(first.0, FocusCause::Navigated);
                }
            }
        }
    }
    if press && let Some((entity, button, check, _, disabled, ..)) = held && !disabled {
        if button {
            commands.trigger(Activate { entity });
        } else if check {
            commands.trigger(ToggleChecked { entity });
        }
    }
}
