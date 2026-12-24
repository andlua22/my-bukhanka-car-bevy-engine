//! The action layer: the defaults are the keys the game had before it, the settings file keeps what
//! a player changes, no two actions end up on one button, and a pad does all of it.

use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent};
use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, LocKey};
use my_golf_4_car::bukhanka::input::{Action, Actions, ActionsPlugin, Bindings, Device, Hints, Input, PadState, bindable};
use my_golf_4_car::bukhanka::player::LookCaptureState;
use my_golf_4_car::bukhanka::settings::GameSettings;
use my_golf_4_car::bukhanka::state::PlayState;

fn key(code: KeyCode) -> Input {
    Input::Key(code)
}

fn pad(button: GamepadButton) -> Input {
    Input::Pad(button)
}

const LMB: Input = Input::Mouse(MouseButton::Left);
const RMB: Input = Input::Mouse(MouseButton::Right);

/// What the game read before there were actions (commit cad3489), and where. The table below is
/// what can be bound. The rest is read as it was and is nobody's to change:
///
/// - player.rs: mouse motion looks; the right button held also turns the view where the pointer is
///   free; a left click takes the pointer back.
/// - state.rs: Tab and Esc open and shut the tabs; a pad's Start the same, its East shuts.
/// - ui/theme.rs, ui/overlay.rs: arrows and d-pad move the focus and scroll, South presses; Enter
///   and Space press by Bevy's own widgets.
/// - ui/main_menu.rs: Esc and East go back.
/// - bevy_atmos: F9 or Select and d-pad down open the editor, F8 flies.
///
/// A pad had nothing else: every pad button in play is new.
fn as_it_was()-> Vec<(Action, Vec<Input>)> {
    use Action::*;
    use KeyCode::*;
    vec![
        // player.rs: walking, sprint, jump, crouch, keyboard look, right button held to look closer.
        (Forward, vec![key(KeyW)]),
        (Back, vec![key(KeyS)]),
        (Left, vec![key(KeyA)]),
        (Right, vec![key(KeyD)]),
        (Run, vec![key(ShiftLeft)]),
        (Jump, vec![key(Space)]),
        (Crouch, vec![key(KeyC), key(ControlLeft)]),
        (LookUp, vec![key(ArrowUp)]),
        (LookDown, vec![key(ArrowDown)]),
        (LookLeft, vec![key(ArrowLeft)]),
        (LookRight, vec![key(ArrowRight)]),
        (Zoom, vec![RMB]),
        // inventory.rs: tap on the left button or E; pour and wipe on R or the left button; either
        // Shift loosens, the left one alone lowers, tosses, levers, reverses.
        (Use, vec![key(KeyE), LMB]),
        (Pour, vec![key(KeyR), LMB]),
        (Loosen, vec![key(ShiftLeft), key(ShiftRight)]),
        (Modifier, vec![key(ShiftLeft)]),
        (Drop, vec![key(KeyQ)]),
        (Pack, vec![key(KeyF)]),
        (Backpack, vec![key(KeyB)]),
        (Jack, vec![key(KeyG)]),
        // wrench.rs
        (SocketOff, vec![key(KeyH)]),
        // engine_sim.rs, suspension_physics.rs, cab_controls.rs: the cab.
        (Lights, vec![key(KeyL)]),
        (Gas, vec![key(KeyW), key(ArrowUp)]),
        (Brake, vec![key(KeyS), key(ArrowDown)]),
        (SteerLeft, vec![key(KeyA), key(ArrowLeft)]),
        (SteerRight, vec![key(KeyD), key(ArrowRight)]),
        (Clutch, vec![key(ShiftLeft)]),
        (GearUp, vec![key(KeyE)]),
        (GearDown, vec![key(KeyQ)]),
        (Ignition, vec![key(KeyI)]),
        (Starter, vec![key(KeyX)]),
        (DriveMode, vec![key(KeyT)]),
        (TankValve, vec![key(KeyV)]),
        (Handbrake, vec![key(Space)]),
        (ChokeOut, vec![key(KeyC)]),
        (ChokeIn, vec![key(KeyZ)]),
        (CabUse, vec![LMB]),
        (CabExit, vec![key(KeyF)]),
        (CabZoom, vec![RMB]),
    ]
}

#[test]
fn the_defaults_are_the_keys_there_were() {
    let bindings = Bindings::default();
    let table = as_it_was();
    assert_eq!(table.len(), Action::ALL.len(), "every action is in the table once");
    for (action, keys) in table {
        assert_eq!(bindings.of(action, Device::Keys), keys, "{action:?}");
    }
}

#[test]
fn the_defaults_clash_nowhere_and_every_name_is_its_own() {
    assert_eq!(Bindings::default().clashes(), []);
    for (i, a) in Action::ALL.iter().enumerate() {
        assert_eq!(Action::from_token(a.token()), Some(*a));
        assert!(Action::ALL[..i].iter().all(|b| b.token() != a.token() && b.label() != a.label()), "{a:?}");
        for device in [Device::Keys, Device::Pad] {
            assert!(a.defaults(device).iter().all(|&input| bindable(input) && input.device() == device), "{a:?}");
        }
    }
}

#[test]
fn a_new_binding_takes_the_button_from_whoever_had_it() {
    let mut bindings = Bindings::default();
    // Drop on F: Pack had only that, and gets what Drop had.
    let taken = bindings.bind(Action::Drop, key(KeyCode::KeyF));
    assert_eq!(taken.from, [Action::Pack]);
    assert!(taken.bare.is_empty());
    assert_eq!(bindings.of(Action::Drop, Device::Keys), [key(KeyCode::KeyF)]);
    assert_eq!(bindings.of(Action::Pack, Device::Keys), [key(KeyCode::KeyQ)]);
    // F at the wheel is another matter, and stays.
    assert_eq!(bindings.of(Action::CabExit, Device::Keys), [key(KeyCode::KeyF)]);
    assert_eq!(bindings.clashes(), []);
    // One of two keys: the other stays.
    let taken = bindings.bind(Action::Jump, key(KeyCode::KeyC));
    assert_eq!(taken.from, [Action::Crouch]);
    assert_eq!(bindings.of(Action::Crouch, Device::Keys), [key(KeyCode::ControlLeft)]);
    // Using and pouring may be one button.
    assert_eq!(bindings.bind(Action::Use, key(KeyCode::KeyR)).from, []);
    // A pad action with nothing to give leaves the other bare, and says so.
    let taken = bindings.bind(Action::ChokeOut, pad(GamepadButton::South));
    assert_eq!((taken.from, taken.bare), (vec![Action::CabUse], vec![Action::CabUse]));
    assert_eq!(bindings.of(Action::CabUse, Device::Pad), []);
    assert_eq!(bindings.clashes(), []);
}

#[test]
fn no_run_of_bindings_leaves_two_actions_on_one_button() {
    let buttons = [
        key(KeyCode::KeyW), key(KeyCode::KeyE), key(KeyCode::KeyF), key(KeyCode::ShiftLeft), key(KeyCode::Space),
        key(KeyCode::KeyH), LMB, RMB, pad(GamepadButton::South), pad(GamepadButton::RightTrigger2),
        pad(GamepadButton::DPadLeft), pad(GamepadButton::LeftTrigger),
    ];
    let mut bindings = Bindings::default();
    let mut seed = 7_usize;
    for _ in 0..2000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
        let action = Action::ALL[(seed >> 8) % Action::ALL.len()];
        let input = buttons[(seed >> 16) % buttons.len()];
        bindings.bind(action, input);
        assert_eq!(bindings.clashes(), [], "after {action:?} on {input:?}");
        assert_eq!(bindings.of(action, input.device()), [input]);
    }
}

#[test]
fn the_fixed_keys_and_buttons_cannot_be_bound() {
    let fixed = [
        key(KeyCode::Escape), key(KeyCode::Tab), key(KeyCode::F8), key(KeyCode::F9), key(KeyCode::SuperLeft),
        pad(GamepadButton::Start), pad(GamepadButton::Select), pad(GamepadButton::Mode),
    ];
    let mut bindings = Bindings::default();
    for input in fixed {
        assert!(!bindable(input), "{input:?}");
        bindings.bind(Action::Use, input);
    }
    assert_eq!(bindings, Bindings::default());
}

#[test]
fn the_settings_file_keeps_the_bindings_by_name() {
    let mut settings = GameSettings::default();
    settings.bindings.bind(Action::Drop, key(KeyCode::KeyZ));
    settings.bindings.bind(Action::Use, Input::Mouse(MouseButton::Middle));
    settings.bindings.bind(Action::Jump, pad(GamepadButton::North));
    settings.bindings.bind(Action::ChokeOut, pad(GamepadButton::South));
    let text = settings.to_ron();
    assert!(text.contains("\"drop\"") && text.contains("\"KeyZ\"") && text.contains("\"MouseMiddle\""), "{text}");
    // What is as it came is not written, so that a default changed later is followed.
    assert!(!text.contains("\"forward\""), "{text}");
    assert_eq!(GameSettings::from_ron(&text).unwrap(), settings);
    assert_eq!(GameSettings::from_ron(&GameSettings::default().to_ron()).unwrap(), GameSettings::default());
}

#[test]
fn a_name_that_is_not_understood_resets_that_one_binding() {
    let read = |bindings: &str| GameSettings::from_ron(&format!("(fov_deg: 90.0, bindings: {bindings})")).unwrap();
    let good = [key(KeyCode::KeyZ)];
    for broken in [
        r#"["KeyWat"]"#,
        r#"["KeyG", "Nothing"]"#,
        r#"["Escape"]"#,
        r#"["F9"]"#,
        r#"[KeyG]"#,
        r#"[5]"#,
        "5",
        r#""KeyG""#,
    ] {
        let settings = read(&format!(r#"(keys: {{"drop": ["KeyZ"], "jump": {broken}, "no such thing": ["KeyA"]}})"#));
        assert_eq!(settings.fov_deg, 90.0, "{broken}");
        assert_eq!(settings.bindings.of(Action::Drop, Device::Keys), good, "{broken}");
        assert_eq!(settings.bindings.of(Action::Jump, Device::Keys), [key(KeyCode::Space)], "{broken}");
    }
    // A pad's button is no key, and a key no pad button.
    let settings = read(r#"(keys: {"jump": ["South"]}, pad: {"jump": ["KeyG"], "drop": ["North"], "pack": ["West"]})"#);
    assert_eq!(settings.bindings.of(Action::Jump, Device::Keys), [key(KeyCode::Space)]);
    assert_eq!(settings.bindings.of(Action::Jump, Device::Pad), [pad(GamepadButton::South)]);
    assert_eq!(settings.bindings.of(Action::Drop, Device::Pad), [pad(GamepadButton::North)]);
    // The whole block may be nonsense: the rest of the file stands.
    for nonsense in ["5", "()", "[]", r#"(keys: 3)"#] {
        let settings = read(nonsense);
        assert_eq!((settings.fov_deg, settings.bindings), (90.0, Bindings::default()), "{nonsense}");
    }
}

#[test]
fn a_file_written_by_hand_cannot_put_two_actions_on_one_button() {
    let read = GameSettings::from_ron(r#"(bindings: (keys: {"use": ["KeyQ"], "jump": ["KeyJ"]}))"#).unwrap();
    assert_eq!(read.bindings.clashes(), []);
    assert_eq!(read.bindings.of(Action::Drop, Device::Keys), [key(KeyCode::KeyQ)]);
    assert_eq!(read.bindings.of(Action::Use, Device::Keys), Action::Use.defaults(Device::Keys));
    assert_eq!(read.bindings.of(Action::Jump, Device::Keys), [key(KeyCode::KeyJ)]);
}

#[test]
fn the_texts_name_what_is_bound_and_what_was_used_last() {
    let mut loc = Loc::new(Lang::En);
    let hands = |loc: &Loc| loc.format(&LocKey::HandsKeys.into());
    assert!(hands(&loc).starts_with("Q: put down  ·  Shift+Q: toss  ·  F: "), "{}", hands(&loc));
    let operate = |loc: &Loc| loc.format(&LocKey::HoverActionOperate.into());
    assert_eq!(operate(&loc), "E / LMB: Operate");
    // At the wheel only the mouse button works the cab.
    loc.hints.seated = true;
    assert_eq!(operate(&loc), "LMB: Operate");
    loc.hints = Hints::default();
    loc.hints.bindings.bind(Action::Drop, key(KeyCode::KeyZ));
    assert!(hands(&loc).starts_with("Z: put down  ·  Shift+Z: toss"), "{}", hands(&loc));
    loc.hints.pad = true;
    assert!(hands(&loc).starts_with("X: put down  ·  LB+X: toss  ·  Y: "), "{}", hands(&loc));
    assert_eq!(operate(&loc), "RT: Operate");
    assert_eq!(loc.format(&LocKey::HudKeyMenu.into()), "Start: menu");
}

// A pad, in a small app with Bevy's own input.

#[derive(Resource, Default)]
struct Heard {
    pressed: Vec<Action>,
    /// Every action whose press edge was seen, in any frame.
    edges: Vec<Action>,
    gas: f32,
    walk: Vec2,
    look: Vec2,
}

fn hear(actions: Actions, mut heard: ResMut<Heard>) {
    heard.pressed = Action::ALL.iter().copied().filter(|&a| actions.pressed(a)).collect();
    let edges: Vec<Action> = Action::ALL.iter().copied().filter(|&a| actions.just_pressed(a)).collect();
    heard.edges.extend(edges);
    heard.gas = actions.value(Action::Gas);
    heard.walk = actions.left_stick();
    heard.look = actions.right_stick();
}

struct Rig {
    app: App,
    pad: Entity,
}

impl Rig {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins((InputPlugin, ActionsPlugin)).init_resource::<Heard>().add_systems(Update, hear);
        let pad = app.world_mut().spawn_empty().id();
        let connection = GamepadConnection::Connected { name: "test".to_owned(), vendor_id: None, product_id: None };
        let event = GamepadConnectionEvent::new(pad, connection);
        app.world_mut().write_message(event.clone());
        app.world_mut().write_message(RawGamepadEvent::Connection(event));
        app.update();
        Self { app, pad }
    }

    fn button(&mut self, button: GamepadButton, value: f32) {
        let event = RawGamepadButtonChangedEvent::new(self.pad, button, value);
        self.app.world_mut().write_message(RawGamepadEvent::Button(event));
        self.app.update();
    }

    fn axis(&mut self, axis: GamepadAxis, value: f32) {
        let event = RawGamepadAxisChangedEvent::new(self.pad, axis, value);
        self.app.world_mut().write_message(RawGamepadEvent::Axis(event));
        self.app.update();
    }

    fn heard(&self) -> &Heard {
        self.app.world().resource::<Heard>()
    }

    fn forget(&mut self) {
        self.app.world_mut().resource_mut::<Heard>().edges.clear();
    }

    fn at_the_wheel(&mut self, driving: bool) {
        match self.app.world_mut().get_resource_mut::<EngineSimState>() {
            Some(mut sim) => sim.driving_mode = driving,
            None => self.app.world_mut().insert_resource(EngineSimState { driving_mode: driving, ..default() }),
        }
        self.app.update();
    }
}

#[test]
fn a_pad_does_what_the_keys_do_on_foot_and_at_the_wheel() {
    use Action::*;
    use GamepadButton as B;
    let mut rig = Rig::new();
    let foot: [(B, &[Action]); 12] = [
        (B::South, &[Jump]),
        (B::East, &[Crouch]),
        (B::West, &[Drop]),
        (B::North, &[Pack]),
        (B::LeftTrigger, &[Loosen, Modifier]),
        (B::RightTrigger2, &[Use, Pour]),
        (B::LeftTrigger2, &[Zoom]),
        (B::LeftThumb, &[Run]),
        (B::RightThumb, &[Lights]),
        (B::DPadUp, &[Backpack]),
        (B::DPadDown, &[Jack]),
        (B::DPadLeft, &[SocketOff]),
    ];
    let cab: [(B, &[Action]); 14] = [
        (B::South, &[CabUse]),
        (B::East, &[Handbrake]),
        (B::West, &[GearDown]),
        (B::North, &[CabExit]),
        (B::LeftTrigger, &[Modifier, Clutch]),
        (B::RightTrigger, &[GearUp]),
        (B::RightTrigger2, &[Gas]),
        (B::LeftTrigger2, &[Brake]),
        (B::LeftThumb, &[CabZoom]),
        (B::RightThumb, &[Lights]),
        (B::DPadUp, &[Ignition]),
        (B::DPadDown, &[Starter]),
        (B::DPadLeft, &[TankValve]),
        (B::DPadRight, &[DriveMode]),
    ];
    for (driving, map) in [(false, &foot[..]), (true, &cab[..])] {
        rig.at_the_wheel(driving);
        for &(button, actions) in map {
            rig.forget();
            rig.button(button, 1.0);
            let mut heard = rig.heard().pressed.clone();
            let mut edges = rig.heard().edges.clone();
            heard.sort_by_key(|&a| a as usize);
            edges.sort_by_key(|&a| a as usize);
            let mut want = actions.to_vec();
            want.sort_by_key(|&a| a as usize);
            assert_eq!(heard, want, "{button:?} held, driving {driving}");
            assert_eq!(edges, want, "{button:?} pressed, driving {driving}");
            rig.button(button, 0.0);
            assert_eq!(rig.heard().pressed, [], "{button:?} let go");
        }
    }
}

#[test]
fn a_trigger_is_as_far_as_it_is_pulled_and_a_stick_has_a_dead_middle() {
    let mut rig = Rig::new();
    rig.at_the_wheel(true);
    rig.button(GamepadButton::RightTrigger2, 0.4);
    assert!((rig.heard().gas - 0.4).abs() < 0.02, "{}", rig.heard().gas);
    assert!(!rig.heard().pressed.contains(&Action::Gas), "a light pull is no press");
    rig.button(GamepadButton::RightTrigger2, 1.0);
    assert_eq!(rig.heard().gas, 1.0);
    rig.axis(GamepadAxis::LeftStickY, 0.12);
    rig.axis(GamepadAxis::RightStickX, -0.15);
    assert_eq!((rig.heard().walk, rig.heard().look), (Vec2::ZERO, Vec2::ZERO));
    rig.axis(GamepadAxis::LeftStickY, 1.0);
    rig.axis(GamepadAxis::RightStickX, -0.6);
    assert_eq!(rig.heard().walk, Vec2::Y);
    let look = rig.heard().look;
    assert!(look.x < -0.4 && look.x > -0.6 && look.y == 0.0, "{look}");
}

#[test]
fn a_button_held_across_the_menu_or_the_seat_does_nothing_until_let_go() {
    use GamepadButton as B;
    let mut rig = Rig::new();
    rig.app.insert_resource(State::new(PlayState::Overlay));
    rig.button(B::South, 1.0);
    rig.axis(GamepadAxis::LeftStickY, 1.0);
    assert_eq!((rig.heard().pressed.clone(), rig.heard().walk), (vec![], Vec2::ZERO), "under the menu");
    rig.app.insert_resource(State::new(PlayState::Running));
    rig.app.update();
    assert_eq!(rig.heard().pressed, [], "the press that shut the menu does not jump");
    assert_eq!(rig.heard().walk, Vec2::Y, "the stick is a stick");
    rig.button(B::South, 0.0);
    rig.button(B::South, 1.0);
    assert_eq!(rig.heard().pressed, [Action::Jump]);
    rig.button(B::South, 0.0);
    // The trigger that got in is not throttle until it is pulled again.
    rig.at_the_wheel(false);
    rig.button(B::RightTrigger2, 1.0);
    rig.at_the_wheel(true);
    assert_eq!(rig.heard().gas, 0.0);
    rig.button(B::RightTrigger2, 0.3);
    assert_eq!(rig.heard().gas, 0.0, "not let go yet");
    rig.button(B::RightTrigger2, 0.0);
    rig.button(B::RightTrigger2, 1.0);
    assert_eq!(rig.heard().gas, 1.0);
}

#[test]
fn with_select_held_the_d_pad_is_the_editor_s_and_a_press_takes_the_view_back() {
    use GamepadButton as B;
    let mut rig = Rig::new();
    rig.button(B::Select, 1.0);
    rig.button(B::DPadDown, 1.0);
    assert_eq!(rig.heard().pressed, []);
    rig.button(B::DPadDown, 0.0);
    rig.button(B::Select, 0.0);
    rig.app.world_mut().spawn((Window::default(), PrimaryWindow));
    rig.app.insert_resource(LookCaptureState { captured: false, menu_open: false, ..default() });
    rig.button(B::South, 1.0);
    assert!(rig.app.world().resource::<LookCaptureState>().captured, "the view is taken back");
    assert_eq!(rig.heard().pressed, [], "and the press is spent on it");
    rig.button(B::South, 0.0);
    rig.button(B::South, 1.0);
    assert_eq!(rig.heard().pressed, [Action::Jump]);
}

#[test]
fn the_names_follow_the_device_used_last() {
    let mut rig = Rig::new();
    let on_pad = |rig: &Rig| rig.app.world().resource::<PadState>().last_used;
    assert!(!on_pad(&rig));
    rig.button(GamepadButton::South, 1.0);
    rig.button(GamepadButton::South, 0.0);
    assert!(on_pad(&rig));
    let window = rig.app.world_mut().spawn_empty().id();
    rig.app.world_mut().write_message(bevy::input::keyboard::KeyboardInput {
        key_code: KeyCode::KeyW,
        logical_key: bevy::input::keyboard::Key::Dead(None),
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window,
    });
    rig.app.update();
    assert!(!on_pad(&rig));
    assert!(rig.heard().pressed.contains(&Action::Forward), "and the key is heard as before");
}
