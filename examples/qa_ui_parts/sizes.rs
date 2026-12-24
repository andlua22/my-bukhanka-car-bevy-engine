//! The sizes part of `qa_ui`: on every screen that has controls, at all three sizes, the arrows reach
//! each control, the pointer put on it hits it, and the buttons between the screens answer a click.

use bevy::input_focus::InputFocus;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;
use bevy::ui::{InteractionDisabled, UiGlobalTransform};
use bevy::ui::auto_directional_navigation::AutoDirectionalNavigation;
use bevy::ui_widgets::{Button, Checkbox, Slider};
use bevy::window::{CursorMoved, WindowEvent};
use my_golf_4_car::bukhanka::i18n::LocKey;
use my_golf_4_car::bukhanka::state::AppState;
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;
use my_golf_4_car::bukhanka::ui::overlay::{Tab, TabButton};

use super::settings::walk;
use super::tabs::expect_tab;
use super::{SIZES, Sent, Step, act, check, click, key, resize, until_state, widget, window_of};

type Widgets = Or<(With<Button>, With<Checkbox>, With<Slider>)>;

/// Puts the pointer on the middle of each control on screen in turn and asks what is under it.
fn sweep(what: String) -> Step {
    let mut queue: Vec<Entity> = Vec::new();
    let mut missed: Vec<String> = Vec::new();
    let (mut frame, mut count) = (0, 0);
    Step::Until(
        "the pointer over every control",
        120.0,
        Box::new(move |world| {
            if count == 0 {
                queue = world
                    .query_filtered::<(Entity, &InheritedVisibility), Widgets>()
                    .iter(world)
                    .filter(|(_, v)| v.get())
                    .map(|(e, _)| e)
                    .collect();
                count = queue.len();
                if count == 0 {
                    check(world, false, format!("{what}: there is a control on screen"));
                    return true;
                }
            }
            let Some(&target) = queue.last() else {
                check(world, missed.is_empty(), format!("{what}: the pointer hits all {count} controls {missed:?}"));
                return true;
            };
            let window = window_of(world);
            let size = world.get::<ComputedNode>(target).map_or(Vec2::ZERO, ComputedNode::size);
            let middle = world.get::<UiGlobalTransform>(target).map(|t| t.translation).unwrap_or_default();
            if frame == 0 {
                let Some(w) = world.get::<Window>(window) else { return true };
                let screen = Vec2::new(w.physical_width() as f32, w.physical_height() as f32);
                let (low, high) = (middle - size / 2.0, middle + size / 2.0);
                if low.min_element() < -1.0 || high.x > screen.x + 1.0 || high.y > screen.y + 1.0 {
                    missed.push(format!("{target} is off screen: {low:.0} to {high:.0}"));
                }
                let position = middle / w.scale_factor();
                let to = CursorMoved { window, position, delta: None };
                world.resource_mut::<Sent>().pointer.push(WindowEvent::CursorMoved(to));
            } else if frame == 4 {
                let hits: Vec<Entity> =
                    world.resource::<HoverMap>().0.values().flat_map(|hits| hits.keys().copied()).collect();
                let on_it = hits.into_iter().any(|mut at| {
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
                if !on_it {
                    missed.push(format!("{target} at {middle:.0} is covered"));
                }
                queue.pop();
            }
            frame = (frame + 1) % 5;
            false
        }),
    )
}

/// Arrows from whatever has the focus, or from any control if nothing has.
fn walk_from_focus(what: &'static str) -> Step {
    walk(what, |world| {
        let held = world.resource::<InputFocus>().get();
        held.filter(|&e| world.get::<AutoDirectionalNavigation>(e).is_some()).or_else(|| {
            world
                .query_filtered::<(Entity, &InheritedVisibility), With<AutoDirectionalNavigation>>()
                .iter(world)
                .find(|(_, v)| v.get())
                .map(|(e, _)| e)
        })
    })
}

fn at_each_size(steps: impl Fn(u32) -> Vec<Step>) -> Vec<Step> {
    let mut s = Vec::new();
    for (width, height) in SIZES {
        s.extend([resize(width, height), Step::Seconds(0.8)]);
        s.extend(steps(width));
    }
    s.extend([resize(1280, 720), Step::Seconds(0.8)]);
    s
}

fn controls(screen: &str, width: u32, walked: &'static str) -> Vec<Step> {
    vec![sweep(format!("{screen} at {width}")), walk_from_focus(walked), Step::Frames(4)]
}

/// Starts in the main menu and ends there, with the game having been played.
pub fn script(slot: String) -> Vec<Step> {
    let written = slot.clone();
    let mut s = at_each_size(|width| {
        let mut s = controls("the menu", width, "the menu");
        s.extend(click(LocKey::MenuSettings, true));
        s.push(Step::Frames(6));
        s.extend(controls("the menu's settings", width, "the menu's settings"));
        s.extend(click(LocKey::MenuBack, true));
        s.push(Step::Frames(6));
        s
    });
    // With a save there, New Game asks first.
    s.push(act(move |world| {
        std::fs::write(&slot, "()").expect("a slot in the output folder");
        world.insert_resource(SaveSlot(Some(slot.clone().into())));
    }));
    // The menu is built when its screen changes: a look at the settings and back shows the save.
    s.extend(click(LocKey::MenuSettings, true));
    s.push(Step::Frames(6));
    s.extend(click(LocKey::MenuBack, true));
    s.push(Step::Frames(6));
    s.extend(at_each_size(|width| {
        let mut s = vec![act(|world| {
            let live = widget(world, LocKey::MenuContinue).is_some_and(|e| world.get::<InteractionDisabled>(e).is_none());
            check(world, live, "Continue can be used when there is a save");
        })];
        s.extend(controls("the menu with a save", width, "the menu with a save"));
        s.extend(click(LocKey::MenuNewGame, true));
        s.push(Step::Frames(6));
        s.extend(controls("start over?", width, "start over?"));
        s.extend(click(LocKey::MenuStartOverNo, true));
        s.push(Step::Frames(6));
        s
    }));
    s.extend(click(LocKey::MenuNewGame, true));
    s.push(Step::Frames(6));
    s.extend(click(LocKey::MenuStartOverYes, true));
    s.extend([until_state(AppState::InGame), Step::Seconds(3.0)]);

    s.extend(at_each_size(|width| {
        let mut s = key(KeyCode::Escape);
        s.push(Step::Frames(8));
        for (tab, label) in [
            (Tab::Diagnostics, LocKey::TabDiagnostics),
            (Tab::Backpack, LocKey::TabBackpack),
            (Tab::Map, LocKey::TabMap),
            (Tab::Manual, LocKey::TabManual),
            (Tab::Settings, LocKey::MenuSettings),
        ] {
            s.extend(click(label, true));
            s.extend([Step::Frames(6), expect_tab(Some(tab), "a click on a tab button")]);
            s.push(sweep(format!("the {tab:?} tab at {width}")));
        }
        s.push(walk("the settings tab", |world| {
            world.query::<(Entity, &TabButton)>().iter(world).find(|(_, t)| t.0 == Tab::Settings).map(|(e, _)| e)
        }));
        s.push(Step::Frames(4));
        s.extend(click(LocKey::TabClose, true));
        s.extend([Step::Frames(6), expect_tab(None, "the header's button shuts")]);
        s
    }));
    s.push(act(move |_| drop(std::fs::remove_file(&written))));
    s
}
