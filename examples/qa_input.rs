//! Runs the real game for the gamepad and the rebindable keys, in two parts.
//!
//! `pad`: by a made-up gamepad alone, from the main menu: starts a game, walks, looks with the stick,
//! picks up the wheel wrench, slackens and tightens a wheel nut, gets in, starts the engine, drives
//! and brakes, gets out, opens the controls page, binds a button and takes it back, and quits.
//!
//! `keys`: the controls page by the keys and the pointer, in both languages: a new key, a key taken
//! from another action, a fixed key, cancelling, resetting, and the new key used in the game.
//!
//! `cargo run --example qa_input -- OUT_DIR pad|keys`
//!
//! The settings and the save are kept in `OUT_DIR`. Nothing of the desk's keyboard, pointer or
//! gamepads reaches the game. A player is put where a part of the run starts; from there on it is
//! the game's own input that does everything.

use std::collections::VecDeque;
use std::path::Path;

use avian3d::prelude::{LinearVelocity, Position};
use bevy::ecs::message::MessageUpdateSystems;
use bevy::input::ButtonState;
use bevy::input::gamepad::{
    GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent,
    RawGamepadEvent,
};
use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::input_focus::InputFocus;
use bevy::picking::PickingSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::{Button, Slider};
use bevy::window::{CursorMoved, PresentMode, PrimaryWindow, WindowEvent, WindowFocused};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::BoltSocket;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, LocKey};
use my_golf_4_car::bukhanka::input::{Action, Device, Input, PadState};
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractKind, InteractionTarget};
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, PlayerCamera};
use my_golf_4_car::bukhanka::settings::{GameSettings, SettingsFile};
use my_golf_4_car::bukhanka::state::{AppState, PlayState};
use my_golf_4_car::bukhanka::ui::controls::{Binding, ControlsPage, PageButton};
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;
use my_golf_4_car::bukhanka::ui::overlay::{Tab, TabButton};
use my_golf_4_car::bukhanka::ui::settings_panel::Control;
use my_golf_4_car::bukhanka::ui::theme::Tr;

#[path = "qa_ui_parts/own_folder.rs"]
mod own_folder;

/// Atmos makes its cloud noise for about 12 s after start.
const WARMUP_S: f32 = 14.0;
const WATCHDOG_S: f32 = 400.0;

type Act = Box<dyn FnMut(&mut World) + Send + Sync>;
type Ready = Box<dyn FnMut(&mut World) -> bool + Send + Sync>;
type Find = Box<dyn Fn(&mut World) -> Option<Entity> + Send + Sync>;

enum Step {
    Frames(u32),
    Seconds(f32),
    Do(Act),
    Until(&'static str, f32, Ready),
}

#[derive(Resource, Default)]
struct Probe {
    script: VecDeque<Step>,
    frames: u32,
    since: Option<f32>,
    pad: Option<Entity>,
    out: String,
    fails: u32,
    /// The program is to end by the game's own Quit.
    quitting: bool,
}

/// The probe's own keys and pointer, on their way into the next frame.
#[derive(Resource, Default)]
struct Sent {
    keys: Vec<KeyboardInput>,
    buttons: Vec<MouseButtonInput>,
    pointer: Vec<WindowEvent>,
}

/// What comes from the desk is thrown away.
fn only_the_probe(
    mut sent: ResMut<Sent>,
    mut keys: ResMut<Messages<KeyboardInput>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut motion: ResMut<Messages<MouseMotion>>,
    mut moved: ResMut<Messages<CursorMoved>>,
    mut lost: ResMut<Messages<KeyboardFocusLost>>,
    mut focus: ResMut<Messages<WindowFocused>>,
    mut all: ResMut<Messages<WindowEvent>>,
) {
    keys.clear();
    buttons.clear();
    motion.clear();
    moved.clear();
    lost.clear();
    focus.clear();
    let rest: Vec<WindowEvent> = all
        .drain()
        .filter(|event| {
            !matches!(
                event,
                WindowEvent::KeyboardInput(_)
                    | WindowEvent::KeyboardFocusLost(_)
                    | WindowEvent::WindowFocused(_)
                    | WindowEvent::MouseButtonInput(_)
                    | WindowEvent::MouseMotion(_)
                    | WindowEvent::MouseWheel(_)
                    | WindowEvent::CursorMoved(_)
                    | WindowEvent::CursorEntered(_)
                    | WindowEvent::CursorLeft(_)
            )
        })
        .collect();
    for event in rest {
        all.write(event);
    }
    for key in std::mem::take(&mut sent.keys) {
        keys.write(key);
    }
    for button in std::mem::take(&mut sent.buttons) {
        buttons.write(button);
        all.write(WindowEvent::MouseButtonInput(button));
    }
    for event in std::mem::take(&mut sent.pointer) {
        if let WindowEvent::CursorMoved(to) = &event {
            moved.write(to.clone());
        }
        all.write(event);
    }
}

fn main() {
    let out = std::env::args().nth(1).expect("an output folder");
    let part = std::env::args().nth(2).unwrap_or_default();
    std::fs::create_dir_all(&out).expect("the output folder");
    let out = std::path::absolute(&out).expect("an output folder").display().to_string();
    // A new game is written to its slot and the settings to their file: both in the probe's folder.
    own_folder::claim(SaveSlot::default().0.as_deref());
    let settings = Path::new(&out).join("settings.ron");
    let slot = Path::new(&out).join("slot.ron");
    for path in [&settings, &slot, &slot.with_extension("ron.bak")] {
        let _ = std::fs::remove_file(path);
    }
    let script = match part.as_str() {
        "pad" => pad_script(),
        "keys" => keys_script(),
        _ => panic!("pad or keys"),
    };
    let probe = Probe { script: script.into(), out, ..default() };
    App::new()
        .insert_resource(SettingsFile(Some(settings)))
        .insert_resource(SaveSlot(Some(slot)))
        // No gamepad of the desk's: the probe's is the only one.
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(probe)
        .init_resource::<Sent>()
        .add_systems(First, only_the_probe.after(MessageUpdateSystems).before(PickingSystems::Input))
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
                w.resolution.set_scale_factor_override(Some(1.0));
                w.resolution.set(1280.0, 720.0);
                w.resize_constraints =
                    bevy::window::WindowResizeConstraints { min_width: 1280.0, max_width: 1280.0, min_height: 720.0, max_height: 720.0 };
            }
        })
        .add_systems(Update, run)
        .add_systems(Last, farewell)
        .run();
}

fn farewell(mut exit: MessageReader<AppExit>, probe: Res<Probe>) {
    if exit.read().count() == 0 {
        return;
    }
    let mut fails = probe.fails;
    if probe.quitting && probe.script.len() <= 3 {
        println!("QA ok the game's own Quit ends it");
    } else {
        println!("QA FAIL the game left with {} steps to go", probe.script.len());
        fails += 1;
    }
    println!("QA done: {fails} failures");
}

fn run(world: &mut World) {
    let now = world.resource::<Time<Real>>().elapsed_secs();
    world.resource_scope(|world, mut probe: Mut<Probe>| {
        if now > WATCHDOG_S {
            println!("QA FAIL watchdog, {} steps to go", probe.script.len());
            probe.quitting = false;
            world.write_message(AppExit::error());
            return;
        }
        loop {
            let since = *probe.since.get_or_insert(now);
            let frames = probe.frames;
            let pad = probe.pad;
            let out = probe.out.clone();
            let Some(step) = probe.script.front_mut() else { return };
            let done = match step {
                Step::Frames(n) => {
                    let n = *n;
                    probe.frames += 1;
                    frames >= n
                }
                Step::Seconds(s) => now - since >= *s,
                Step::Do(act) => {
                    world.insert_resource(Probing { pad, out, ..default() });
                    act(world);
                    true
                }
                Step::Until(what, limit, ready) => {
                    let what = *what;
                    let limit = *limit;
                    world.insert_resource(Probing { pad, out, ..default() });
                    let ok = ready(world);
                    if !ok && now - since > limit {
                        println!("QA FAIL waited in vain for {what}");
                        probe.fails += 1;
                        true
                    } else {
                        ok
                    }
                }
            };
            if let Some(said) = world.remove_resource::<Probing>() {
                probe.fails += said.fails;
                probe.pad = said.pad.or(probe.pad);
                probe.quitting |= said.quitting;
            }
            if !done {
                return;
            }
            probe.script.pop_front();
            probe.frames = 0;
            probe.since = None;
        }
    });
}

/// What a step may read and say of the probe while it runs.
#[derive(Resource, Default)]
struct Probing {
    pad: Option<Entity>,
    out: String,
    fails: u32,
    quitting: bool,
}

fn check(world: &mut World, ok: bool, what: impl Into<String>) {
    let what = what.into();
    if ok {
        println!("QA ok {what}");
    } else {
        println!("QA FAIL {what}");
        world.resource_mut::<Probing>().fails += 1;
    }
}

fn act(f: impl FnMut(&mut World) + Send + Sync + 'static) -> Step {
    Step::Do(Box::new(f))
}

fn until(what: &'static str, seconds: f32, ready: impl FnMut(&mut World) -> bool + Send + Sync + 'static) -> Step {
    Step::Until(what, seconds, Box::new(ready))
}

fn expect(what: &'static str, ok: impl Fn(&mut World) -> bool + Send + Sync + 'static) -> Step {
    act(move |world| {
        let good = ok(world);
        check(world, good, what);
    })
}

fn shot(name: &'static str) -> Vec<Step> {
    vec![
        Step::Frames(20),
        act(move |world| {
            let path = format!("{}/{name}.png", world.resource::<Probing>().out);
            world.commands().spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }),
        Step::Frames(10),
    ]
}

// The pad.

fn connect() -> Vec<Step> {
    vec![
        act(|world| {
            let pad = world.spawn_empty().id();
            let connection = GamepadConnection::Connected { name: "QA pad".to_owned(), vendor_id: None, product_id: None };
            let event = GamepadConnectionEvent::new(pad, connection);
            world.write_message(event.clone());
            world.write_message(RawGamepadEvent::Connection(event));
            world.resource_mut::<Probing>().pad = Some(pad);
        }),
        Step::Frames(5),
    ]
}

fn set_button(world: &mut World, button: GamepadButton, value: f32) {
    let Some(pad) = world.resource::<Probing>().pad else { return };
    world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, button, value)));
}

fn set_stick(world: &mut World, left: bool, to: Vec2) {
    let Some(pad) = world.resource::<Probing>().pad else { return };
    let (x, y) = if left {
        (GamepadAxis::LeftStickX, GamepadAxis::LeftStickY)
    } else {
        (GamepadAxis::RightStickX, GamepadAxis::RightStickY)
    };
    for (axis, value) in [(x, to.x), (y, to.y)] {
        world.write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(pad, axis, value)));
    }
}

fn hold(button: GamepadButton, value: f32) -> Step {
    act(move |world| set_button(world, button, value))
}

fn tap(button: GamepadButton) -> Vec<Step> {
    vec![hold(button, 1.0), Step::Frames(4), hold(button, 0.0), Step::Frames(4)]
}

// The keys and the pointer.

fn send_key(world: &mut World, code: KeyCode, down: bool) {
    let window = world.query_filtered::<Entity, With<PrimaryWindow>>().single(world).expect("a window");
    let logical_key = match code {
        KeyCode::Enter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::Tab => Key::Tab,
        KeyCode::Space => Key::Space,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        _ => Key::Dead(None),
    };
    let state = if down { ButtonState::Pressed } else { ButtonState::Released };
    let key = KeyboardInput { key_code: code, logical_key, state, text: None, repeat: false, window };
    world.resource_mut::<Sent>().keys.push(key);
}

fn key_down(code: KeyCode, down: bool) -> Step {
    act(move |world| send_key(world, code, down))
}

fn key(code: KeyCode) -> Vec<Step> {
    vec![key_down(code, true), Step::Frames(4), key_down(code, false), Step::Frames(4)]
}

fn mouse(button: MouseButton, state: ButtonState) -> Step {
    act(move |world| {
        let window = world.query_filtered::<Entity, With<PrimaryWindow>>().single(world).expect("a window");
        world.resource_mut::<Sent>().buttons.push(MouseButtonInput { button, state, window });
    })
}

fn click_button(button: MouseButton) -> Vec<Step> {
    vec![mouse(button, ButtonState::Pressed), Step::Frames(4), mouse(button, ButtonState::Released), Step::Frames(4)]
}

fn point_at(what: &'static str, find: Find) -> Vec<Step> {
    vec![
        act(move |world| {
            let Some(target) = find(world) else {
                check(world, false, format!("there is {what}"));
                return;
            };
            let window = world.query_filtered::<Entity, With<PrimaryWindow>>().single(world).expect("a window");
            let scale = world.get::<Window>(window).map_or(1.0, Window::scale_factor);
            let middle = world.get::<UiGlobalTransform>(target).map(|t| t.translation).unwrap_or_default();
            let to = CursorMoved { window, position: middle / scale, delta: None };
            world.resource_mut::<Sent>().pointer.push(WindowEvent::CursorMoved(to));
        }),
        Step::Frames(5),
    ]
}

fn click(what: &'static str, find: Find) -> Vec<Step> {
    let mut steps = point_at(what, find);
    steps.extend(click_button(MouseButton::Left));
    steps
}

// Widgets.

fn shown(world: &mut World, key: LocKey) -> Option<Entity> {
    let texts: Vec<Entity> = world
        .query::<(Entity, &Tr, &InheritedVisibility)>()
        .iter(world)
        .filter(|(_, tr, seen)| tr.0.key == key && seen.get())
        .map(|(e, ..)| e)
        .collect();
    texts.into_iter().find_map(|mut at| {
        loop {
            let e = world.entity(at);
            if e.contains::<Button>() {
                return Some(at);
            }
            at = e.get::<ChildOf>()?.parent();
        }
    })
}

/// A text of this key that is on screen, button or not.
fn shown_text(world: &mut World, key: LocKey) -> Option<Entity> {
    let mut texts = world.query::<(Entity, &Tr, &InheritedVisibility)>();
    texts.iter(world).find(|(_, tr, seen)| tr.0.key == key && seen.get()).map(|(e, ..)| e)
}

fn words(key: LocKey) -> Find {
    Box::new(move |world| shown(world, key))
}

fn having<C: Component + PartialEq + Copy>(wanted: C) -> Find {
    Box::new(move |world| world.query::<(Entity, &C)>().iter(world).find(|(_, c)| **c == wanted).map(|(e, _)| e))
}

/// Walks the focus to the widget with the d-pad or the arrows, as a player would: towards it, and
/// from a widget already passed by the way tried least.
fn walk_to(what: &'static str, by_pad: bool, find: Find) -> Step {
    const WAYS: [(GamepadButton, KeyCode, Vec2); 4] = [
        (GamepadButton::DPadUp, KeyCode::ArrowUp, Vec2::NEG_Y),
        (GamepadButton::DPadDown, KeyCode::ArrowDown, Vec2::Y),
        (GamepadButton::DPadLeft, KeyCode::ArrowLeft, Vec2::NEG_X),
        (GamepadButton::DPadRight, KeyCode::ArrowRight, Vec2::X),
    ];
    let mut tick = 0_u32;
    let mut tried: Vec<(Entity, usize)> = Vec::new();
    let mut down: Option<usize> = None;
    Step::Until(
        "the focus to get there",
        60.0,
        Box::new(move |world| {
            tick += 1;
            if tick % 4 == 3 {
                if let Some(way) = down.take() {
                    if by_pad { set_button(world, WAYS[way].0, 0.0) } else { send_key(world, WAYS[way].1, false) }
                }
                return false;
            }
            if tick % 4 != 1 {
                return false;
            }
            let Some(target) = find(world) else { return false };
            let focus = world.resource::<InputFocus>().get();
            if focus == Some(target) {
                check(world, true, format!("the focus reaches {what}"));
                return true;
            }
            let from = focus.unwrap_or(Entity::PLACEHOLDER);
            let at = |e: Entity| world.get::<UiGlobalTransform>(e).map_or(Vec2::ZERO, |t| t.translation);
            let off = (at(target) - focus.map_or(Vec2::ZERO, at)).normalize_or_zero();
            // Left and right on a slider turn it.
            let slider = focus.is_some_and(|e| world.get::<Slider>(e).is_some());
            let times = |way: usize| tried.iter().filter(|&&t| t == (from, way)).count() as f32;
            let way = (0..if slider { 2 } else { 4 })
                .min_by(|&a, &b| {
                    let cost = |w: usize| times(w) * 10.0 - off.dot(WAYS[w].2);
                    cost(a).total_cmp(&cost(b))
                })
                .expect("a way");
            tried.push((from, way));
            down = Some(way);
            if by_pad { set_button(world, WAYS[way].0, 1.0) } else { send_key(world, WAYS[way].1, true) }
            false
        }),
    )
}

// The world.

fn player_at(world: &mut World) -> Vec3 {
    world.query_filtered::<&Position, With<FirstPersonPlayer>>().single(world).expect("the player").0
}

/// Sets the player down somewhere, facing the way given.
fn put(at: Vec3, facing: Vec3) -> Step {
    act(move |world| {
        let me = world.query_filtered::<Entity, With<FirstPersonPlayer>>().single(world).expect("the player");
        let mut body = world.entity_mut(me);
        body.insert((Position(at), Transform::from_translation(at), LinearVelocity::ZERO));
        if let Some(mut player) = body.get_mut::<FirstPersonPlayer>() {
            let way = (facing - (at + Vec3::Y * 0.68)).normalize_or(Vec3::NEG_Z);
            (player.yaw, player.pitch) = ((-way.x).atan2(-way.z), way.y.asin());
        }
    })
}

/// The right stick, pushed towards the point until the game's crosshair is on what is wanted.
fn aim(
    what: &'static str,
    point: impl Fn(&mut World) -> Vec3 + Send + Sync + 'static,
    on: impl Fn(&mut World, &InteractionTarget) -> bool + Send + Sync + 'static,
) -> Step {
    let mut steady = 0;
    let mut seen = 0_u32;
    Step::Until(
        what,
        15.0,
        Box::new(move |world| {
            let target = world.resource::<InteractionTarget>().clone();
            steady = if on(world, &target) { steady + 1 } else { 0 };
            if steady > 3 {
                set_stick(world, false, Vec2::ZERO);
                check(world, true, format!("the stick brings the dot onto {what}"));
                return true;
            }
            let to = point(world);
            seen += 1;
            if seen % 200 == 199 {
                let name = target.entity.and_then(|e| world.get::<Name>(e)).map(|n| n.to_string());
                let p = world.query::<&FirstPersonPlayer>().single(world).expect("the player");
                println!("QA aim at {name:?} {:?}, yaw {:.3} pitch {:.3}, to {to:.2}", target.kind, p.yaw, p.pitch);
            }
            let eye = world.query_filtered::<&GlobalTransform, With<PlayerCamera>>().single(world).expect("an eye").translation();
            let way = (to - eye).normalize_or(Vec3::NEG_Z);
            let player = world.query::<&FirstPersonPlayer>().single(world).expect("the player");
            let turn = ((-way.x).atan2(-way.z) - player.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let lift = way.y.asin() - player.pitch;
            // Right and up of the stick; the game squares it and leaves a dead middle.
            let rate = Vec2::new(-turn * 6.0 / 2.6, lift * 6.0 / 1.8);
            let push = if turn.hypot(lift) < 0.006 {
                Vec2::ZERO
            } else {
                rate.normalize_or_zero() * (0.18 + 0.82 * rate.length().min(1.0).sqrt().max(0.12))
            };
            set_stick(world, false, push);
            false
        }),
    )
}

fn named(world: &mut World, name: &str) -> Entity {
    world.query::<(Entity, &Name)>().iter(world).find(|(_, n)| n.as_str() == name).map(|(e, _)| e).expect("the thing")
}

fn place_of(world: &mut World, e: Entity) -> Vec3 {
    world.get::<GlobalTransform>(e).expect("a place").translation()
}

/// The rear wheel on the side of the driver's door: its nuts. (The door hangs over the front one.)
fn nuts(world: &mut World) -> Vec<Entity> {
    let mut found: Vec<(Entity, Vec3)> = world
        .query::<(Entity, &BoltSocket, &GlobalTransform)>()
        .iter(world)
        .filter(|(_, b, at)| b.is_wheel_lug.is_some() && at.translation().x > 0.4 && at.translation().z < 0.0)
        .map(|(e, _, at)| (e, at.translation()))
        .collect();
    found.sort_by(|a, b| b.1.y.total_cmp(&a.1.y));
    found.into_iter().map(|(e, _)| e).collect()
}

#[derive(Resource)]
struct Noted {
    nut: Entity,
    tight: f32,
    van: Vec3,
}

fn tightness(world: &mut World) -> f32 {
    let nut = world.resource::<Noted>().nut;
    world.get::<BoltSocket>(nut).expect("the nut").tightness
}

fn sim(world: &World) -> &EngineSimState {
    world.resource::<EngineSimState>()
}

fn play_state(world: &World) -> Option<PlayState> {
    world.get_resource::<State<PlayState>>().map(|s| *s.get())
}

fn says(world: &World, key: LocKey) -> String {
    world.resource::<Loc>().format(&key.into())
}

fn at_the_menu() -> Vec<Step> {
    vec![
        until("the main menu", 90.0, |w| *w.resource::<State<AppState>>().get() == AppState::MainMenu),
        Step::Seconds(WARMUP_S),
    ]
}

fn pad_script() -> Vec<Step> {
    use GamepadButton as B;
    let mut s = at_the_menu();
    s.extend(connect());
    s.push(expect("New Game has the focus", |w| {
        let focus = w.resource::<InputFocus>().get();
        focus.is_some() && focus == shown(w, LocKey::MenuNewGame)
    }));
    s.extend(tap(B::South));
    s.push(until("the game", 20.0, |w| play_state(w) == Some(PlayState::Running)));
    s.push(Step::Seconds(3.0));
    s.push(expect("the pad is what was used last", |w| w.resource::<PadState>().last_used));
    s.push(expect("the screen hint names Start", |w| says(w, LocKey::HudKeyMenu).starts_with("Start")));
    // Walking.
    s.extend([
        act(|world| {
            let at = player_at(world);
            world.insert_resource(Noted { nut: Entity::PLACEHOLDER, tight: 0.0, van: at });
            set_stick(world, true, Vec2::new(0.0, -1.0));
        }),
        Step::Seconds(0.8),
        act(|world| set_stick(world, true, Vec2::ZERO)),
        Step::Seconds(0.5),
        act(|world| {
            let went = player_at(world).distance(world.resource::<Noted>().van);
            check(world, went > 0.5, format!("the left stick walks: {went:.2} m backwards"));
        }),
    ]);
    // The wheel wrench off the floor.
    s.extend([
        put(Vec3::new(-2.95, 0.98, 1.2), Vec3::new(-2.0, 0.2, 1.2)),
        Step::Seconds(1.0),
        aim(
            "the wheel wrench",
            |w| {
                let wrench = named(w, "Tool_LugWrench_Cross");
                place_of(w, wrench)
            },
            |w, target| target.entity == Some(named(w, "Tool_LugWrench_Cross")),
        ),
    ]);
    s.extend(tap(B::RightTrigger2));
    s.push(Step::Seconds(0.5));
    s.push(expect("RT picks the wrench up", |w| {
        let wrench = named(w, "Tool_LugWrench_Cross");
        w.resource::<HandsState>().main_hand == Some(wrench)
    }));
    // A wheel nut, both ways.
    s.extend([
        act(|world| {
            let nut = nuts(world)[0];
            let at = place_of(world, nut);
            world.resource_mut::<Noted>().nut = nut;
            println!("QA the nut is at {at:.2}");
        }),
        act(|world| {
            let nut = world.resource::<Noted>().nut;
            let at = place_of(world, nut);
            let stand = Vec3::new(at.x + 1.05, 0.98, at.z);
            let me = world.query_filtered::<Entity, With<FirstPersonPlayer>>().single(world).expect("the player");
            let mut body = world.entity_mut(me);
            body.insert((Position(stand), Transform::from_translation(stand), LinearVelocity::ZERO));
            if let Some(mut player) = body.get_mut::<FirstPersonPlayer>() {
                (player.yaw, player.pitch) = (std::f32::consts::FRAC_PI_2, -0.3);
            }
        }),
        Step::Seconds(1.0),
        aim(
            "a wheel nut",
            |w| {
                let nut = w.resource::<Noted>().nut;
                place_of(w, nut)
            },
            |w, target| {
                target.kind == InteractKind::Bolt && target.entity.is_some_and(|e| nuts(w).contains(&e))
            },
        ),
        act(|world| {
            let aimed = world.resource::<InteractionTarget>().entity.expect("a nut");
            world.resource_mut::<Noted>().nut = aimed;
            let tight = tightness(world);
            world.resource_mut::<Noted>().tight = tight;
        }),
        hold(B::LeftTrigger, 1.0),
        Step::Frames(3),
        hold(B::RightTrigger2, 1.0),
        Step::Seconds(1.6),
        hold(B::RightTrigger2, 0.0),
        hold(B::LeftTrigger, 0.0),
        Step::Seconds(0.5),
        act(|world| {
            let (was, is) = (world.resource::<Noted>().tight, tightness(world));
            check(world, is < was - 0.1, format!("LB and RT slacken the nut: {was:.2} to {is:.2}"));
            world.resource_mut::<Noted>().tight = is;
        }),
    ]);
    s.extend(shot("pad_nut"));
    s.extend([
        hold(B::RightTrigger2, 1.0),
        Step::Seconds(2.5),
        hold(B::RightTrigger2, 0.0),
        Step::Seconds(0.5),
        act(|world| {
            let (was, is) = (world.resource::<Noted>().tight, tightness(world));
            check(world, is > was + 0.1, format!("RT alone tightens it again: {was:.2} to {is:.2}"));
        }),
    ]);
    s.extend(tap(B::West));
    s.push(Step::Seconds(1.0));
    s.push(expect("X puts the wrench down", |w| w.resource::<HandsState>().main_hand.is_none()));
    // In, started, and away.
    s.extend([put(Vec3::new(2.0, 0.98, 1.15), Vec3::new(0.9, 1.4, 1.15)), Step::Seconds(1.0)]);
    s.extend(tap(B::North));
    s.push(Step::Seconds(1.0));
    s.push(expect("Y gets in", |w| sim(w).driving_mode));
    s.extend(tap(B::DPadUp));
    s.push(expect("d-pad up turns the ignition on", |w| sim(w).ignition_on));
    s.extend([
        hold(B::DPadDown, 1.0),
        until("the engine running", 20.0, |w| sim(w).running),
        hold(B::DPadDown, 0.0),
        Step::Seconds(0.5),
        expect("d-pad down held starts the engine", |w| sim(w).running),
    ]);
    s.extend(tap(B::East));
    s.push(expect("B puts the handbrake on", |w| sim(w).handbrake));
    s.extend(tap(B::East));
    s.push(expect("and lets it off", |w| !sim(w).handbrake));
    s.push(expect("the cab's hint names the pad", |w| says(w, LocKey::HudNeutral).contains("LB")));
    s.extend(shot("pad_cab"));
    s.extend([hold(B::LeftTrigger, 1.0), Step::Seconds(0.6)]);
    s.extend(tap(B::RightTrigger));
    s.push(expect("LB and RB put it in first", |w| sim(w).gear == 1));
    s.extend([
        act(|world| {
            let at = sim(world).veh_pos;
            world.resource_mut::<Noted>().van = at;
        }),
        hold(B::RightTrigger2, 0.6),
        Step::Seconds(0.8),
        hold(B::LeftTrigger, 0.0),
        Step::Seconds(1.8),
        act(|world| set_stick(world, true, Vec2::new(-0.7, 0.0))),
        Step::Seconds(0.7),
        act(|world| {
            let (throttle, steer, speed) = (sim(world).throttle, sim(world).steer_angle, sim(world).veh_speed);
            check(world, (throttle - 0.6).abs() < 0.05, format!("the throttle is as far as RT is pulled: {throttle:.2}"));
            check(world, steer > 0.05, format!("the left stick to the left steers left: {steer:.2}, at {speed:.1} m/s"));
            set_stick(world, true, Vec2::ZERO);
        }),
        hold(B::RightTrigger2, 0.0),
        hold(B::LeftTrigger, 1.0),
        hold(B::LeftTrigger2, 1.0),
        until("the van to stop", 8.0, |w| sim(w).veh_speed.abs() < 0.15),
        act(|world| {
            let went = sim(world).veh_pos.distance(world.resource::<Noted>().van);
            check(world, went > 1.0, format!("the van drove {went:.1} m and LT stopped it"));
        }),
        hold(B::LeftTrigger2, 0.0),
    ]);
    // Out of gear before the clutch comes up, and the handbrake on.
    s.extend(tap(B::West));
    s.extend([hold(B::LeftTrigger, 0.0), Step::Frames(5)]);
    s.extend(tap(B::East));
    s.extend(tap(B::North));
    s.push(Step::Seconds(1.0));
    s.push(expect("Y gets out", |w| !sim(w).driving_mode));
    // The menus, and out of the game.
    s.extend(tap(B::Start));
    s.push(until("the tabs", 5.0, |w| play_state(w) == Some(PlayState::Overlay)));
    s.push(Step::Frames(10));
    s.push(walk_to("the settings tab", true, tab(Tab::Settings)));
    s.extend(tap(B::South));
    s.push(Step::Frames(10));
    s.push(walk_to("Keys and gamepad", true, having(Control::Controls)));
    s.extend(tap(B::South));
    s.push(Step::Frames(10));
    s.push(expect("the controls page is open", |w| *w.resource::<ControlsPage>() == ControlsPage::Foot));
    s.push(walk_to("the pad button of Jump", true, having(Binding(Action::Jump, Device::Pad))));
    s.extend(tap(B::South));
    s.push(Step::Frames(10));
    s.extend(shot("pad_waiting"));
    s.extend(tap(B::RightTrigger));
    s.push(expect("RB is bound to Jump by pad", |w| {
        w.resource::<GameSettings>().bindings.of(Action::Jump, Device::Pad) == [Input::Pad(B::RightTrigger)]
    }));
    s.extend(shot("pad_controls"));
    // The focus is back on the row. Asked again, Start gives up and leaves the tabs open.
    s.extend(tap(B::South));
    s.push(Step::Frames(10));
    s.extend(tap(B::Start));
    s.push(Step::Frames(10));
    s.push(expect("Start gives up the prompt, not the tabs", |w| {
        w.resource::<GameSettings>().bindings.of(Action::Jump, Device::Pad) == [Input::Pad(B::RightTrigger)]
            && play_state(w) == Some(PlayState::Overlay)
            && *w.resource::<ControlsPage>() == ControlsPage::Foot
    }));
    s.push(walk_to("the at-the-wheel page", true, having(PageButton::Page(ControlsPage::Cab))));
    s.extend(tap(B::South));
    s.push(Step::Frames(10));
    s.extend(shot("pad_controls_cab"));
    s.push(walk_to("Reset to defaults", true, having(PageButton::Reset)));
    s.extend(tap(B::South));
    s.push(expect("Reset gives the buttons back", |w| {
        w.resource::<GameSettings>().bindings.of(Action::Jump, Device::Pad) == [Input::Pad(B::South)]
    }));
    s.extend(tap(B::East));
    s.push(Step::Frames(10));
    s.push(expect("B goes back to the settings, not out of them", |w| {
        *w.resource::<ControlsPage>() == ControlsPage::Closed && play_state(w) == Some(PlayState::Overlay)
    }));
    s.push(walk_to("Quit", true, having(Control::Quit)));
    s.push(act(|world| world.resource_mut::<Probing>().quitting = true));
    s.extend([hold(B::South, 1.0), Step::Frames(4), Step::Seconds(20.0)]);
    s
}

fn set_language(lang: Lang) -> Vec<Step> {
    vec![act(move |world| world.resource_mut::<GameSettings>().language = lang), Step::Frames(10)]
}

fn keys_of(world: &World, action: Action) -> Vec<Input> {
    world.resource::<GameSettings>().bindings.of(action, Device::Keys).to_vec()
}

fn row(action: Action) -> Find {
    having(Binding(action, Device::Keys))
}

fn tab(wanted: Tab) -> Find {
    Box::new(move |world| world.query::<(Entity, &TabButton)>().iter(world).find(|(_, t)| t.0 == wanted).map(|(e, _)| e))
}

/// Walks to an action's key button and presses Enter on it: the game then waits for a key.
fn ask_for(action: Action) -> Vec<Step> {
    let mut s = vec![walk_to("an action's row", false, row(action))];
    s.extend(key(KeyCode::Enter));
    s.push(Step::Frames(5));
    s
}

fn keys_script() -> Vec<Step> {
    use KeyCode as K;
    let mut s = at_the_menu();
    // Down to Settings and in, then to the controls.
    s.push(walk_to("Settings", false, words(LocKey::MenuSettings)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(shot("keys_settings_uk"));
    s.push(walk_to("Keys and gamepad", false, having(Control::Controls)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.push(expect("Enter opens the controls page", |w| *w.resource::<ControlsPage>() == ControlsPage::Foot));
    s.extend(shot("keys_foot_uk"));
    s.push(walk_to("the at-the-wheel page", false, having(PageButton::Page(ControlsPage::Cab))));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(shot("keys_cab_uk"));
    s.extend(set_language(Lang::En));
    s.extend(shot("keys_cab_en"));
    s.push(walk_to("the on-foot page", false, having(PageButton::Page(ControlsPage::Foot))));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(shot("keys_foot_en"));
    // A new key.
    s.extend(ask_for(Action::Jump));
    s.extend(shot("keys_waiting_en"));
    s.push(expect("the Enter that asked is not what is bound", |w| keys_of(w, Action::Jump) == [Input::Key(K::Space)]));
    s.extend(key(K::KeyJ));
    s.push(Step::Frames(10));
    s.push(expect("J is bound to Jump", |w| keys_of(w, Action::Jump) == [Input::Key(K::KeyJ)]));
    // A key that another has.
    s.extend(ask_for(Action::Drop));
    s.extend(key(K::KeyF));
    s.push(Step::Frames(10));
    s.push(expect("F goes to Drop, and Pack takes Q", |w| {
        keys_of(w, Action::Drop) == [Input::Key(K::KeyF)] && keys_of(w, Action::Pack) == [Input::Key(K::KeyQ)]
    }));
    s.extend(shot("keys_taken_en"));
    s.extend(set_language(Lang::Uk));
    s.extend(shot("keys_taken_uk"));
    // A fixed key, and Esc for giving up.
    s.extend(ask_for(Action::Backpack));
    s.extend(key(K::Tab));
    s.push(Step::Frames(10));
    s.extend(shot("keys_fixed_uk"));
    s.extend(key(K::Escape));
    s.push(Step::Frames(10));
    s.push(expect("the refusal is not left on the page", |w| shown_text(w, LocKey::ControlsFixed).is_none()));
    s.push(expect("Tab is not bound, Esc gives up, and the page stays", |w| {
        keys_of(w, Action::Backpack) == [Input::Key(K::KeyB)] && *w.resource::<ControlsPage>() == ControlsPage::Foot
    }));
    s.push(expect("the focus is back on the row", |w| {
        let focus = w.resource::<InputFocus>().get();
        focus.is_some() && focus == row(Action::Backpack)(w)
    }));
    // By the pointer alone.
    s.extend(click("the Lights row", row(Action::Lights)));
    s.push(Step::Frames(10));
    s.extend(click_button(MouseButton::Middle));
    s.push(Step::Frames(10));
    s.push(expect("a click and the middle button bind Lights", |w| {
        keys_of(w, Action::Lights) == [Input::Mouse(MouseButton::Middle)]
    }));
    s.extend(click("the Jack row", row(Action::Jack)));
    s.push(Step::Frames(10));
    s.extend(click("Cancel", words(LocKey::ControlsCancel)));
    s.push(Step::Frames(10));
    s.push(expect("Cancel leaves Jack as it was", |w| keys_of(w, Action::Jack) == [Input::Key(K::KeyG)]));
    s.extend(click("the Use row", row(Action::Use)));
    s.push(Step::Frames(10));
    s.extend(click_button(MouseButton::Left));
    s.push(Step::Frames(10));
    s.push(expect("the left button can be bound", |w| keys_of(w, Action::Use) == [Input::Mouse(MouseButton::Left)]));
    s.extend(click("Reset to defaults", having(PageButton::Reset)));
    s.push(Step::Frames(10));
    s.push(expect("Reset gives the keys back", |w| {
        keys_of(w, Action::Jump) == [Input::Key(K::Space)] && keys_of(w, Action::Drop) == [Input::Key(K::KeyQ)]
    }));
    // Bound once more, and out to play with it.
    s.extend(click("the Jump row", row(Action::Jump)));
    s.push(Step::Frames(10));
    s.extend(key(K::KeyJ));
    s.push(Step::Seconds(1.0));
    s.push(act(|world| {
        let out = world.resource::<Probing>().out.clone();
        let text = std::fs::read_to_string(format!("{out}/settings.ron")).unwrap_or_default();
        check(world, text.contains("\"jump\"") && text.contains("\"KeyJ\""), "settings.ron has the new key by name");
    }));
    let menu_back: Find = Box::new(|world| {
        let mut all = world.query_filtered::<(Entity, &Children), (With<Button>, Without<PageButton>)>();
        let found: Vec<(Entity, Entity)> = all.iter(world).map(|(e, c)| (e, c[0])).collect();
        found.into_iter().find(|&(_, c)| world.get::<Tr>(c).is_some_and(|t| t.0.key == LocKey::MenuBack)).map(|(e, _)| e)
    });
    s.extend(click("the menu's Back", menu_back));
    s.push(Step::Frames(10));
    s.push(expect("the menu's Back leads to the settings first", |w| {
        *w.resource::<ControlsPage>() == ControlsPage::Closed && shown(w, LocKey::SettingsControls).is_some()
    }));
    s.push(walk_to("Keys and gamepad", false, having(Control::Controls)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(key(K::Escape));
    s.push(Step::Frames(10));
    s.push(expect("Esc goes back to the settings", |w| {
        *w.resource::<ControlsPage>() == ControlsPage::Closed && shown(w, LocKey::MenuBack).is_some()
    }));
    s.extend(key(K::Escape));
    s.push(Step::Frames(10));
    s.push(walk_to("New Game", false, words(LocKey::MenuNewGame)));
    s.extend(key(K::Enter));
    s.push(until("the game", 20.0, |w| play_state(w) == Some(PlayState::Running)));
    s.push(Step::Seconds(3.0));
    for (code, jumps) in [(K::Space, false), (K::KeyJ, true)] {
        let mut top = 0.0_f32;
        let mut start = None;
        let mut frames = 0;
        s.push(key_down(code, true));
        s.push(until("a second of it", 3.0, move |w| {
            let y = player_at(w).y;
            let start = *start.get_or_insert(y);
            top = top.max(y - start);
            frames += 1;
            if frames == 60 {
                let went = top > 0.25;
                check(w, went == jumps, format!("{code:?} held: rose {top:.2} m"));
            }
            frames >= 60
        }));
        s.push(key_down(code, false));
        s.push(Step::Seconds(1.5));
    }
    // The book names what is bound.
    s.extend(key(K::Tab));
    s.push(until("the tabs", 5.0, |w| play_state(w) == Some(PlayState::Overlay)));
    s.push(walk_to("the manual", false, tab(Tab::Manual)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(shot("keys_manual_uk"));
    s.push(walk_to("the settings tab", false, tab(Tab::Settings)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.push(walk_to("Keys and gamepad", false, having(Control::Controls)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.extend(shot("keys_overlay_uk"));
    // Under the tabs Tab and Esc shut them: not while a key is waited for.
    s.extend(ask_for(Action::Pack));
    s.extend(key(K::Tab));
    s.extend(key(K::Escape));
    s.push(Step::Frames(10));
    s.push(expect("Tab and Esc leave the tabs open while a key is waited for", |w| {
        play_state(w) == Some(PlayState::Overlay)
            && *w.resource::<ControlsPage>() == ControlsPage::Foot
            && keys_of(w, Action::Pack) == [Input::Key(K::KeyF)]
    }));
    s.extend(set_language(Lang::En));
    s.extend(shot("keys_overlay_en"));
    s.push(walk_to("Quit is not here, Back is", false, having(PageButton::Back)));
    s.extend(key(K::Enter));
    s.push(Step::Frames(10));
    s.push(walk_to("Quit", false, having(Control::Quit)));
    s.push(act(|world| world.resource_mut::<Probing>().quitting = true));
    s.extend([key_down(K::Enter, true), Step::Frames(4), Step::Seconds(20.0)]);
    s
}
