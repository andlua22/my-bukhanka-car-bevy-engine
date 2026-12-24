//! What the hands on the keys, the mouse and a gamepad can do, by name: the actions, what is bound
//! to each, and the one place that reads them.
//!
//! Fixed, and so never bindable: Esc, Tab, F8, F9, a pad's Start and Select, the keys and buttons
//! that move about the menus, and the two sticks.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::engine_sim::EngineSimState;
use super::i18n::{Arg, Loc, LocKey, Msg};
use super::player::LookCaptureState;
use super::settings::GameSettings;
use super::state::{AppState, PlayState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Input {
    Key(KeyCode),
    Mouse(MouseButton),
    Pad(GamepadButton),
}

/// Keys and mouse buttons are bound apart from a pad's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Device {
    Keys,
    Pad,
}

/// Where an action is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Foot,
    Cab,
    Both,
}

impl Context {
    pub fn meets(self, other: Self) -> bool {
        self == Self::Both || other == Self::Both || self == other
    }
}

impl Input {
    pub fn device(self) -> Device {
        match self {
            Self::Pad(_) => Device::Pad,
            _ => Device::Keys,
        }
    }
}

macro_rules! actions {
    ($($name:ident, $token:literal, $context:ident, $label:ident, [$($key:expr),*], [$($pad:ident),*];)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Action {
            $($name),+
        }

        impl Action {
            pub const ALL: &[Action] = &[$(Action::$name),+];

            /// As the settings file and the texts' `{@..}` write it.
            pub fn token(self) -> &'static str {
                match self {
                    $(Self::$name => $token),+
                }
            }

            pub fn label(self) -> LocKey {
                match self {
                    $(Self::$name => LocKey::$label),+
                }
            }

            fn home(self) -> Context {
                match self {
                    $(Self::$name => Context::$context),+
                }
            }

            pub fn defaults(self, device: Device) -> &'static [Input] {
                use Input::{Key, Mouse};
                match (self, device) {
                    $((Self::$name, Device::Keys) => &[$($key),*],
                    (Self::$name, Device::Pad) => &[$(Input::Pad(GamepadButton::$pad)),*],)+
                }
            }
        }
    };
}

actions! {
    Forward, "forward", Foot, ActForward, [Key(KeyCode::KeyW)], [];
    Back, "back", Foot, ActBack, [Key(KeyCode::KeyS)], [];
    Left, "left", Foot, ActLeft, [Key(KeyCode::KeyA)], [];
    Right, "right", Foot, ActRight, [Key(KeyCode::KeyD)], [];
    Run, "run", Foot, ActRun, [Key(KeyCode::ShiftLeft)], [LeftThumb];
    Jump, "jump", Foot, ActJump, [Key(KeyCode::Space)], [South];
    Crouch, "crouch", Foot, ActCrouch, [Key(KeyCode::KeyC), Key(KeyCode::ControlLeft)], [East];
    LookUp, "lookup", Foot, ActLookUp, [Key(KeyCode::ArrowUp)], [];
    LookDown, "lookdown", Foot, ActLookDown, [Key(KeyCode::ArrowDown)], [];
    LookLeft, "lookleft", Foot, ActLookLeft, [Key(KeyCode::ArrowLeft)], [];
    LookRight, "lookright", Foot, ActLookRight, [Key(KeyCode::ArrowRight)], [];
    Zoom, "zoom", Foot, ActCloser, [Mouse(MouseButton::Right)], [LeftTrigger2];
    Use, "use", Foot, ActUse, [Key(KeyCode::KeyE), Mouse(MouseButton::Left)], [RightTrigger2];
    Pour, "pour", Foot, ActPour, [Key(KeyCode::KeyR), Mouse(MouseButton::Left)], [RightTrigger2];
    Loosen, "loosen", Foot, ActLoosen, [Key(KeyCode::ShiftLeft), Key(KeyCode::ShiftRight)], [LeftTrigger];
    Modifier, "modifier", Both, ActModifier, [Key(KeyCode::ShiftLeft)], [LeftTrigger];
    Drop, "drop", Foot, ActDrop, [Key(KeyCode::KeyQ)], [West];
    Pack, "pack", Foot, ActPack, [Key(KeyCode::KeyF)], [North];
    Backpack, "backpack", Foot, ActBackpack, [Key(KeyCode::KeyB)], [DPadUp];
    Jack, "jack", Foot, ActJack, [Key(KeyCode::KeyG)], [DPadDown];
    SocketOff, "socketoff", Foot, ActSocket, [Key(KeyCode::KeyH)], [DPadLeft];
    Lights, "lights", Both, ActLights, [Key(KeyCode::KeyL)], [RightThumb];
    Gas, "gas", Cab, ActGas, [Key(KeyCode::KeyW), Key(KeyCode::ArrowUp)], [RightTrigger2];
    Brake, "brake", Cab, ActBrake, [Key(KeyCode::KeyS), Key(KeyCode::ArrowDown)], [LeftTrigger2];
    SteerLeft, "steerleft", Cab, ActSteerLeft, [Key(KeyCode::KeyA), Key(KeyCode::ArrowLeft)], [];
    SteerRight, "steerright", Cab, ActSteerRight, [Key(KeyCode::KeyD), Key(KeyCode::ArrowRight)], [];
    Clutch, "clutch", Cab, ActClutch, [Key(KeyCode::ShiftLeft)], [LeftTrigger];
    GearUp, "gearup", Cab, ActGearUp, [Key(KeyCode::KeyE)], [RightTrigger];
    GearDown, "geardown", Cab, ActGearDown, [Key(KeyCode::KeyQ)], [West];
    Ignition, "ignition", Cab, ActIgnition, [Key(KeyCode::KeyI)], [DPadUp];
    Starter, "starter", Cab, ActStarter, [Key(KeyCode::KeyX)], [DPadDown];
    DriveMode, "drivemode", Cab, ActDriveMode, [Key(KeyCode::KeyT)], [DPadRight];
    TankValve, "tank", Cab, ActTank, [Key(KeyCode::KeyV)], [DPadLeft];
    Handbrake, "handbrake", Cab, ActHandbrake, [Key(KeyCode::Space)], [East];
    ChokeOut, "chokeout", Cab, ActChokeOut, [Key(KeyCode::KeyC)], [];
    ChokeIn, "chokein", Cab, ActChokeIn, [Key(KeyCode::KeyZ)], [];
    CabUse, "cabuse", Cab, ActCabSwitches, [Mouse(MouseButton::Left)], [South];
    CabExit, "cabexit", Cab, ActGetOut, [Key(KeyCode::KeyF)], [North];
    CabZoom, "cabzoom", Cab, ActCabCloser, [Mouse(MouseButton::Right)], [LeftThumb];
}

impl Action {
    /// `H` takes a socket off at the wheel as well; a pad's button for it has other work there.
    pub fn context(self, device: Device) -> Context {
        match (self, device) {
            (Self::SocketOff, Device::Keys) => Context::Both,
            _ => self.home(),
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.token() == token)
    }

    /// Pairs that are meant to be on one button: what is held tells them apart.
    fn shares(self, other: Self) -> bool {
        let shift = |a| matches!(a, Self::Run | Self::Modifier | Self::Loosen);
        (shift(self) && shift(other))
            || matches!(
                (self, other),
                (Self::Clutch, Self::Modifier)
                    | (Self::Modifier, Self::Clutch)
                    | (Self::Use, Self::Pour)
                    | (Self::Pour, Self::Use)
            )
    }

    /// Whether one button must not be both.
    fn meets(self, other: Self, device: Device) -> bool {
        self != other && self.context(device).meets(other.context(device)) && !self.shares(other)
    }
}

const BINDABLE_KEYS: &[KeyCode] = {
    use KeyCode::*;
    &[
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6,
        Digit7, Digit8, Digit9, F1, F2, F3, F4, F5, F6, F7, F10, F11, F12, ShiftLeft, ShiftRight, ControlLeft,
        ControlRight, AltLeft, AltRight, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Space, Enter, Backspace, Delete,
        Insert, Home, End, PageUp, PageDown, CapsLock, Minus, Equal, BracketLeft, BracketRight, Backslash, Semicolon,
        Quote, Backquote, Comma, Period, Slash, IntlBackslash, Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5,
        Numpad6, Numpad7, Numpad8, Numpad9, NumpadAdd, NumpadSubtract, NumpadMultiply, NumpadDivide, NumpadDecimal,
        NumpadEnter,
    ]
};

const BINDABLE_MOUSE: [MouseButton; 5] =
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::Back, MouseButton::Forward];

const BINDABLE_PAD: [GamepadButton; 16] = {
    use GamepadButton::*;
    [
        South, East, North, West, C, Z, LeftTrigger, LeftTrigger2, RightTrigger, RightTrigger2, LeftThumb, RightThumb,
        DPadUp, DPadDown, DPadLeft, DPadRight,
    ]
};

/// Whether a player may put an action on this.
pub fn bindable(input: Input) -> bool {
    match input {
        Input::Key(key) => BINDABLE_KEYS.contains(&key),
        Input::Mouse(button) => BINDABLE_MOUSE.contains(&button),
        Input::Pad(button) => BINDABLE_PAD.contains(&button),
    }
}

/// As the settings file writes it.
fn stored_name(input: Input) -> String {
    match input {
        Input::Key(key) => format!("{key:?}"),
        Input::Mouse(button) => format!("Mouse{button:?}"),
        Input::Pad(button) => format!("{button:?}"),
    }
}

fn from_stored(device: Device, name: &str) -> Option<Input> {
    let is = |input: &Input| stored_name(*input) == name;
    match device {
        Device::Keys => BINDABLE_KEYS
            .iter()
            .map(|&k| Input::Key(k))
            .chain(BINDABLE_MOUSE.map(Input::Mouse))
            .find(is),
        Device::Pad => BINDABLE_PAD.map(Input::Pad).into_iter().find(is),
    }
}

/// What is on each action. Never two actions that meet on one button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    keys: Vec<Vec<Input>>,
    pad: Vec<Vec<Input>>,
}

impl Default for Bindings {
    fn default() -> Self {
        let of = |device| Action::ALL.iter().map(|a| a.defaults(device).to_vec()).collect();
        Self { keys: of(Device::Keys), pad: of(Device::Pad) }
    }
}

/// What a new binding cost the others.
#[derive(Debug, Default, PartialEq)]
pub struct Taken {
    /// Those that had the button and have it no longer.
    pub from: Vec<Action>,
    /// Those of them that are left with none.
    pub bare: Vec<Action>,
}

impl Bindings {
    pub fn of(&self, action: Action, device: Device) -> &[Input] {
        match device {
            Device::Keys => &self.keys[action as usize],
            Device::Pad => &self.pad[action as usize],
        }
    }

    fn slot(&mut self, action: Action, device: Device) -> &mut Vec<Input> {
        match device {
            Device::Keys => &mut self.keys[action as usize],
            Device::Pad => &mut self.pad[action as usize],
        }
    }

    /// Whether an action that meets this one has the button.
    fn held_against(&self, action: Action, input: Input) -> bool {
        let device = input.device();
        Action::ALL.iter().any(|&other| action.meets(other, device) && self.of(other, device).contains(&input))
    }

    /// Puts the action on this button alone. An action that meets it loses the button, and if that
    /// was all it had, it gets what this one had before, where that is free.
    pub fn bind(&mut self, action: Action, input: Input) -> Taken {
        let mut taken = Taken::default();
        if !bindable(input) {
            return taken;
        }
        let device = input.device();
        let before = std::mem::replace(self.slot(action, device), vec![input]);
        for &other in Action::ALL {
            if !action.meets(other, device) || !self.of(other, device).contains(&input) {
                continue;
            }
            self.slot(other, device).retain(|&i| i != input);
            taken.from.push(other);
            if self.of(other, device).is_empty() {
                for &old in &before {
                    if !self.held_against(other, old) {
                        self.slot(other, device).push(old);
                    }
                }
                if self.of(other, device).is_empty() {
                    taken.bare.push(other);
                }
            }
        }
        taken
    }

    /// The pairs of actions that are on one button and may not be.
    pub fn clashes(&self) -> Vec<(Action, Action, Input)> {
        let mut found = Vec::new();
        for device in [Device::Keys, Device::Pad] {
            for (i, &a) in Action::ALL.iter().enumerate() {
                for &b in &Action::ALL[i + 1..] {
                    if a.meets(b, device) {
                        let both = self.of(a, device).iter().filter(|x| self.of(b, device).contains(x));
                        found.extend(both.map(|&x| (a, b, x)));
                    }
                }
            }
        }
        found
    }

    /// From what a file says, which may be anything: what is not understood stays at its default.
    fn from_value(value: &ron::Value) -> Self {
        let mut bindings = Self::default();
        let field = |value: &ron::Value, name: &str| match value {
            ron::Value::Map(map) => map
                .iter()
                .find(|(k, _)| matches!(k, ron::Value::String(k) if k == name))
                .map(|(_, v)| v.clone()),
            _ => None,
        };
        for (device, name) in [(Device::Keys, "keys"), (Device::Pad, "pad")] {
            let Some(map) = field(value, name) else { continue };
            for &action in Action::ALL {
                let Some(said) = field(&map, action.token()) else { continue };
                let inputs = match &said {
                    ron::Value::Seq(names) => names
                        .iter()
                        .map(|n| match n {
                            ron::Value::String(n) => from_stored(device, n),
                            _ => None,
                        })
                        .collect::<Option<Vec<_>>>(),
                    _ => None,
                };
                match inputs {
                    Some(inputs) => *bindings.slot(action, device) = inputs,
                    None => warn!("settings: the binding of {} is not understood: its default", action.token()),
                }
            }
        }
        // A file written by hand may put two on one button. The defaults never do.
        while let Some((a, b, input)) = bindings.clashes().into_iter().next() {
            let device = input.device();
            warn!("settings: {} and {} are on one button: their defaults", a.token(), b.token());
            for action in [a, b] {
                *bindings.slot(action, device) = action.defaults(device).to_vec();
            }
        }
        bindings
    }
}

/// Only what differs from the defaults, so that a default changed later is followed.
#[derive(Serialize)]
struct Stored {
    keys: BTreeMap<&'static str, Vec<String>>,
    pad: BTreeMap<&'static str, Vec<String>>,
}

impl Serialize for Bindings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let changed = |device| {
            Action::ALL
                .iter()
                .filter(|&&a| self.of(a, device) != a.defaults(device))
                .map(|&a| (a.token(), self.of(a, device).iter().map(|&i| stored_name(i)).collect()))
                .collect()
        };
        Stored { keys: changed(Device::Keys), pad: changed(Device::Pad) }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Bindings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ron::Value::deserialize(deserializer).map(|value| Self::from_value(&value))
    }
}

// What a button is called.

/// The name of a key or a button: what is printed on it, or a word of the language.
pub fn shown(input: Input) -> Msg {
    let printed = |text: &str| LocKey::Plain.with(text);
    match input {
        Input::Mouse(button) => match button {
            MouseButton::Left => LocKey::KeyMouseLeft.into(),
            MouseButton::Right => LocKey::KeyMouseRight.into(),
            MouseButton::Middle => LocKey::KeyMouseMiddle.into(),
            MouseButton::Back => LocKey::KeyMouseBack.into(),
            _ => LocKey::KeyMouseForward.into(),
        },
        Input::Pad(button) => match button {
            GamepadButton::South => printed("A"),
            GamepadButton::East => printed("B"),
            GamepadButton::North => printed("Y"),
            GamepadButton::West => printed("X"),
            GamepadButton::LeftTrigger => printed("LB"),
            GamepadButton::LeftTrigger2 => printed("LT"),
            GamepadButton::RightTrigger => printed("RB"),
            GamepadButton::RightTrigger2 => printed("RT"),
            GamepadButton::LeftThumb => printed("L3"),
            GamepadButton::RightThumb => printed("R3"),
            GamepadButton::DPadUp => LocKey::KeyPadUp.into(),
            GamepadButton::DPadDown => LocKey::KeyPadDown.into(),
            GamepadButton::DPadLeft => LocKey::KeyPadLeft.into(),
            GamepadButton::DPadRight => LocKey::KeyPadRight.into(),
            other => printed(&format!("{other:?}")),
        },
        Input::Key(key) => match key {
            KeyCode::Space => LocKey::KeySpace.into(),
            KeyCode::ArrowUp => LocKey::KeyArrowUp.into(),
            KeyCode::ArrowDown => LocKey::KeyArrowDown.into(),
            KeyCode::ArrowLeft => LocKey::KeyArrowLeft.into(),
            KeyCode::ArrowRight => LocKey::KeyArrowRight.into(),
            KeyCode::ShiftLeft => printed("Shift"),
            KeyCode::ControlLeft => printed("Ctrl"),
            KeyCode::AltLeft => printed("Alt"),
            KeyCode::ShiftRight => LocKey::KeyRightOf.with("Shift"),
            KeyCode::ControlRight => LocKey::KeyRightOf.with("Ctrl"),
            KeyCode::AltRight => LocKey::KeyRightOf.with("Alt"),
            KeyCode::Minus => printed("-"),
            KeyCode::Equal => printed("="),
            KeyCode::BracketLeft => printed("["),
            KeyCode::BracketRight => printed("]"),
            KeyCode::Backslash => printed("\\"),
            KeyCode::Semicolon => printed(";"),
            KeyCode::Quote => printed("'"),
            KeyCode::Backquote => printed("`"),
            KeyCode::Comma => printed(","),
            KeyCode::Period => printed("."),
            KeyCode::Slash => printed("/"),
            KeyCode::IntlBackslash => printed("<>"),
            KeyCode::NumpadAdd => printed("Num +"),
            KeyCode::NumpadSubtract => printed("Num -"),
            KeyCode::NumpadMultiply => printed("Num *"),
            KeyCode::NumpadDivide => printed("Num /"),
            KeyCode::NumpadDecimal => printed("Num ."),
            KeyCode::NumpadEnter => printed("Num Enter"),
            other => {
                let name = format!("{other:?}");
                let short = name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit"));
                match (short, name.strip_prefix("Numpad")) {
                    (Some(short), _) => printed(short),
                    (None, Some(n)) => printed(&format!("Num {n}")),
                    _ => printed(&name),
                }
            }
        },
    }
}

/// Several ways to do one thing: "E / LMB".
fn either(names: impl IntoIterator<Item = Msg>) -> Msg {
    let mut names = names.into_iter();
    let Some(first) = names.next() else { return LocKey::KeyNone.into() };
    names.fold(first, |all, next| LocKey::KeyOr.with(all).with(next))
}

/// Everything that is on an action.
pub fn names_of(bindings: &Bindings, action: Action, device: Device) -> Msg {
    either(bindings.of(action, device).iter().map(|&i| shown(i)))
}

/// The tokens that stand for more than one action, or for a button that cannot be bound.
pub const COMPOSITE_TOKENS: [&str; 9] =
    ["move", "look", "steer", "drive", "menu", "settings", "close", "editor", "scroll"];

/// What `{@..}` in a text is filled from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hints {
    pub bindings: Bindings,
    /// A pad was used last: its buttons are the ones named.
    pub pad: bool,
    /// The player is at the wheel, where using is another action.
    pub seated: bool,
}

impl Hints {
    fn device(&self) -> Device {
        if self.pad { Device::Pad } else { Device::Keys }
    }

    /// What is on the action, on the device in the hands. A pad with nothing for it is answered with
    /// the keys.
    fn inputs(&self, action: Action) -> &[Input] {
        let here = self.bindings.of(action, self.device());
        if here.is_empty() { self.bindings.of(action, Device::Keys) } else { here }
    }

    fn all(&self, action: Action) -> Msg {
        either(self.inputs(action).iter().map(|&i| shown(i)))
    }

    fn first(&self, action: Action) -> Msg {
        either(self.inputs(action).first().map(|&i| shown(i)))
    }

    /// The keys of these are all as they came.
    fn untouched(&self, actions: &[Action]) -> bool {
        actions.iter().all(|&a| self.bindings.of(a, Device::Keys) == a.defaults(Device::Keys))
    }

    /// `name`, `name.1` (the first button only) or `name.mouse` (the mouse button, if it has one).
    /// `name.foot` is the walker's even from the seat.
    pub fn say(&self, token: &str) -> Option<Msg> {
        use Action::*;
        let mut words = token.split('.');
        let name = words.next()?;
        let mut which = words.next().unwrap_or_default();
        let foot = which == "foot";
        if foot {
            which = words.next().unwrap_or_default();
        }
        let pick = |pad: Msg, keys: Msg| if self.pad { pad } else { keys };
        let printed = |text: &str| Msg::from(LocKey::Plain.with(text));
        let firsts = |actions: [Action; 4]| either(actions.map(|a| self.first(a)));
        let composite = match name {
            "move" => Some(pick(
                LocKey::KeyLeftStick.into(),
                if self.untouched(&[Forward, Left, Back, Right]) { printed("WASD") } else { firsts([Forward, Left, Back, Right]) },
            )),
            "look" => Some(pick(
                LocKey::KeyRightStick.into(),
                if self.untouched(&[LookUp, LookDown, LookLeft, LookRight]) {
                    LocKey::KeyMouseArrows.into()
                } else {
                    LocKey::KeyMouseAnd.with(firsts([LookUp, LookDown, LookLeft, LookRight]))
                },
            )),
            "steer" => Some(pick(
                LocKey::KeyLeftStick.into(),
                LocKey::KeyPair.with(self.all(SteerLeft)).with(self.all(SteerRight)),
            )),
            "drive" => Some(pick(
                LocKey::KeyPair.with(either([self.first(Gas), self.first(Brake)])).with(LocKey::KeyLeftStick),
                if self.untouched(&[Gas, Brake, SteerLeft, SteerRight]) {
                    printed("WASD")
                } else {
                    firsts([Gas, SteerLeft, Brake, SteerRight])
                },
            )),
            "menu" => Some(pick(printed("Start"), printed("Tab"))),
            "settings" => Some(pick(printed("Start"), printed("Esc"))),
            "close" => Some(pick(printed("B / Start"), printed("Tab / Esc"))),
            "editor" => Some(pick(LocKey::KeyPadEditor.into(), printed("F9"))),
            "scroll" => Some(pick(LocKey::KeyPadScroll.into(), LocKey::KeyWheel.into())),
            _ => None,
        };
        if composite.is_some() {
            return composite;
        }
        let action = match (Action::from_token(name)?, self.seated && !foot) {
            (Use, true) => CabUse,
            (Zoom, true) => CabZoom,
            (action, _) => action,
        };
        Some(match which {
            "" => self.all(action),
            "1" => self.first(action),
            "mouse" => {
                let inputs = self.inputs(action);
                let mouse = inputs.iter().find(|i| matches!(i, Input::Mouse(_)));
                either(mouse.or_else(|| inputs.first()).map(|&i| shown(i)))
            }
            _ => return None,
        })
    }
}

// Reading the hands.

/// How far a stick has to be pushed to mean anything, and a trigger to count as held.
pub const STICK_DEAD: f32 = 0.18;
const TRIGGER_DEAD: f32 = 0.05;
const ENGAGED: f32 = 0.1;

/// What has to be remembered of a pad from one frame to the next.
#[derive(Resource, Debug, Default)]
pub struct PadState {
    /// Buttons that were down when the game stopped or started listening, or the seat was taken or
    /// left: they do nothing until they are let go.
    latched: HashSet<GamepadButton>,
    /// The game hears the pad: in play, the view held, no editor open.
    live: bool,
    driving: bool,
    /// A pad was used after the keys and the mouse.
    pub last_used: bool,
}

/// The stick past its dead ring, its length from 0 to 1.
pub fn past_dead(stick: Vec2) -> Vec2 {
    let length = stick.length();
    if length <= STICK_DEAD {
        return Vec2::ZERO;
    }
    stick / length * ((length - STICK_DEAD) / (1.0 - STICK_DEAD)).min(1.0)
}

#[allow(clippy::too_many_arguments)]
fn watch_pads(
    pads: Query<&Gamepad>,
    mut state: ResMut<PadState>,
    app: Option<Res<State<AppState>>>,
    play: Option<Res<State<PlayState>>>,
    sim: Option<Res<EngineSimState>>,
    capture: Option<ResMut<LookCaptureState>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut keys: MessageReader<KeyboardInput>,
    mut clicks: MessageReader<MouseButtonInput>,
    mut motion: MessageReader<MouseMotion>,
) {
    let engaged: HashSet<GamepadButton> = pads
        .iter()
        .flat_map(|pad| {
            BINDABLE_PAD.into_iter().filter(|&b| pad.pressed(b) || pad.get(b).is_some_and(|v| v > ENGAGED))
        })
        .collect();
    let pressed = pads.iter().any(|p| p.get_just_pressed().next().is_some());
    let in_play = app.is_none_or(|s| *s.get() == AppState::InGame)
        && play.is_none_or(|s| *s.get() == PlayState::Running)
        && !bevy_atmos::editor::open();

    let mut held = true;
    if let Some(mut capture) = capture {
        held = capture.captured && !capture.menu_open;
        // After the window was left, a pad's button takes the view back as a click does.
        if in_play && pressed && !capture.captured && !capture.menu_open && window.single().is_ok_and(|w| w.focused) {
            capture.captured = true;
        }
    }
    let driving = sim.is_some_and(|s| s.driving_mode);
    let flipped = driving != state.driving;
    state.live = in_play && held;
    state.driving = driving;
    if !state.live || flipped {
        state.latched = engaged;
    } else {
        state.latched.retain(|b| engaged.contains(b));
    }

    let typed = keys.read().filter(|k| k.state.is_pressed()).count() > 0;
    let clicked = clicks.read().filter(|c| c.state.is_pressed()).count() > 0;
    let moved = motion.read().map(|m| m.delta.length()).sum::<f32>() > 2.0;
    let on_pad = pressed
        || pads.iter().any(|p| {
            past_dead(p.left_stick()) != Vec2::ZERO || past_dead(p.right_stick()) != Vec2::ZERO
        });
    let now = if on_pad { true } else { state.last_used && !(typed || clicked || moved) };
    if state.last_used != now {
        state.last_used = now;
    }
}

static DEFAULTS: LazyLock<Bindings> = LazyLock::new(Bindings::default);

/// The actions as they stand now. Keys and mouse are read where the game has always read them, so
/// that outside play they are silent (`state::mute_game_input`).
#[derive(SystemParam)]
pub struct Actions<'w, 's> {
    keys: Option<Res<'w, ButtonInput<KeyCode>>>,
    mouse: Option<Res<'w, ButtonInput<MouseButton>>>,
    pads: Query<'w, 's, &'static Gamepad>,
    settings: Option<Res<'w, GameSettings>>,
    state: Option<Res<'w, PadState>>,
}

impl Actions<'_, '_> {
    fn bindings(&self) -> &Bindings {
        self.settings.as_ref().map_or(&DEFAULTS, |s| &s.bindings)
    }

    /// Whether any key or mouse button of the action answers to what is asked of it.
    fn typed(
        &self,
        action: Action,
        down: impl Fn(&ButtonInput<KeyCode>, KeyCode) -> bool,
        click: impl Fn(&ButtonInput<MouseButton>, MouseButton) -> bool,
    ) -> bool {
        self.bindings().of(action, Device::Keys).iter().any(|&input| match input {
            Input::Key(key) => self.keys.as_ref().is_some_and(|k| down(k, key)),
            Input::Mouse(button) => self.mouse.as_ref().is_some_and(|m| click(m, button)),
            Input::Pad(_) => false,
        })
    }

    /// The pad buttons of an action that is heard where the player is.
    fn buttons(&self, action: Action) -> impl Iterator<Item = GamepadButton> + '_ {
        let heard = self.state.as_ref().is_none_or(|s| {
            let here = if s.driving { Context::Cab } else { Context::Foot };
            s.live && action.context(Device::Pad).meets(here)
        });
        self.bindings()
            .of(action, Device::Pad)
            .iter()
            .filter_map(move |&input| match input {
                Input::Pad(b) if heard && self.state.as_ref().is_none_or(|s| !s.latched.contains(&b)) => Some(b),
                _ => None,
            })
    }

    /// Each such button on each pad. With Select held the d-pad is the editor's chord.
    fn on_pads(&self, action: Action) -> impl Iterator<Item = (&Gamepad, GamepadButton)> + '_ {
        self.pads.iter().flat_map(move |pad| {
            self.buttons(action)
                .filter(move |b| {
                    let cross = matches!(
                        b,
                        GamepadButton::DPadUp | GamepadButton::DPadDown | GamepadButton::DPadLeft | GamepadButton::DPadRight
                    );
                    !(cross && pad.pressed(GamepadButton::Select))
                })
                .map(move |b| (pad, b))
        })
    }

    pub fn pressed(&self, action: Action) -> bool {
        self.typed(action, |k, key| k.pressed(key), |m, b| m.pressed(b))
            || self.on_pads(action).any(|(pad, b)| pad.pressed(b))
    }

    pub fn just_pressed(&self, action: Action) -> bool {
        self.typed(action, |k, key| k.just_pressed(key), |m, b| m.just_pressed(b))
            || self.on_pads(action).any(|(pad, b)| pad.just_pressed(b))
    }

    /// 0 to 1: a key is all or nothing, a trigger is as far as it is pulled.
    pub fn value(&self, action: Action) -> f32 {
        if self.typed(action, |k, key| k.pressed(key), |m, b| m.pressed(b)) {
            return 1.0;
        }
        self.on_pads(action)
            .filter_map(|(pad, b)| pad.get(b))
            .filter(|&v| v > TRIGGER_DEAD)
            .fold(0.0, f32::max)
            .min(1.0)
    }

    fn stick(&self, of: impl Fn(&Gamepad) -> Vec2) -> Vec2 {
        if !self.state.as_ref().is_none_or(|s| s.live) {
            return Vec2::ZERO;
        }
        self.pads.iter().map(|p| past_dead(of(p))).find(|&s| s != Vec2::ZERO).unwrap_or(Vec2::ZERO)
    }

    /// Walking and steering: right is +x, forward +y.
    pub fn left_stick(&self) -> Vec2 {
        self.stick(Gamepad::left_stick)
    }

    /// Looking: right is +x, up +y.
    pub fn right_stick(&self) -> Vec2 {
        self.stick(Gamepad::right_stick)
    }
}

/// The texts that name a button follow the bindings, the device and the seat.
fn follow_hints(
    settings: Option<Res<GameSettings>>,
    state: Res<PadState>,
    sim: Option<Res<EngineSimState>>,
    loc: Option<ResMut<Loc>>,
) {
    let Some(mut loc) = loc else { return };
    let bindings = settings.as_ref().map_or(&*DEFAULTS, |s| &s.bindings);
    let seated = sim.is_some_and(|s| s.driving_mode);
    if loc.hints.pad != state.last_used || loc.hints.seated != seated || loc.hints.bindings != *bindings {
        loc.hints = Hints { bindings: bindings.clone(), pad: state.last_used, seated };
    }
}

/// The pad's memory is brought up to date here; what reads the actions runs after.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WatchPads;

pub struct ActionsPlugin;

impl Plugin for ActionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PadState>()
            .add_systems(PreUpdate, watch_pads.in_set(WatchPads).after(InputSystems))
            .add_systems(PostUpdate, follow_hints.before(super::ui::theme::DrawTexts));
    }
}

/// A list of actions, as words.
pub fn action_list(actions: &[Action]) -> Arg {
    Arg::List(actions.iter().map(|a| Arg::Msg(Box::new(a.label().into()))).collect())
}
