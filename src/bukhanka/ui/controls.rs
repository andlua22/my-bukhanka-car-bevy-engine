//! The controls page of the settings: what is on every action, by keys and by pad, and the putting of
//! something else there.

use std::time::Duration;

use bevy::ecs::message::MessageCursor;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::input_focus::{AutoFocus, FocusCause, InputFocus, InputFocusSystems};
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::settings_panel::SettingsPanel;
use super::theme::{
    AMBER, ALERT, Chosen, Fonts, GAP, MUTED, TEXT, Tr, bold, button, panel, small_button, text,
};
use crate::bukhanka::i18n::{LocKey, Msg};
use crate::bukhanka::input::{Action, Bindings, Context, Device, Input, WatchPads, action_list, bindable, names_of};
use crate::bukhanka::settings::GameSettings;

/// Which page of the bindings the settings show, if any.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlsPage {
    #[default]
    Closed,
    Foot,
    Cab,
}

/// How long a pad button that ended the prompt is waited for. A hand lets go well within it; a
/// switch that stays on never does.
const LET_GO_WITHIN: Duration = Duration::from_secs(2);

/// The putting of a new button on an action, from the press on its row until that button is let go.
#[derive(Resource, Default)]
pub struct Rebind {
    target: Option<(Action, Device)>,
    /// What started it is still held.
    waiting: bool,
    /// The new button is taken, and nobody else is to hear it.
    swallowing: bool,
    /// Since when.
    since: Duration,
    /// Pad buttons that were down before the prompt was asked for, and have stayed so: a switch
    /// left on, a lever in gear. Nothing waits for them.
    stuck: Vec<(Entity, GamepadButton)>,
    /// The row button, which has the focus again afterwards.
    from: Option<Entity>,
    /// What there is to say of the last change.
    said: Vec<Msg>,
    /// The page was left by its own way back: the focus goes to the button that leads to it.
    pub came_back: bool,
}

impl Rebind {
    /// While this is so, the menus hear no key and no pad button.
    pub fn busy(&self) -> bool {
        self.target.is_some() || self.swallowing
    }
}

/// The button that shows, and changes, what is on an action.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Binding(pub Action, pub Device);

/// The page's own buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub enum PageButton {
    Page(ControlsPage),
    Reset,
    Back,
    Cancel,
}

/// Over everything while a button is waited for, so that a click reaches nothing under it.
#[derive(Component)]
struct Veil;

#[derive(Component)]
struct Said(usize);

/// The panel builds the page; the capture and the labels are looked after here.
pub struct ControlsPlugin;

/// Takes the keys and the pad before the menus see them.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaptureInput;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ControlsPage>()
            .init_resource::<Rebind>()
            .add_systems(
                PreUpdate,
                capture.in_set(CaptureInput).after(InputSystems).after(WatchPads).before(InputFocusSystems::Dispatch),
            )
            .add_systems(Update, show_bindings);
    }
}

/// What is held down, told from the messages: in the menus `ButtonInput` is emptied every frame.
#[derive(Default)]
struct Held {
    keys: HashSet<KeyCode>,
    mouse: HashSet<MouseButton>,
}

#[allow(clippy::too_many_arguments)]
fn capture(
    mut commands: Commands,
    mut page: ResMut<ControlsPage>,
    mut rebind: ResMut<Rebind>,
    mut keyboard: ResMut<Messages<KeyboardInput>>,
    mut cursor: Local<MessageCursor<KeyboardInput>>,
    mut clicks: MessageReader<MouseButtonInput>,
    mut lost: MessageReader<KeyboardFocusLost>,
    mut held: Local<Held>,
    mut pads: Query<(Entity, &mut Gamepad)>,
    time: Res<Time<Real>>,
    settings: Option<ResMut<GameSettings>>,
    panels: Query<(), With<SettingsPanel>>,
    veils: Query<Entity, With<Veil>>,
    cancel: Query<(&PageButton, &Hovered)>,
    focus: Option<ResMut<InputFocus>>,
    mut editor: Local<bool>,
) {
    let mut pressed = Vec::new();
    for key in cursor.read(&keyboard) {
        if key.state.is_pressed() {
            held.keys.insert(key.key_code);
            if !key.repeat {
                pressed.push(key.key_code);
            }
        } else {
            held.keys.remove(&key.key_code);
        }
    }
    let mut clicked = Vec::new();
    for click in clicks.read() {
        if click.state.is_pressed() {
            held.mouse.insert(click.button);
            clicked.push(click.button);
        } else {
            held.mouse.remove(&click.button);
        }
    }
    if lost.read().count() > 0 {
        held.keys.clear();
        held.mouse.clear();
    }
    let pad_pressed: Vec<GamepadButton> = pads.iter().flat_map(|(_, p)| p.get_just_pressed().copied().collect::<Vec<_>>()).collect();

    let close_veil = |commands: &mut Commands| {
        for veil in &veils {
            commands.entity(veil).despawn();
        }
    };
    // The settings are gone, and the page and what it waited for with them.
    if panels.is_empty() {
        page.set_if_neq(ControlsPage::Closed);
        if rebind.busy() {
            close_veil(&mut commands);
        }
        (rebind.target, rebind.swallowing) = (None, false);
        rebind.said.clear();
        return;
    }
    // The F9 editor over the menu has the keys and the pad.
    let was = std::mem::replace(&mut *editor, bevy_atmos::editor::open());
    let out = pressed.contains(&KeyCode::Escape) || pad_pressed.contains(&GamepadButton::East);
    let swallow = |keyboard: &mut Messages<KeyboardInput>, pads: &mut Query<(Entity, &mut Gamepad)>| {
        keyboard.clear();
        for (_, mut pad) in pads.iter_mut() {
            pad.bypass_change_detection().digital_mut().clear();
        }
    };
    if !rebind.busy() {
        // Esc and a pad's `B` leave the controls page before they leave anything else.
        if *page != ControlsPage::Closed && out && !was && !*editor {
            *page = ControlsPage::Closed;
            rebind.came_back = true;
            rebind.said.clear();
            swallow(&mut keyboard, &mut pads);
        }
        return;
    }
    swallow(&mut keyboard, &mut pads);
    rebind.stuck.retain(|&(pad, button)| pads.get(pad).is_ok_and(|(_, p)| p.pressed(button)));
    let pad_held = pads.iter().any(|(pad, p)| p.get_pressed().any(|&b| !rebind.stuck.contains(&(pad, b))));
    let typed_free = held.keys.is_empty() && held.mouse.is_empty();
    if rebind.swallowing {
        // What ended the prompt may itself be a switch that stays on.
        if typed_free && (!pad_held || time.elapsed() >= rebind.since + LET_GO_WITHIN) {
            rebind.swallowing = false;
            close_veil(&mut commands);
            if let (Some(mut focus), Some(from)) = (focus, rebind.from.take()) {
                focus.set(from, FocusCause::Navigated);
            }
        }
        return;
    }
    let Some((action, device)) = rebind.target else { return };
    let over_cancel = cancel.iter().any(|(b, hovered)| *b == PageButton::Cancel && hovered.get());
    // A key or a mouse button is waited for: `B` cannot be meant as the choice, so it means no.
    let pad_out = pad_pressed.contains(&GamepadButton::Start)
        || (device == Device::Keys && pad_pressed.contains(&GamepadButton::East));
    let mut done = pressed.contains(&KeyCode::Escape) || pad_out || (over_cancel && clicked.contains(&MouseButton::Left));
    // Nothing is taken until what opened the prompt is let go. The way out is open all along.
    if rebind.waiting && !done {
        rebind.waiting = !(typed_free && !pad_held);
        return;
    }
    rebind.waiting = false;
    let chosen = if done {
        // Giving up leaves no "press another" behind.
        rebind.said.clear();
        None
    } else {
        match device {
            Device::Keys => pressed.first().map(|&k| Input::Key(k)).or_else(|| clicked.first().map(|&b| Input::Mouse(b))),
            Device::Pad => pad_pressed.first().map(|&b| Input::Pad(b)),
        }
    };
    if let Some(input) = chosen {
        if !bindable(input) {
            rebind.said = vec![LocKey::ControlsFixed.into()];
        } else if let Some(mut settings) = settings {
            let mut bindings = settings.bindings.clone();
            let taken = bindings.bind(action, input);
            rebind.said = Vec::new();
            if !taken.from.is_empty() {
                let what = crate::bukhanka::input::shown(input);
                rebind.said.push(LocKey::ControlsTaken.with(what).with(action_list(&taken.from)));
            }
            if !taken.bare.is_empty() {
                rebind.said.push(LocKey::ControlsBare.with(action_list(&taken.bare)));
            }
            if settings.bindings != bindings {
                settings.bindings = bindings;
            }
            done = true;
        }
    }
    if done {
        rebind.target = None;
        rebind.swallowing = true;
        rebind.since = time.elapsed();
    }
}

/// A row's button was pressed: what is put on it next is its own.
fn ask_for_a_button(
    press: On<Activate>,
    mut commands: Commands,
    buttons: Query<&Binding>,
    pads: Query<(Entity, &Gamepad)>,
    mut rebind: ResMut<Rebind>,
    focus: Option<ResMut<InputFocus>>,
    fonts: Res<Fonts>,
) {
    let Ok(&Binding(action, device)) = buttons.get(press.entity) else { return };
    if rebind.busy() {
        return;
    }
    rebind.target = Some((action, device));
    rebind.waiting = true;
    // The button that pressed the row has only just gone down, and will be let go. The others that
    // are down were so before.
    rebind.stuck = pads
        .iter()
        .flat_map(|(pad, p)| p.get_pressed().filter(|&&b| !p.just_pressed(b)).map(move |&b| (pad, b)))
        .collect();
    rebind.from = Some(press.entity);
    rebind.said.clear();
    // Or Enter and Space would press the row again.
    if let Some(mut focus) = focus {
        focus.clear();
    }
    let (ask, out) = match device {
        Device::Keys => (LocKey::ControlsPressKey, LocKey::ControlsCancelKey),
        Device::Pad => (LocKey::ControlsPressPad, LocKey::ControlsCancelPad),
    };
    commands
        .spawn((
            Name::new("RebindVeil"),
            Veil,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.65)),
            GlobalZIndex(50),
        ))
        .with_children(|veil| {
            let node = Node {
                padding: UiRect::all(px(20)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            };
            // Solid: the rows under it would read through.
            veil.spawn(panel(node)).insert(BackgroundColor(Color::srgb(0.08, 0.09, 0.07))).with_children(|card| {
                card.spawn(bold(&fonts, ask.with(action.label()), 16.0, TEXT));
                card.spawn(text(&fonts, out, 12.0, MUTED));
                card.spawn((Said(0), text(&fonts, LocKey::Empty, 12.0, ALERT)));
                card.spawn((button(&fonts, LocKey::ControlsCancel), PageButton::Cancel));
            });
        });
}

fn turn_to(
    press: On<Activate>,
    buttons: Query<&PageButton>,
    mut page: ResMut<ControlsPage>,
    mut rebind: ResMut<Rebind>,
    settings: Option<ResMut<GameSettings>>,
) {
    if rebind.busy() {
        return;
    }
    match buttons.get(press.entity) {
        Ok(&PageButton::Page(to)) => {
            rebind.said.clear();
            page.set_if_neq(to);
        }
        Ok(PageButton::Reset) => {
            if let Some(mut settings) = settings {
                settings.bindings = Bindings::default();
                rebind.said = vec![LocKey::ControlsRestored.into()];
            }
        }
        Ok(PageButton::Back) => {
            rebind.said.clear();
            rebind.came_back = true;
            page.set_if_neq(ControlsPage::Closed);
        }
        _ => {}
    }
}

/// The page itself, spawned by the settings panel in place of its columns.
pub(super) fn build(parent: &mut ChildSpawnerCommands, fonts: &Fonts, shown: ControlsPage, bindings: &Bindings) {
    let here = if shown == ControlsPage::Cab { Context::Cab } else { Context::Foot };
    let actions: Vec<Action> = Action::ALL.iter().copied().filter(|a| a.context(Device::Pad).meets(here)).collect();
    let column = Node { width: percent(100), flex_direction: FlexDirection::Column, row_gap: px(6), ..default() };
    parent.spawn((column, Pickable::IGNORE)).with_children(|body| {
        let row = Node { column_gap: px(GAP), align_items: AlignItems::Center, ..default() };
        body.spawn((row, Pickable::IGNORE)).with_children(|row| {
            for (label, page) in [(LocKey::ControlsOnFoot, ControlsPage::Foot), (LocKey::ControlsAtWheel, ControlsPage::Cab)] {
                let mut made = row.spawn((button(fonts, label), PageButton::Page(page), Chosen(page == shown)));
                made.observe(turn_to);
                if page == shown {
                    made.insert(AutoFocus);
                }
            }
            row.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
            row.spawn((button(fonts, LocKey::ControlsReset), PageButton::Reset)).observe(turn_to);
            row.spawn((button(fonts, LocKey::MenuBack), PageButton::Back)).observe(turn_to);
        });
        body.spawn(text(fonts, LocKey::ControlsHint, 11.0, MUTED));
        for line in 0..2 {
            body.spawn((Said(line), text(fonts, LocKey::Empty, 12.0, AMBER)));
        }
        let both = Node { column_gap: px(24), ..default() };
        body.spawn((both, Pickable::IGNORE)).with_children(|both| {
            for half in actions.chunks(actions.len().div_ceil(2)) {
                let node = Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    ..default()
                };
                both.spawn((node, Pickable::IGNORE)).with_children(|list| {
                    let line = || Node { column_gap: px(6), align_items: AlignItems::Center, min_height: px(24), ..default() };
                    let label = || Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), ..default() };
                    let cell = |wide: f32| Node { width: px(wide), flex_shrink: 0.0, flex_direction: FlexDirection::Column, ..default() };
                    list.spawn((line(), Pickable::IGNORE)).with_children(|head| {
                        head.spawn((label(), Pickable::IGNORE));
                        for (title, wide) in [(LocKey::ControlsColumnKeys, KEYS_PX), (LocKey::ControlsColumnPad, PAD_PX)] {
                            head.spawn((cell(wide), Pickable::IGNORE, children![text(fonts, title, 11.0, MUTED)]));
                        }
                    });
                    for &action in half {
                        list.spawn((line(), Pickable::IGNORE)).with_children(|row| {
                            row.spawn((label(), Pickable::IGNORE, children![text(fonts, action.label(), 12.0, TEXT)]));
                            for (device, wide) in [(Device::Keys, KEYS_PX), (Device::Pad, PAD_PX)] {
                                row.spawn((cell(wide), Pickable::IGNORE)).with_children(|cell| {
                                    let name = on_row(bindings, action, device);
                                    cell.spawn((small_button(fonts, name), Binding(action, device)))
                                        .observe(ask_for_a_button);
                                });
                            }
                        });
                    }
                });
            }
        });
    });
}

/// What a row's button says. A pad walks, looks and steers by its sticks: where no button is put on
/// such an action besides, the stick is named.
fn on_row(bindings: &Bindings, action: Action, device: Device) -> Msg {
    use Action::*;
    let stick = match action {
        Forward | Back | Left | Right | SteerLeft | SteerRight => Some(LocKey::KeyLeftStick),
        LookUp | LookDown | LookLeft | LookRight => Some(LocKey::KeyRightStick),
        _ => None,
    };
    match stick {
        Some(stick) if device == Device::Pad && bindings.of(action, device).is_empty() => stick.into(),
        _ => names_of(bindings, action, device),
    }
}

const KEYS_PX: f32 = 170.0;
const PAD_PX: f32 = 130.0;

/// The rows and the notices follow the bindings, whoever changed them.
fn show_bindings(
    settings: Option<Res<GameSettings>>,
    rebind: Res<Rebind>,
    rows: Query<(Ref<Binding>, &Children)>,
    mut said: Query<(&Said, &mut Tr, &mut Node), Without<Binding>>,
    mut texts: Query<&mut Tr, Without<Said>>,
) {
    if let Some(settings) = settings {
        for (binding, children) in &rows {
            if !(settings.is_changed() || binding.is_added()) {
                continue;
            }
            let name = Tr(on_row(&settings.bindings, binding.0, binding.1));
            for &child in children {
                if let Ok(mut tr) = texts.get_mut(child) {
                    tr.set_if_neq(name.clone());
                }
            }
        }
    }
    for (&Said(line), mut tr, mut node) in &mut said {
        let (msg, display) = match rebind.said.get(line) {
            Some(msg) => (msg.clone(), Display::Flex),
            None => (LocKey::Empty.into(), Display::None),
        };
        tr.set_if_neq(Tr(msg));
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::input::InputPlugin;
    use bevy::input::gamepad::{
        GamepadConnection, GamepadConnectionEvent, RawGamepadButtonChangedEvent, RawGamepadEvent,
    };
    use bevy::input::keyboard::Key;
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// The capture with a pad, the settings shown and one row for each device.
    struct Page {
        app: App,
        pad: Entity,
        rows: [Entity; 2],
    }

    impl Page {
        fn new() -> Self {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, InputPlugin, ControlsPlugin))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
                .insert_resource(Fonts { regular: default(), bold: default(), mono: default() })
                .init_resource::<GameSettings>();
            app.world_mut().spawn(SettingsPanel);
            let rows = [Device::Keys, Device::Pad]
                .map(|device| app.world_mut().spawn(Binding(Action::Jump, device)).observe(ask_for_a_button).id());
            let pad = app.world_mut().spawn_empty().id();
            let connection = GamepadConnection::Connected { name: "test".into(), vendor_id: None, product_id: None };
            let event = GamepadConnectionEvent::new(pad, connection);
            app.world_mut().write_message(event.clone());
            app.world_mut().write_message(RawGamepadEvent::Connection(event));
            app.update();
            Self { app, pad, rows }
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.app.update();
            }
        }

        fn button(&mut self, button: GamepadButton, down: bool) {
            let value = f32::from(u8::from(down));
            let event = RawGamepadButtonChangedEvent::new(self.pad, button, value);
            self.app.world_mut().write_message(RawGamepadEvent::Button(event));
            self.app.update();
        }

        fn key(&mut self, code: KeyCode, down: bool) {
            let state = if down { bevy::input::ButtonState::Pressed } else { bevy::input::ButtonState::Released };
            let window = self.pad;
            let logical_key = Key::Dead(None);
            let key = KeyboardInput { key_code: code, logical_key, state, text: None, repeat: false, window };
            self.app.world_mut().write_message(key);
            self.app.update();
        }

        fn ask(&mut self, device: Device) {
            let entity = self.rows[usize::from(device == Device::Pad)];
            self.app.world_mut().trigger(Activate { entity });
            self.frames(3);
        }

        /// Whether the veil is up, with the menus deaf under it.
        fn asking(&mut self) -> bool {
            let world = self.app.world_mut();
            let veils = world.query::<&Veil>().iter(world).count();
            assert_eq!(world.resource::<Rebind>().busy(), veils == 1);
            veils == 1
        }

        fn on_jump(&self, device: Device) -> Vec<Input> {
            self.app.world().resource::<GameSettings>().bindings.of(Action::Jump, device).to_vec()
        }
    }

    #[test]
    fn a_pad_button_left_on_does_not_keep_the_veil_up() {
        let mut page = Page::new();
        let stuck = GamepadButton::Other(3);
        page.button(stuck, true);
        page.frames(2);

        page.ask(Device::Keys);
        page.key(KeyCode::KeyJ, true);
        page.key(KeyCode::KeyJ, false);
        page.frames(2);
        assert!(!page.asking(), "a key is taken with a pad button left on");
        assert_eq!(page.on_jump(Device::Keys), [Input::Key(KeyCode::KeyJ)]);

        page.ask(Device::Keys);
        page.key(KeyCode::Escape, true);
        page.key(KeyCode::Escape, false);
        page.frames(2);
        assert!(!page.asking(), "Esc");

        page.ask(Device::Pad);
        page.frames(30);
        assert!(page.asking(), "the button left on is not the one chosen");
        page.button(GamepadButton::West, true);
        page.button(GamepadButton::West, false);
        page.frames(2);
        assert!(!page.asking());
        assert_eq!(page.on_jump(Device::Pad), [Input::Pad(GamepadButton::West)]);
    }

    #[test]
    fn the_way_out_is_open_while_something_is_held() {
        let mut page = Page::new();
        // Gone down after the prompt opened and before anything was let go.
        for out in [None, Some(GamepadButton::Start)] {
            page.key(KeyCode::Enter, true);
            page.ask(Device::Pad);
            page.button(GamepadButton::Other(1), true);
            match out {
                Some(button) => page.button(button, true),
                None => page.key(KeyCode::Escape, true),
            }
            match out {
                Some(button) => page.button(button, false),
                None => page.key(KeyCode::Escape, false),
            }
            page.key(KeyCode::Enter, false);
            page.frames(30);
            assert!(!page.asking(), "{out:?}");
            page.button(GamepadButton::Other(1), false);
        }
    }

    #[test]
    fn b_leaves_a_prompt_for_a_key_and_is_a_choice_in_a_prompt_for_a_button() {
        let mut page = Page::new();
        let before = page.on_jump(Device::Keys);
        page.ask(Device::Keys);
        page.button(GamepadButton::East, true);
        page.button(GamepadButton::East, false);
        page.frames(2);
        assert!(!page.asking());
        assert_eq!(page.on_jump(Device::Keys), before);

        page.ask(Device::Pad);
        page.button(GamepadButton::East, true);
        page.button(GamepadButton::East, false);
        page.frames(2);
        assert_eq!(page.on_jump(Device::Pad), [Input::Pad(GamepadButton::East)]);
    }

    #[test]
    fn a_chosen_button_that_stays_on_is_not_waited_for_for_good() {
        let mut page = Page::new();
        page.ask(Device::Pad);
        page.button(GamepadButton::North, true);
        page.frames(5);
        assert!(page.asking(), "a hand has not let go yet");
        page.frames(30);
        assert!(!page.asking());
        assert_eq!(page.on_jump(Device::Pad), [Input::Pad(GamepadButton::North)]);
    }
}
