//! Drives the screens of Phase 8 in the real game, by keys, pad and pointer, and takes a picture of
//! each in both languages at three sizes.
//!
//! `cargo run --example qa_ui -- OUT_DIR [menu|hud|tabs|settings|save|load|window|boot|credits|panic]`
//!
//! Set `XDG_DATA_HOME` to an empty folder, so that nobody's own saves and settings are read.
//! `save` changes the settings and quits; `load`, run next, finds them after the restart. Both use
//! the game's own settings file and save slot under `XDG_DATA_HOME`; the other parts keep theirs in
//! `OUT_DIR`. A new game is written to its slot, so no part may be left with the player's own.
//! `panic` panics on purpose in play, so that `panic.log` under `XDG_DATA_HOME` can be read: it is
//! to end with exit code 101.

#[path = "qa_ui_parts/credits.rs"]
mod credits;
#[path = "qa_ui_parts/hud.rs"]
mod hud;
#[path = "qa_ui_parts/own_folder.rs"]
mod own_folder;
#[path = "qa_ui_parts/settings.rs"]
mod settings;
#[path = "qa_ui_parts/sizes.rs"]
mod sizes;
#[path = "qa_ui_parts/tabs.rs"]
mod tabs;
#[path = "qa_ui_parts/window.rs"]
mod window;

use std::collections::VecDeque;

use bevy::input::ButtonState;
use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent, RawGamepadButtonChangedEvent, RawGamepadEvent};
use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::InputFocus;
use bevy::ecs::message::MessageUpdateSystems;
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::{Activate, Button, Checkbox, Slider, ValueChange};
use bevy::window::{
    CursorGrabMode, CursorMoved, CursorOptions, PresentMode, PrimaryWindow, WindowEvent, WindowFocused,
    WindowResizeConstraints,
};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, LocKey};
use my_golf_4_car::bukhanka::inventory::{InteractKind, InteractionTarget};
use my_golf_4_car::bukhanka::orders::OrdersState;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::player_character::FpSegment;
use my_golf_4_car::bukhanka::save::io::to_ron;
use my_golf_4_car::bukhanka::save::{Baseline, VERSION};
use my_golf_4_car::bukhanka::settings::{GameSettings, SettingsFile};
use my_golf_4_car::bukhanka::state::{AppState, PlayState};
use my_golf_4_car::bukhanka::ui::main_menu::{MenuOrbit, SaveSlot, orbit_eye};
use my_golf_4_car::bukhanka::ui::settings_panel::{Control, LanguageChoice};
use my_golf_4_car::bukhanka::ui::theme::{Chosen, Tr};

const SIZES: [(u32, u32); 3] = [(1280, 720), (1920, 1080), (2560, 1440)];
/// Atmos makes its cloud noise for about 12 s after start.
const WARMUP_S: f32 = 16.0;
const WATCHDOG_S: f32 = 1100.0;

type Act = Box<dyn FnMut(&mut World) + Send + Sync>;
type Ready = Box<dyn FnMut(&mut World) -> bool + Send + Sync>;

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
}

#[derive(Resource)]
struct Out(String);

/// What the widgets said since it was last cleared, and what the probe is pointing at.
#[derive(Resource, Default)]
struct Log {
    used: Vec<Entity>,
    aim: Option<Entity>,
    pad: Option<Entity>,
    fails: u32,
    /// The next click is on Quit, and the program is to end with it.
    quitting: bool,
    /// Whether the overlay was up after each repeat of a key held down.
    held: Vec<bool>,
}

/// The probe's own keys and pointer, on their way into the next frame. What comes from the desk is
/// thrown away, so that whoever sits at it cannot move the view or press anything.
#[derive(Resource, Default)]
struct Sent {
    keys: Vec<KeyboardInput>,
    pointer: Vec<WindowEvent>,
    dropped: usize,
}

fn only_the_probe(
    mut sent: ResMut<Sent>,
    mut keys: ResMut<Messages<KeyboardInput>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut motion: ResMut<Messages<MouseMotion>>,
    mut moved: ResMut<Messages<CursorMoved>>,
    mut lost: ResMut<Messages<KeyboardFocusLost>>,
    // The game lets the pointer go when the window is left, and then ignores the hands.
    mut focus: ResMut<Messages<WindowFocused>>,
    mut all: ResMut<Messages<WindowEvent>>,
) {
    sent.dropped += keys.drain().count() + buttons.drain().count();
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
    for event in std::mem::take(&mut sent.pointer) {
        all.write(event);
    }
}

/// The loading screen is kept up for its pictures.
#[derive(Resource)]
struct HoldBoot(bool);

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    let part = std::env::args().nth(2).unwrap_or_default();
    let mut probe = Probe::default();
    probe.script = script(&out, &part).into();
    // The restart is checked through the game's own path; everything else starts from nothing.
    let file = if matches!(part.as_str(), "save" | "load") {
        // Before anything of the game's is touched.
        own_folder::claim(SaveSlot::default().0.as_deref());
        let file = SettingsFile::default();
        if part == "save" {
            file.0.iter().for_each(|path| drop(std::fs::remove_file(path)));
        }
        file
    } else {
        let path = std::path::Path::new(&out).join("settings.ron");
        let _ = std::fs::remove_file(&path);
        if part == "boot" {
            std::fs::create_dir_all(&out).expect("an output folder");
            std::fs::write(&path, window::BOOT_FILE).expect("the settings to start from");
        }
        SettingsFile(Some(std::path::absolute(path).expect("an output folder")))
    };
    // The same for the saved game.
    let slot = if matches!(part.as_str(), "save" | "load") {
        SaveSlot::default()
    } else {
        let path = std::path::Path::new(&out).join("slot.ron");
        SaveSlot(Some(std::path::absolute(path).expect("an output folder")))
    };
    if part != "load" {
        for path in slot.0.iter() {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(path.with_extension("ron.bak"));
        }
    }
    if part == "panic" {
        // As `main` does it, into the probe's own folder.
        own_folder::claim(SaveSlot::default().0.as_deref());
        my_golf_4_car::bukhanka::panic_log::install(my_golf_4_car::bukhanka::panic_log::usual_dir());
    }
    let mut app = App::new();
    app.insert_resource(file);
    app.insert_resource(slot);
    app
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(probe)
        .insert_resource(Out(out))
        .init_resource::<Log>()
        .init_resource::<Sent>()
        .add_systems(First, only_the_probe.after(MessageUpdateSystems).before(PickingSystems::Input))
        .insert_resource(HoldBoot(true))
        // A window that is hidden gets no frame callbacks: do not wait for them.
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
                w.resolution.set_scale_factor_override(Some(1.0));
            }
        })
        .add_observer(|used: On<Activate>, mut log: ResMut<Log>| log.used.push(used.entity))
        .add_observer(|used: On<ValueChange<bool>>, mut log: ResMut<Log>| log.used.push(used.source))
        .add_observer(|used: On<ValueChange<f32>>, mut log: ResMut<Log>| log.used.push(used.source))
        .add_systems(Update, run)
        .add_systems(PostUpdate, hold_boot)
        .add_systems(Last, farewell)
        .add_plugins(hud::plugin)
        .run();
}

fn hold_boot(hold: Res<HoldBoot>, mut next: ResMut<NextState<AppState>>) {
    if hold.0 {
        *next = NextState::Unchanged;
    }
}

fn farewell(mut exit: MessageReader<AppExit>, log: Res<Log>, sent: Res<Sent>, probe: Res<Probe>) {
    if exit.read().count() == 0 {
        return;
    }
    let mut fails = log.fails;
    if log.quitting && log.aim.is_some_and(|quit| log.used.contains(&quit)) {
        println!("QA ok the click on Quit ends the game");
    } else {
        println!("QA FAIL the game left with {} steps to go", probe.script.len());
        fails += 1;
    }
    println!("QA dropped {} keys and clicks that came from the desk", sent.dropped);
    println!("QA done: {fails} failures");
}

fn run(world: &mut World) {
    let now = world.resource::<Time<Real>>().elapsed_secs();
    world.resource_scope(|world, mut probe: Mut<Probe>| {
        if now > WATCHDOG_S {
            println!("QA FAIL watchdog, {} steps to go", probe.script.len());
            world.write_message(AppExit::error());
            return;
        }
        loop {
            let since = *probe.since.get_or_insert(now);
            let Some(step) = probe.script.front_mut() else { return };
            let done = match step {
                Step::Frames(n) => {
                    let n = *n;
                    probe.frames += 1;
                    probe.frames > n
                }
                Step::Seconds(s) => now - since >= *s,
                Step::Do(act) => {
                    act(world);
                    true
                }
                Step::Until(what, limit, ready) => {
                    let ok = ready(world);
                    if !ok && now - since > *limit {
                        fail(world, format!("waited in vain for {what}"));
                        true
                    } else {
                        ok
                    }
                }
            };
            if !done {
                return;
            }
            probe.script.pop_front();
            probe.frames = 0;
            probe.since = None;
        }
    });
}

fn fail(world: &mut World, what: String) {
    println!("QA FAIL {what}");
    world.resource_mut::<Log>().fails += 1;
}

fn check(world: &mut World, ok: bool, what: impl Into<String>) {
    let what = what.into();
    if ok {
        println!("QA ok {what}");
    } else {
        fail(world, what);
    }
}

fn act(f: impl FnMut(&mut World) + Send + Sync + 'static) -> Step {
    Step::Do(Box::new(f))
}

fn window_of(world: &mut World) -> Entity {
    world.query_filtered::<Entity, With<PrimaryWindow>>().single(world).expect("a window")
}

fn state(world: &World) -> AppState {
    *world.resource::<State<AppState>>().get()
}

/// The widget on screen that says this, or whose words these are.
fn widget(world: &mut World, key: LocKey) -> Option<Entity> {
    let texts: Vec<Entity> = world
        .query::<(Entity, &Tr, &InheritedVisibility)>()
        .iter(world)
        .filter(|(_, tr, seen)| tr.0.key == key && seen.get())
        .map(|(e, ..)| e)
        .collect();
    texts.into_iter().find_map(|mut at| {
        loop {
            let e = world.entity(at);
            if e.contains::<Button>() || e.contains::<Checkbox>() || e.contains::<Slider>() {
                return Some(at);
            }
            at = e.get::<ChildOf>()?.parent();
        }
    })
}

/// What the widget with the focus says.
fn focused(world: &mut World) -> Option<LocKey> {
    let mut stack = vec![world.resource::<InputFocus>().get()?];
    while let Some(at) = stack.pop() {
        let entity = world.get_entity(at).ok()?;
        if entity.contains::<PrimaryWindow>() {
            return None;
        }
        if let Some(tr) = entity.get::<Tr>() {
            return Some(tr.0.key);
        }
        stack.extend(entity.get::<Children>().into_iter().flat_map(|c| c.iter()));
    }
    None
}

fn expect_focus(key: LocKey) -> Step {
    act(move |world| {
        let got = focused(world);
        check(world, got == Some(key), format!("focus on {key:?} (got {got:?})"));
    })
}

fn send_key(world: &mut World, code: KeyCode, down: bool) {
    send_key_as(world, code, down, false);
}

/// `repeat` as the desktop marks what it sends for a key still held.
fn send_key_as(world: &mut World, code: KeyCode, down: bool, repeat: bool) {
    let window = window_of(world);
    let logical_key = match code {
        KeyCode::Enter => Key::Enter,
        KeyCode::Space => Key::Space,
        KeyCode::Escape => Key::Escape,
        KeyCode::Tab => Key::Tab,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        _ => Key::Dead(None),
    };
    let state = if down { ButtonState::Pressed } else { ButtonState::Released };
    let key = KeyboardInput { key_code: code, logical_key, state, text: None, repeat, window };
    world.resource_mut::<Sent>().keys.push(key);
}

fn key(code: KeyCode) -> Vec<Step> {
    let send = move |down: bool| act(move |world: &mut World| send_key(world, code, down));
    vec![send(true), Step::Frames(3), send(false), Step::Frames(3)]
}

/// A key held past the desktop's repeat delay: the overlay opens or shuts once and stays so.
fn hold_key(code: KeyCode, open: bool) -> Vec<Step> {
    let send = move |down: bool, repeat: bool| act(move |world: &mut World| send_key_as(world, code, down, repeat));
    let mut steps = vec![act(|world| world.resource_mut::<Log>().held.clear()), send(true, false), Step::Frames(3)];
    for _ in 0..8 {
        steps.extend([
            send(true, true),
            Step::Frames(2),
            act(|world| {
                let up = overlay_is_up(world);
                world.resource_mut::<Log>().held.push(up);
            }),
        ]);
    }
    steps.extend([
        send(false, false),
        Step::Frames(3),
        act(move |world| {
            let up = overlay_is_up(world);
            let held = world.resource::<Log>().held.clone();
            let steady = held.len() == 8 && held.iter().all(|&h| h == open) && up == open;
            check(world, steady, format!("{code:?} held: the overlay is open {open} all along ({held:?}, then {up})"));
        }),
    ]);
    steps
}

fn pad(button: GamepadButton) -> Vec<Step> {
    let send = move |value: f32| {
        act(move |world: &mut World| {
            let Some(pad) = world.resource::<Log>().pad else { return };
            world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, button, value)));
        })
    };
    vec![send(1.0), Step::Frames(3), send(0.0), Step::Frames(3)]
}

/// Holds Select and presses the d-pad down, which opens and shuts the atmosphere editor.
fn editor_chord() -> Vec<Step> {
    let send = |button: GamepadButton, value: f32| {
        act(move |world: &mut World| {
            let Some(pad) = world.resource::<Log>().pad else { return };
            world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, button, value)));
        })
    };
    vec![
        send(GamepadButton::Select, 1.0),
        Step::Frames(3),
        send(GamepadButton::DPadDown, 1.0),
        Step::Frames(3),
        send(GamepadButton::DPadDown, 0.0),
        send(GamepadButton::Select, 0.0),
        Step::Frames(5),
    ]
}

/// The editor over the menu's settings has the pad and the arrows to itself, the press that shuts
/// it included.
fn editor_over_the_menu() -> Vec<Step> {
    let expect_editor = |open: bool| {
        act(move |world: &mut World| {
            let now = bevy_atmos::editor::open();
            check(world, now == open, format!("the atmosphere editor is open: {now}"));
        })
    };
    let still = |what: &'static str| {
        act(move |world: &mut World| {
            let there = widget(world, LocKey::MenuBack).is_some();
            let got = focused(world);
            check(world, there && got == Some(LocKey::MenuBack), format!("{what} leaves the menu be ({got:?})"));
        })
    };
    let mut s = vec![expect_focus(LocKey::MenuBack)];
    s.extend(editor_chord());
    s.extend([expect_editor(true), still("the editor's chord")]);
    s.extend(pad(GamepadButton::DPadUp));
    s.push(still("the d-pad under the editor"));
    s.extend(key(KeyCode::ArrowUp));
    s.push(still("an arrow under the editor"));
    s.extend(key(KeyCode::Escape));
    s.push(still("Esc under the editor"));
    s.extend(pad(GamepadButton::East));
    s.extend([expect_editor(false), still("the press that shuts the editor")]);
    s
}

fn connect_a_pad() -> Vec<Step> {
    vec![
        act(|world| {
            let pad = world.spawn_empty().id();
            let connection = GamepadConnection::Connected { name: "QA pad".to_owned(), vendor_id: None, product_id: None };
            let event = GamepadConnectionEvent::new(pad, connection);
            world.write_message(event.clone());
            world.write_message(RawGamepadEvent::Connection(event));
            world.resource_mut::<Log>().pad = Some(pad);
        }),
        Step::Frames(5),
    ]
}

/// Clicks the widget that says this.
fn click(key: LocKey, answers: bool) -> Vec<Step> {
    click_on(format!("{key:?}"), move |world| widget(world, key), 0.5, answers)
}

/// Moves the pointer onto the widget `find` gives, `along` of the way from its left edge to its
/// right, presses and lets go, and says whether it was that widget which was under the pointer and
/// which answered.
fn click_on(
    what: String,
    find: impl Fn(&mut World) -> Option<Entity> + Send + Sync + 'static,
    along: f32,
    answers: bool,
) -> Vec<Step> {
    let button = |state: ButtonState| {
        act(move |world: &mut World| {
            let window = window_of(world);
            let press = MouseButtonInput { button: MouseButton::Left, state, window };
            world.resource_mut::<Sent>().pointer.push(WindowEvent::MouseButtonInput(press));
        })
    };
    let (who, whom) = (what.clone(), what.clone());
    vec![
        act(move |world| {
            world.resource_mut::<Log>().aim = None;
            let Some(target) = find(world) else {
                fail(world, format!("there is no widget {what}"));
                return;
            };
            world.resource_mut::<Log>().aim = Some(target);
            let window = window_of(world);
            let scale = world.get::<Window>(window).map_or(1.0, Window::scale_factor);
            let size = world.get::<ComputedNode>(target).map_or(Vec2::ZERO, ComputedNode::size);
            let middle = world.get::<UiGlobalTransform>(target).map(|t| t.translation).unwrap_or_default();
            // A pixel in from either end.
            let off = ((along - 0.5) * size.x).clamp(1.0 - size.x / 2.0, size.x / 2.0 - 1.0);
            let at = (middle + Vec2::new(off, 0.0)) / scale;
            let to = CursorMoved { window, position: at, delta: None };
            world.resource_mut::<Sent>().pointer.push(WindowEvent::CursorMoved(to));
        }),
        Step::Frames(4),
        act(move |world| {
            let Some(target) = world.resource::<Log>().aim else { return };
            let mut hovered: Vec<Entity> =
                world.resource::<HoverMap>().0.values().flat_map(|hits| hits.keys().copied()).collect();
            // A hit on its words is a hit on it.
            let on_it = hovered.drain(..).any(|mut at| {
                loop {
                    if at == target {
                        return true;
                    }
                    match world.get::<ChildOf>(at) {
                        Some(parent) => at = parent.parent(),
                        None => return false,
                    }
                }
            });
            check(world, on_it, format!("pointer is over {who}"));
            world.resource_mut::<Log>().used.clear();
        }),
        button(ButtonState::Pressed),
        Step::Frames(4),
        button(ButtonState::Released),
        Step::Frames(4),
        act(move |world| {
            let log = world.resource::<Log>();
            let answered = log.aim.is_some_and(|t| log.used.contains(&t));
            let heard = log.used.len();
            check(world, answered == answers && (answers || heard == 0), format!("click on {whom}: answered {answered}"));
        }),
    ]
}

fn resize(width: u32, height: u32) -> Step {
    act(move |world| {
        let window = window_of(world);
        if let Some(mut w) = world.get_mut::<Window>(window) {
            w.resolution.set(width as f32, height as f32);
            // A window of one size only is left as it is by a desktop that tiles.
            let (width, height) = (width as f32, height as f32);
            w.resize_constraints =
                WindowResizeConstraints { min_width: width, min_height: height, max_width: width, max_height: height };
        }
    })
}

fn speak(lang: Lang) -> Step {
    act(move |world| world.resource_mut::<GameSettings>().language = lang)
}

fn shot(name: String) -> Vec<Step> {
    vec![
        act(move |world| {
            let window = window_of(world);
            let w = world.get::<Window>(window);
            let size = w.map(|w| (w.physical_width(), w.physical_height()));
            let asked = w.map(|w| (w.resize_constraints.max_width as u32, w.resize_constraints.max_height as u32));
            if asked.is_some_and(|(width, _)| width < 10_000) && size != asked {
                println!("QA WINDOW is {size:?}, not {asked:?}: what follows is not to be trusted");
            }
            let path = format!("{}/{name}.png", world.resource::<Out>().0);
            world.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            println!("QA shot {name} at {size:?}");
        }),
        Step::Frames(4),
    ]
}

/// The screen as it is, in both languages at the three sizes; left in Ukrainian at 1280x720.
fn pictures(name: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for (width, height) in SIZES {
        for (lang, tag) in [(Lang::Uk, "uk"), (Lang::En, "en")] {
            steps.extend([resize(width, height), speak(lang), Step::Seconds(0.7)]);
            steps.extend(shot(format!("{name}_{tag}_{width}")));
        }
    }
    steps.extend([resize(1280, 720), speak(Lang::Uk), Step::Seconds(0.7)]);
    steps
}

fn until_state(want: AppState) -> Step {
    Step::Until("the state", 120.0, Box::new(move |world| state(world) == want))
}

/// A saved game is in the world and the player has it.
fn until_loaded() -> Step {
    Step::Until("the load", 60.0, Box::new(|world| {
        world.get_resource::<State<PlayState>>().is_some_and(|s| *s.get() == PlayState::Running)
    }))
}

/// What must hold while the main menu is up.
fn menu_is_quiet() -> Step {
    act(|world| {
        check(world, state(world) == AppState::MainMenu, "in the main menu");
        let window = window_of(world);
        let free = world.get::<CursorOptions>(window).is_some_and(|c| c.visible && c.grab_mode == CursorGrabMode::None);
        check(world, free, "the cursor is free");
        let rig = world.query::<&FpSegment>().iter(world).count();
        check(world, rig == 0, format!("no body behind the menu ({rig} segments)"));
        let roots = hud::roots(world).len();
        check(world, roots == 0, format!("no HUD behind the menu ({roots} roots)"));
        let target = world.resource::<InteractionTarget>().kind;
        check(world, target == InteractKind::None, "nothing is targeted");
        let panel = overlay_is_up(world);
        check(world, !panel, "the overlay is shut");
        let orders = world.resource::<OrdersState>();
        let (none, wait) = (orders.active.is_none(), orders.next_job_in);
        println!("QA orders in the menu: none active {none}, next job in {wait:.2} s");
    })
}

fn overlay_is_up(world: &mut World) -> bool {
    world.query::<&Name>().iter(world).any(|name| name.as_str() == "Overlay")
}

fn expect_panel(open: bool) -> Step {
    act(move |world| {
        let seen = overlay_is_up(world);
        check(world, seen == open, format!("the overlay is open: {seen}"));
    })
}

/// And once a game is on.
fn game_is_on() -> Step {
    act(|world| {
        check(world, state(world) == AppState::InGame, "in the game");
        let capture = world.resource::<LookCaptureState>();
        let taken = capture.captured && !capture.menu_open;
        check(world, taken, "the look is captured");
        let window = window_of(world);
        let locked = world.get::<CursorOptions>(window).is_some_and(|c| !c.visible && c.grab_mode == CursorGrabMode::Locked);
        check(world, locked, "the cursor is taken");
        let eye = world.query_filtered::<&Transform, With<PlayerCamera>>().single(world).map(|t| t.translation).ok();
        let over_the_body = eye.is_some_and(|e| e.x.abs() < 0.05 && (e.y - 0.68).abs() < 0.08 && e.z.abs() < 0.05);
        check(world, over_the_body, format!("the eye is back on the body ({eye:?})"));
        let rig = world.query::<&FpSegment>().iter(world).count();
        check(world, rig > 0, format!("the body is there ({rig} segments)"));
        let roots = hud::roots(world).len();
        check(world, roots == 6, format!("the HUD is there ({roots} roots)"));
    })
}

fn back_to_the_menu() -> Vec<Step> {
    vec![
        act(|world| world.resource_mut::<NextState<AppState>>().set(AppState::MainMenu)),
        until_state(AppState::MainMenu),
        Step::Seconds(1.0),
    ]
}

fn expect_screen(present: LocKey, what: &'static str) -> Step {
    act(move |world| {
        let there = widget(world, present).is_some();
        check(world, there, what);
    })
}

fn expect_lang(lang: Lang) -> Step {
    act(move |world| {
        let now = world.resource::<Loc>().lang;
        check(world, now == lang, format!("the language is {lang:?} (got {now:?})"));
        for (choice, key) in [(Lang::Uk, LocKey::LanguageUkrainian), (Lang::En, LocKey::LanguageEnglish)] {
            let chosen = widget(world, key).and_then(|e| world.get::<Chosen>(e)).map(|c| c.0);
            check(world, chosen == Some(choice == lang), format!("{choice:?} is marked {chosen:?}"));
        }
        let window = window_of(world);
        let title = world.get::<Window>(window).map(|w| w.title.clone()).unwrap_or_default();
        let want = world.resource::<Loc>().text(LocKey::WindowTitle).to_owned();
        check(world, title == want, format!("the window is called {title:?}"));
    })
}

/// Loading, the menu and the way into the game.
fn script(out: &str, part: &str) -> Vec<Step> {
    use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter, Escape, Space};
    let slot = format!("{out}/slot.ron");
    let mut s = vec![Step::Seconds(1.5)];
    if matches!(part, "hud" | "tabs" | "settings") {
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        s.extend(click(LocKey::MenuNewGame, true));
        s.extend([until_state(AppState::InGame), Step::Seconds(3.0), game_is_on()]);
        s.extend(match part {
            "hud" => hud::script(),
            "settings" => settings::script(),
            _ => tabs::script(true),
        });
        s.extend(back_to_the_menu());
        s.push(menu_is_quiet());
        if part == "settings" {
            s.extend(settings::in_the_menu());
            // And out by the overlay's own Quit.
            // Its Save left a game in the slot, so New Game asks first.
            s.extend(click(LocKey::MenuNewGame, true));
            s.push(Step::Frames(6));
            s.extend(click(LocKey::MenuStartOverYes, true));
            s.extend([until_state(AppState::InGame), Step::Seconds(2.0)]);
            s.extend(key(KeyCode::Escape));
            s.push(Step::Frames(6));
        }
        s.extend(quit());
        return s;
    }
    if part == "sizes" {
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        s.extend(sizes::script(slot));
        s.extend(back_to_the_menu());
        s.extend(quit());
        return s;
    }
    if matches!(part, "save" | "load") {
        if part == "load" {
            s.extend(settings::before_the_menu());
        }
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        s.extend(if part == "save" { settings::change_all() } else { settings::after_a_restart() });
        s.extend(quit());
        return s;
    }
    if part == "panic" {
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        s.extend(click(LocKey::MenuNewGame, true));
        s.extend([until_state(AppState::InGame), Step::Seconds(3.0), game_is_on()]);
        s.push(act(|_| panic!("QA: a panic on purpose, {} m up", 3)));
        return s;
    }
    if part == "credits" {
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        s.extend(credits::script());
        s.extend(quit());
        return s;
    }
    if matches!(part, "window" | "boot") {
        s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
        s.push(Step::Seconds(WARMUP_S));
        if part == "boot" {
            s.extend(window::after_boot());
        } else {
            s.extend(window::script());
        }
        s.extend(quit());
        return s;
    }
    s.extend(pictures("loading"));
    s.extend([act(|world| world.resource_mut::<HoldBoot>().0 = false), until_state(AppState::MainMenu)]);
    s.push(Step::Seconds(WARMUP_S));
    s.extend([menu_is_quiet(), expect_focus(LocKey::MenuNewGame)]);
    s.push(act(|world| {
        let continue_ = widget(world, LocKey::MenuContinue);
        let off = continue_.is_some_and(|e| {
            world.get::<InteractionDisabled>(e).is_some() && world.get::<TabIndex>(e).is_none()
        });
        check(world, off, "Continue is disabled and takes no focus without a save");
    }));
    s.extend(pictures("menu"));

    // The orbit: its speed, its place, and a look from four sides.
    s.extend([
        act(|world| {
            let at = world.resource::<MenuOrbit>().0;
            world.insert_resource(Turned(at, world.resource::<Time<Real>>().elapsed_secs()));
        }),
        Step::Seconds(2.0),
        act(|world| {
            let Turned(from, since) = *world.resource::<Turned>();
            let seconds = world.resource::<Time<Real>>().elapsed_secs() - since;
            let rate = (world.resource::<MenuOrbit>().0 - from).rem_euclid(std::f32::consts::TAU).to_degrees() / seconds;
            check(world, (rate - 6.0).abs() < 0.6, format!("the camera goes round at {rate:.2} deg/s"));
        }),
    ]);
    for degrees in [0.0_f32, 35.0, 60.0, 90.0, 120.0, 150.0, 180.0, 215.0, 240.0, 270.0, 300.0, 330.0] {
        s.extend([act(move |world| world.resource_mut::<MenuOrbit>().0 = degrees.to_radians()), Step::Seconds(0.8)]);
        s.push(act(move |world| {
            let want = orbit_eye(world.resource::<MenuOrbit>().0);
            let got = world.query_filtered::<&GlobalTransform, With<PlayerCamera>>().single(world).map(|t| t.translation()).ok();
            let near = got.is_some_and(|g| g.distance(want) < 0.05);
            check(world, near, format!("eye at {degrees:.0} deg is {got:.2?}, wanted {want:.2}"));
        }));
        s.extend(shot(format!("orbit_{degrees:03.0}")));
    }
    s.push(act(|world| world.resource_mut::<MenuOrbit>().0 = 0.6));

    // Keys.
    s.extend(key(ArrowDown));
    s.push(expect_focus(LocKey::MenuSettings));
    s.extend(key(ArrowUp));
    s.push(expect_focus(LocKey::MenuNewGame));
    s.extend(key(ArrowUp));
    s.push(expect_focus(LocKey::MenuNewGame));
    s.extend(key(ArrowDown));
    s.extend(key(ArrowDown));
    s.push(expect_focus(LocKey::MenuCredits));
    s.extend(key(ArrowDown));
    s.push(expect_focus(LocKey::MenuQuit));
    s.extend(key(ArrowUp));
    s.extend(key(ArrowUp));
    s.extend(key(Enter));
    s.extend([expect_screen(LocKey::MenuBack, "Enter on Settings opens them"), expect_focus(LocKey::MenuBack)]);
    s.extend(shot("settings_focus".to_owned()));
    s.extend(pictures("settings"));
    s.extend(key(ArrowUp));
    s.push(act(|world| {
        let at = world.resource::<InputFocus>().get();
        let in_the_panel = at.is_some_and(|e| {
            world.get::<Control>(e).is_some() || world.get::<LanguageChoice>(e).is_some()
        });
        check(world, in_the_panel, "up from Back reaches the panel");
    }));
    s.push(settings::focus_language(Lang::Uk));
    s.extend(key(ArrowRight));
    s.push(expect_focus(LocKey::LanguageEnglish));
    s.extend(key(Enter));
    s.push(expect_lang(Lang::En));
    s.extend(key(ArrowLeft));
    s.extend(key(Space));
    s.push(expect_lang(Lang::Uk));
    s.extend(key(Escape));
    s.extend([expect_screen(LocKey::MenuNewGame, "Esc goes back"), expect_focus(LocKey::MenuSettings)]);

    // A pad.
    s.extend(connect_a_pad());
    s.extend(pad(GamepadButton::DPadUp));
    s.push(expect_focus(LocKey::MenuNewGame));
    s.extend(pad(GamepadButton::DPadDown));
    s.push(expect_focus(LocKey::MenuSettings));
    s.extend(pad(GamepadButton::South));
    s.push(expect_screen(LocKey::MenuBack, "the pad's lower button opens Settings"));
    s.extend(editor_over_the_menu());
    s.extend(pad(GamepadButton::East));
    s.extend([expect_screen(LocKey::MenuNewGame, "the pad's right button goes back"), expect_focus(LocKey::MenuSettings)]);

    // The pointer, on every button.
    s.extend(click(LocKey::MenuContinue, false));
    s.push(menu_is_quiet());
    s.extend(click(LocKey::MenuSettings, true));
    s.extend(click(LocKey::LanguageEnglish, true));
    s.push(expect_lang(Lang::En));
    s.extend(click(LocKey::LanguageUkrainian, true));
    s.push(expect_lang(Lang::Uk));
    s.extend(click(LocKey::MenuBack, true));
    s.push(expect_screen(LocKey::MenuNewGame, "Back leads to the first screen"));
    s.extend(click(LocKey::MenuNewGame, true));
    s.extend([until_state(AppState::InGame), Step::Seconds(3.0), game_is_on()]);
    s.extend(shot("game_after_new".to_owned()));
    // Tab opens the overlay, which the main menu must not.
    s.extend(key(KeyCode::Tab));
    s.extend([Step::Frames(4), expect_panel(true)]);
    s.extend(key(KeyCode::Tab));
    s.extend([Step::Frames(4), expect_panel(false), game_is_on()]);
    // Held keys, and the way back for the pointer.
    for code in [KeyCode::Tab, KeyCode::Escape] {
        s.extend(hold_key(code, true));
        s.extend(hold_key(code, false));
        s.push(game_is_on());
    }
    s.extend(key(KeyCode::Tab));
    s.extend([Step::Frames(4), expect_panel(true)]);
    s.extend(click(LocKey::TabClose, true));
    s.extend([Step::Frames(4), expect_panel(false), game_is_on()]);

    // With a saved game.
    s.push(act(move |world| {
        let mut save = world.resource::<Baseline>().0.clone();
        save.version = VERSION;
        std::fs::write(&slot, to_ron(&save)).expect("a slot in the output folder");
        world.insert_resource(SaveSlot(Some(slot.clone().into())));
    }));
    s.extend(back_to_the_menu());
    s.extend([menu_is_quiet(), expect_focus(LocKey::MenuNewGame)]);
    s.extend(shot("menu_saved_uk_1280".to_owned()));
    s.extend(key(ArrowUp));
    s.push(expect_focus(LocKey::MenuContinue));
    s.extend(key(ArrowDown));
    s.extend(key(Enter));
    s.extend([
        expect_screen(LocKey::MenuStartOverNo, "New game asks first"),
        expect_focus(LocKey::MenuStartOverNo),
    ]);
    s.extend(pictures("start_over"));
    s.extend(key(Enter));
    s.extend([expect_screen(LocKey::MenuContinue, "Enter cancels"), expect_focus(LocKey::MenuNewGame)]);
    s.extend(click(LocKey::MenuNewGame, true));
    s.extend(key(Escape));
    s.push(expect_screen(LocKey::MenuContinue, "Esc cancels"));
    s.extend(click(LocKey::MenuNewGame, true));
    s.extend(click(LocKey::MenuStartOverNo, true));
    s.push(expect_screen(LocKey::MenuContinue, "Cancel cancels"));
    s.extend(click(LocKey::MenuNewGame, true));
    s.extend(click(LocKey::MenuStartOverYes, true));
    s.extend([until_state(AppState::InGame), Step::Seconds(2.0), game_is_on()]);
    s.extend(back_to_the_menu());
    s.extend(click(LocKey::MenuContinue, true));
    s.extend([until_state(AppState::InGame), until_loaded(), Step::Seconds(2.0), game_is_on()]);
    if part.is_empty() {
        s.extend(hud::script());
        s.extend(tabs::script(false));
        s.extend(settings::script());
    }
    s.extend(back_to_the_menu());
    if part.is_empty() {
        s.extend(settings::in_the_menu());
    }

    let slot = format!("{out}/slot.ron");
    s.push(act(move |_| {
        let _ = std::fs::remove_file(&slot);
    }));
    s.extend(quit());
    s
}

/// Quit ends the program: its click is the last thing seen.
fn quit() -> Vec<Step> {
    let mut s = vec![act(|world| world.resource_mut::<Log>().quitting = true)];
    s.extend(click(LocKey::MenuQuit, true));
    s.extend([Step::Seconds(5.0), act(|world| {
        fail(world, "Quit did not end the game".to_owned());
        world.write_message(AppExit::error());
    })]);
    s
}

#[derive(Resource, Clone, Copy)]
struct Turned(f32, f32);
