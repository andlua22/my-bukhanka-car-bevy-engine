//! The window part of `qa_ui`: full screen and vertical sync by pointer, keys and pad, in the real
//! window. `window` turns them in the main menu and takes the pictures; `boot` starts from a file
//! that asks for both to be other than usual.

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::ui::Checked;
use bevy::window::{Monitor, MonitorSelection, PresentMode, PrimaryMonitor, PrimaryWindow, WindowMode};
use my_golf_4_car::bukhanka::i18n::LocKey;
use my_golf_4_car::bukhanka::ui::settings_panel::Control;

use super::{Step, act, check, click, click_on, connect_a_pad, key, pad, pictures};

fn control(world: &mut World, want: Control) -> Option<Entity> {
    world.query::<(Entity, &Control)>().iter(world).find(|(_, c)| **c == want).map(|(e, _)| e)
}

fn press(want: Control) -> Vec<Step> {
    click_on(format!("{want:?}"), move |world| control(world, want), 0.3, true)
}

fn focus(want: Control) -> Step {
    act(move |world| match control(world, want) {
        Some(at) => world.resource_mut::<InputFocus>().set(at, FocusCause::Navigated),
        None => check(world, false, format!("there is a {want:?}")),
    })
}

/// The window is as said, and the two boxes say so.
fn expect(full: bool, vsync: Option<bool>) -> Step {
    act(move |world| {
        let window = world.query_filtered::<&Window, With<PrimaryWindow>>().single(world).expect("a window");
        let (mode, present) = (window.mode, window.present_mode);
        let size = (window.physical_width(), window.physical_height());
        let screens: Vec<(u32, u32, bool)> = world
            .query::<(&Monitor, Has<PrimaryMonitor>)>()
            .iter(world)
            .map(|(m, first)| (m.physical_width, m.physical_height, first))
            .collect();
        let want = if full { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
        check(world, mode == want, format!("the window mode is {mode:?}"));
        let covers = screens.iter().any(|&(w, h, _)| (w, h) == size);
        check(world, covers == full, format!("the window is {size:?} on screens {screens:?}"));
        if let Some(on) = vsync {
            let want = if on { PresentMode::Fifo } else { PresentMode::AutoNoVsync };
            check(world, present == want, format!("the present mode is {present:?}"));
        }
        let checked = |world: &mut World, c| control(world, c).map(|e| world.get::<Checked>(e).is_some());
        let box_full = checked(world, Control::Fullscreen);
        check(world, box_full == Some(full), format!("the full screen box is {box_full:?}"));
        if let Some(on) = vsync {
            let box_sync = checked(world, Control::Vsync);
            check(world, box_sync == Some(on), format!("the vertical sync box is {box_sync:?}"));
        }
    })
}

fn settle() -> Step {
    Step::Seconds(1.5)
}

fn open_settings() -> Vec<Step> {
    let mut s = click(LocKey::MenuSettings, true);
    s.push(Step::Frames(8));
    s
}

/// From the main menu, the window as the probe opened it.
pub fn script() -> Vec<Step> {
    let mut s = open_settings();
    s.push(expect(false, None));
    // By pointer.
    s.extend(press(Control::Fullscreen));
    s.extend([settle(), expect(true, None)]);
    s.extend(super::shot("window_fullscreen".to_owned()));
    s.extend(press(Control::Fullscreen));
    s.extend([settle(), expect(false, None)]);
    s.extend(press(Control::Vsync));
    s.extend([settle(), expect(false, Some(false))]);
    s.extend(press(Control::Vsync));
    s.extend([settle(), expect(false, Some(true))]);
    // By keys.
    s.push(focus(Control::Fullscreen));
    s.extend(key(KeyCode::Space));
    s.extend([settle(), expect(true, Some(true))]);
    s.extend(key(KeyCode::Enter));
    s.extend([settle(), expect(false, Some(true))]);
    // By pad.
    s.extend(connect_a_pad());
    s.push(focus(Control::Vsync));
    s.extend(pad(GamepadButton::South));
    s.extend([settle(), expect(false, Some(false))]);
    s.push(focus(Control::Fullscreen));
    s.extend(pad(GamepadButton::South));
    s.extend([settle(), expect(true, Some(false))]);
    s.extend(pad(GamepadButton::South));
    s.extend([settle(), expect(false, Some(false))]);
    s.extend(pictures("window_settings"));
    s
}

/// The file the `boot` part starts from.
pub const BOOT_FILE: &str = "(fullscreen: true, vsync: false)";

/// The window is as the file asks before anything was touched.
pub fn after_boot() -> Vec<Step> {
    let mut s = vec![settle()];
    s.push(act(|world| {
        let mode = world.query_filtered::<&Window, With<PrimaryWindow>>().single(world).map(|w| w.mode).ok();
        let want = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
        check(world, mode == Some(want), format!("full screen from the file ({mode:?})"));
    }));
    s.extend(open_settings());
    s.push(expect(true, Some(false)));
    s.extend(super::shot("window_boot".to_owned()));
    s
}
