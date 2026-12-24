//! The credits part of `qa_ui`: the page from the main menu, reached and left by pointer, keys and
//! pad, scrolled by wheel, keys and d-pad, and pictured in both languages.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{CursorMoved, WindowEvent};
use my_golf_4_car::bukhanka::i18n::LocKey;
use my_golf_4_car::bukhanka::ui::credits::{CreditsList, Kind, entries};

use super::{
    Sent, Step, act, check, click, connect_a_pad, expect_focus, expect_screen, key, pad, pictures, send_key, shot, speak,
    widget, window_of,
};
use my_golf_4_car::bukhanka::i18n::Lang;

/// Where the list is scrolled to and how far it can be.
fn at(world: &mut World) -> Option<(f32, f32)> {
    let (node, at) = world.query_filtered::<(&ComputedNode, &ScrollPosition), With<CreditsList>>().iter(world).next()?;
    Some((at.y, ((node.content_size().y - node.size().y) * node.inverse_scale_factor).max(0.0)))
}

#[derive(Resource)]
struct Was(f32);

fn note() -> Step {
    act(|world| {
        let y = at(world).map_or(0.0, |at| at.0);
        world.insert_resource(Was(y));
    })
}

fn moved(what: &'static str, holds: impl Fn(f32, f32, f32) -> bool + Send + Sync + 'static) -> Step {
    act(move |world| {
        let was = world.resource::<Was>().0;
        let now = at(world);
        let ok = now.is_some_and(|(y, most)| holds(was, y, most));
        check(world, ok, format!("{what} (was {was:.0}, now {now:?})"));
    })
}

fn open() -> Step {
    act(|world| {
        let there = at(world).is_some() && widget(world, LocKey::MenuBack).is_some();
        check(world, there, "the credits are up");
    })
}

fn shut() -> Vec<Step> {
    vec![
        expect_screen(LocKey::MenuNewGame, "back on the first screen"),
        expect_focus(LocKey::MenuCredits),
        act(|world| {
            let gone = at(world).is_none();
            check(world, gone, "the list is gone");
        }),
    ]
}

/// Every crate and font of the list is in some text on screen.
fn everything_is_said() -> Step {
    act(|world| {
        let shown: String = world.query::<&Text>().iter(world).map(|t| format!("{}\n", t.0)).collect();
        let here = if cfg!(windows) { 'W' } else { 'L' };
        let missing: Vec<&str> = entries()
            .filter(|e| e.platforms.contains(here))
            .filter(|e| {
                let said = if e.kind == Kind::Crate { format!("{} {}", e.name, e.version) } else { e.name.to_owned() };
                !shown.contains(&said)
            })
            .map(|e| e.name)
            .collect();
        check(world, missing.is_empty(), format!("every part is on the page (missing {missing:?})"));
    })
}

fn wheel(lines: f32) -> Vec<Step> {
    vec![
        act(move |world| {
            let window = window_of(world);
            let scale = world.get::<Window>(window).map_or(1.0, Window::scale_factor);
            let middle = world
                .query_filtered::<&UiGlobalTransform, With<CreditsList>>()
                .iter(world)
                .next()
                .map(|t| t.translation / scale);
            let Some(position) = middle else { return };
            let to = CursorMoved { window, position, delta: None };
            world.resource_mut::<Sent>().pointer.push(WindowEvent::CursorMoved(to));
        }),
        Step::Frames(4),
        act(move |world| {
            let window = window_of(world);
            let turn = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: lines, window, phase: TouchPhase::Moved };
            world.resource_mut::<Sent>().pointer.push(WindowEvent::MouseWheel(turn));
        }),
        Step::Frames(6),
    ]
}

fn hold_pad(button: GamepadButton, seconds: f32) -> Vec<Step> {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let send = move |value: f32| {
        act(move |world: &mut World| {
            let Some(pad) = world.resource::<super::Log>().pad else { return };
            world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, button, value)));
        })
    };
    vec![send(1.0), Step::Seconds(seconds), send(0.0), Step::Frames(4)]
}

/// Both languages, at the top and at the crates.
fn both_languages(name: &str) -> Vec<Step> {
    let mut s = Vec::new();
    for (lang, tag) in [(Lang::Uk, "uk"), (Lang::En, "en")] {
        s.extend([speak(lang), Step::Seconds(0.7)]);
        s.extend(shot(format!("{name}_{tag}")));
    }
    s.extend([speak(Lang::Uk), Step::Seconds(0.7)]);
    s
}

pub fn script() -> Vec<Step> {
    let mut s = Vec::new();
    s.extend(pictures("menu_with_credits"));
    // By pointer.
    s.extend(click(LocKey::MenuCredits, true));
    s.extend([Step::Seconds(1.0), open(), expect_focus(LocKey::MenuBack), everything_is_said()]);
    s.extend(pictures("credits"));
    s.extend([note(), moved("the list opens at the top and is longer than its frame", |_, y, most| y == 0.0 && most > 1000.0)]);
    s.extend(wheel(-3.0));
    s.push(moved("the wheel scrolls down", |was, y, _| y > was + 10.0));
    s.push(note());
    s.extend(wheel(3.0));
    s.push(moved("the wheel scrolls back up", |was, y, _| y < was - 10.0));
    s.extend(click(LocKey::MenuBack, true));
    s.extend(shut());

    // By keys.
    s.extend(key(KeyCode::Enter));
    s.extend([Step::Frames(6), open(), note()]);
    s.extend(key(KeyCode::ArrowDown));
    s.push(moved("down goes down a step", |was, y, _| y > was + 40.0 && y < was + 90.0));
    s.push(note());
    s.extend(key(KeyCode::ArrowUp));
    s.push(moved("up comes back", |was, y, _| y < was - 40.0));
    s.push(note());
    s.extend(key(KeyCode::PageDown));
    s.push(moved("page down goes further", |was, y, _| y > was + 200.0));
    s.extend(key(KeyCode::End));
    s.push(moved("End goes to the bottom", |_, y, most| (y - most).abs() < 1.0));
    s.push(Step::Frames(4));
    s.extend(both_languages("credits_bottom"));
    s.extend(key(KeyCode::Home));
    s.push(moved("Home goes to the top", |_, y, _| y == 0.0));
    // As far as the data and the standard library.
    for _ in 0..7 {
        s.push(act(|world| send_key(world, KeyCode::ArrowDown, true)));
        s.push(Step::Frames(2));
        s.push(act(|world| send_key(world, KeyCode::ArrowDown, false)));
        s.push(Step::Frames(2));
    }
    s.extend(both_languages("credits_middle"));
    s.extend(key(KeyCode::PageDown));
    s.extend(both_languages("credits_std"));
    for _ in 0..2 {
        s.extend(key(KeyCode::PageDown));
    }
    s.extend(both_languages("credits_crates"));
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(6));
    s.extend(shut());

    // By pad.
    s.extend(connect_a_pad());
    s.extend(pad(GamepadButton::South));
    s.extend([Step::Frames(6), open(), expect_focus(LocKey::MenuBack), note()]);
    s.extend(pad(GamepadButton::DPadDown));
    s.push(moved("the d-pad goes down", |was, y, _| y > was + 40.0 && y < was + 90.0));
    s.push(note());
    s.extend(hold_pad(GamepadButton::DPadDown, 1.5));
    s.push(moved("held, it goes on by itself", |was, y, _| y > was + 600.0));
    s.push(note());
    s.extend(hold_pad(GamepadButton::DPadUp, 3.0));
    s.push(moved("held up, it comes back to the top", |was, y, _| was > 0.0 && y == 0.0));
    s.extend(pad(GamepadButton::East));
    s.push(Step::Frames(6));
    s.extend(shut());
    s.extend(pad(GamepadButton::South));
    s.extend([Step::Frames(6), open()]);
    s.extend(pad(GamepadButton::South));
    s.push(Step::Frames(6));
    s.extend(shut());
    s
}
