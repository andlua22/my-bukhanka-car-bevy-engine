//! The settings part of `qa_ui`: every control of the panel by pointer, keys and pad, each checked
//! against what it does to the game, under the overlay and in the main menu.

use std::collections::VecDeque;

use avian3d::prelude::Position;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::ui::InteractionDisabled;
use bevy::ui::auto_directional_navigation::AutoDirectionalNavigation;
use bevy::ui_widgets::{Slider, SliderValue};
use bevy_atmos::{AtmosSun, knobs};
use my_golf_4_car::bukhanka::assets::BukhankaRoot;
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::environment::{GarageLightsState, ShopLampLight};
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, LocKey};
use my_golf_4_car::bukhanka::orders::OrdersState;
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::save::SaveNotice;
use my_golf_4_car::bukhanka::save::io::read;
use my_golf_4_car::bukhanka::settings::{GameSettings, SettingsFile};
use my_golf_4_car::bukhanka::state::AppState;
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;
use my_golf_4_car::bukhanka::ui::overlay::{Tab, TabButton};
use my_golf_4_car::bukhanka::ui::settings_panel::{ClockReading, Control, LanguageChoice};
use my_golf_4_car::bukhanka::ui::tabs::map::PX_PER_M;

use super::hud::teleport;
use super::{
    Log, Step, act, check, click, click_on, connect_a_pad, key, pad, pictures, resize, send_key, shot, speak, state, until_loaded,
    until_state,
};

fn control(world: &mut World, want: Control) -> Option<Entity> {
    world.query::<(Entity, &Control)>().iter(world).find(|(_, c)| **c == want).map(|(e, _)| e)
}

fn language(world: &mut World, want: Lang) -> Option<Entity> {
    world.query::<(Entity, &LanguageChoice)>().iter(world).find(|(_, c)| c.0 == want).map(|(e, _)| e)
}

fn focus_on(world: &mut World, entity: Option<Entity>) {
    match entity {
        Some(entity) => world.resource_mut::<InputFocus>().set(entity, FocusCause::Navigated),
        None => check(world, false, "there is a widget to focus"),
    }
}

pub fn focus_language(lang: Lang) -> Step {
    act(move |world| {
        let at = language(world, lang);
        focus_on(world, at);
    })
}

fn focus(want: Control) -> Step {
    act(move |world| {
        let at = control(world, want);
        focus_on(world, at);
    })
}

/// A click on the control, `along` of the way across it.
fn press_at(want: Control, along: f32) -> Vec<Step> {
    click_on(format!("{want:?}"), move |world| control(world, want), along, true)
}

fn press(want: Control) -> Vec<Step> {
    press_at(want, 0.5)
}

fn expect(what: &'static str, mut holds: impl FnMut(&mut World) -> bool + Send + Sync + 'static) -> Step {
    act(move |world| {
        let ok = holds(world);
        check(world, ok, what);
    })
}

fn settings(world: &World) -> GameSettings {
    world.resource::<GameSettings>().clone()
}

fn camera_has<C: Component>(world: &mut World) -> bool {
    world.query_filtered::<(), (With<PlayerCamera>, With<C>)>().iter(world).next().is_some()
}

fn fov_deg(world: &mut World) -> f32 {
    match world.query_filtered::<&Projection, With<PlayerCamera>>().iter(world).next() {
        Some(Projection::Perspective(p)) => p.fov.to_degrees(),
        _ => 0.0,
    }
}

/// The sun's two kinds of shadow, and how many garage lamps cast one.
fn shadows(world: &mut World) -> (bool, bool, usize) {
    let sun = world.query_filtered::<&DirectionalLight, With<AtmosSun>>().iter(world).next().cloned();
    let lamps = world.query_filtered::<&SpotLight, With<ShopLampLight>>().iter(world).filter(|l| l.shadow_maps_enabled).count();
    let (maps, contact) = sun.map_or((false, false), |s| (s.shadow_maps_enabled, s.contact_shadows_enabled));
    (maps, contact, lamps)
}

fn lit_lamps(world: &mut World) -> usize {
    world.query_filtered::<&SpotLight, With<ShopLampLight>>().iter(world).filter(|l| l.intensity > 0.0).count()
}

fn fog_knobs() -> (f32, f32) {
    (knobs::get("fog.distance", -1.0), knobs::get("shafts.strength", -1.0))
}

#[derive(Resource)]
struct Before {
    fog: (f32, f32),
    lamps: (usize, usize),
}

/// The four switches of the picture, off and on again, each by `use_it`.
fn graphics(use_it: impl Fn(Control) -> Vec<Step>) -> Vec<Step> {
    let mut s = vec![act(|world| {
        let lamps = (shadows(world).2, lit_lamps(world));
        println!("QA before: fog {:?}, {} lamps cast shadows, {} lit", fog_knobs(), lamps.0, lamps.1);
        world.insert_resource(Before { fog: fog_knobs(), lamps });
    })];
    s.extend(use_it(Control::Ssao));
    s.extend([Step::Frames(6), expect("SSAO off: setting, knob and camera", |w| {
        settings(w).ssao == Some(false) && knobs::get("ssao.enabled", 1.0) == 0.0 && !camera_has::<ScreenSpaceAmbientOcclusion>(w)
    })]);
    s.extend(use_it(Control::Ssao));
    s.extend([Step::Frames(6), expect("SSAO on again", |w| {
        settings(w).ssao == Some(true) && knobs::get("ssao.enabled", 0.0) == 1.0 && camera_has::<ScreenSpaceAmbientOcclusion>(w)
    })]);

    s.extend(use_it(Control::Taa));
    s.extend([Step::Frames(6), expect("TAA off: nothing of it stays on the camera", |w| {
        !settings(w).taa
            && !camera_has::<TemporalAntiAliasing>(w)
            && !camera_has::<TemporalJitter>(w)
            && !camera_has::<MipBias>(w)
    })]);
    s.extend(use_it(Control::Taa));
    s.extend([Step::Frames(6), expect("TAA on again", |w| {
        settings(w).taa && camera_has::<TemporalAntiAliasing>(w) && camera_has::<TemporalJitter>(w)
    })]);

    s.extend(use_it(Control::Fog));
    s.extend([Step::Frames(6), expect("fog off: haze and shafts gone", |w| {
        settings(w).fog == Some(false) && fog_knobs() == (0.0, 0.0) && !camera_has::<DistanceFog>(w) && !camera_has::<bevy::light::VolumetricFog>(w)
    })]);
    s.extend(use_it(Control::Fog));
    s.extend([Step::Frames(6), expect("fog on again, as it was", |w| {
        let was = w.resource::<Before>().fog;
        settings(w).fog == Some(true) && fog_knobs() == was && camera_has::<DistanceFog>(w) && camera_has::<bevy::light::VolumetricFog>(w)
    })]);

    s.extend(use_it(Control::Shadows));
    s.extend([Step::Frames(8), expect("shadows off: sun, contact and lamps", |w| {
        !settings(w).shadows && shadows(w) == (false, false, 0) && !camera_has::<ContactShadows>(w)
    })]);
    s.extend(use_it(Control::Shadows));
    s.extend([Step::Frames(8), expect("shadows on again", |w| {
        let lamps = w.resource::<Before>().lamps.0;
        settings(w).shadows && shadows(w) == (true, true, lamps) && camera_has::<ContactShadows>(w)
    })]);

    s.extend(use_it(Control::Lamps));
    s.extend([Step::Frames(6), expect("lamps out", |w| !w.resource::<GarageLightsState>().on && lit_lamps(w) == 0)]);
    s.extend(use_it(Control::Lamps));
    s.extend([Step::Frames(6), expect("lamps lit again", |w| {
        let lit = w.resource::<Before>().lamps.1;
        w.resource::<GarageLightsState>().on && lit_lamps(w) == lit && lit > 0
    })]);

    s.extend(use_it(Control::InvertY));
    s.extend([Step::Frames(4), expect("Y inverted", |w| settings(w).invert_y)]);
    s.extend(use_it(Control::InvertY));
    s.extend([Step::Frames(4), expect("Y as it was", |w| !settings(w).invert_y)]);
    s
}

const VOLUMES: [Control; 5] =
    [Control::Master, Control::Engine, Control::Effects, Control::Ambient, Control::Interface];

fn volume(world: &World, which: Control) -> f32 {
    let v = settings(world).volume;
    match which {
        Control::Master => v.master,
        Control::Engine => v.engine,
        Control::Effects => v.effects,
        Control::Ambient => v.ambient,
        _ => v.interface,
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.06
}

/// Every slider at its ends and in its middle, by the pointer.
fn sliders_by_pointer() -> Vec<Step> {
    let mut s = Vec::new();
    for (along, fov) in [(0.0, 60.0), (1.0, 100.0), (0.5, 80.0)] {
        s.extend(press_at(Control::Fov, along));
        s.extend([Step::Frames(4), act(move |world| {
            let (set, seen) = (settings(world).fov_deg, fov_deg(world));
            let ok = (set - fov).abs() <= 1.0 && (seen - set).abs() < 0.1;
            check(world, ok, format!("field of view {set} set, {seen:.1} on the camera, under the overlay"));
        })]);
    }
    for which in VOLUMES {
        for (along, want) in [(0.0, 0.0), (1.0, 1.0), (0.5, 0.5)] {
            s.extend(press_at(which, along));
            s.push(act(move |world| {
                let got = volume(world, which);
                check(world, near(got, want), format!("{which:?} is {got}, wanted about {want}"));
            }));
        }
        // Back to full.
        s.extend(press_at(which, 1.0));
    }
    for (along, want) in [(0.0, 0.2), (1.0, 3.0), (0.33, 1.1)] {
        s.extend(press_at(Control::Sensitivity, along));
        s.push(act(move |world| {
            let got = settings(world).mouse_sensitivity;
            check(world, (got - want).abs() < 0.25, format!("sensitivity {got}, wanted about {want}"));
        }));
    }
    s
}

const HOURS: [f32; 5] = [6.5, 10.5, 13.0, 17.75, 22.5];
const WEATHERS: [WeatherPreset; 5] = [
    WeatherPreset::Overcast,
    WeatherPreset::FoggyMorning,
    WeatherPreset::Rain,
    WeatherPreset::Snowfall,
    WeatherPreset::Clear,
];

/// What the time card says against the clock of the game.
fn clock_reads() -> Step {
    act(|world| {
        let hours = world.resource::<bevy_atmos::time::TimeOfDay>().hours;
        let minutes = (hours * 60.0 + 0.01) as u32 % (24 * 60);
        let want = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        let said = world.query_filtered::<&Text, With<ClockReading>>().iter(world).next().map(|t| t.0.clone());
        let right = said.as_ref().is_some_and(|s| s.ends_with(&want));
        check(world, right, format!("the time card says {said:?} at {want}"));
    })
}

fn marked(world: &mut World) -> Vec<Control> {
    world
        .query::<(&Control, &my_golf_4_car::bukhanka::ui::theme::Chosen)>()
        .iter(world)
        .filter(|(_, chosen)| chosen.0)
        .map(|(c, _)| *c)
        .collect()
}

fn time_and_weather() -> Vec<Step> {
    let mut s = Vec::new();
    for hour in HOURS {
        s.extend(press(Control::Hour(hour)));
        s.extend([Step::Frames(6), act(move |world| {
            let shown = world.resource::<bevy_atmos::time::TimeOfDay>().hours;
            check(world, (shown - hour).abs() < 0.05, format!("the clock is at {shown:.2}, wanted {hour}"));
        }), clock_reads()]);
    }
    for preset in WEATHERS {
        s.extend(press(Control::Weather(preset)));
        s.extend([Step::Frames(6), act(move |world| {
            let now = world.resource::<AtmosControlState>().preset;
            let rain = knobs::get("weather.rain", 0.0);
            let right = now == preset && (rain > 0.0) == (preset == WeatherPreset::Rain);
            let marked = marked(world);
            check(world, right && marked == [Control::Weather(preset)], format!("{preset:?} is in force and marked ({now:?}, {marked:?})"));
        })]);
    }
    // Snow and a late hour first, so that there is something to give up. The probe starts in a clean
    // folder: there is no look file, and the look is the game's own.
    s.extend(press(Control::Weather(WeatherPreset::Snowfall)));
    s.extend(press(Control::Hour(22.5)));
    s.push(Step::Frames(6));
    s.extend(press(Control::SavedLook));
    s.extend([Step::Frames(6), act(|world| {
        let now = settings(world);
        let hours = world.resource::<bevy_atmos::time::TimeOfDay>().hours;
        let (snow, cover) = (knobs::get("weather.snow", 0.0), knobs::get("sky.cover", -1.0));
        let marked = marked(world);
        let back = now.follows_the_look()
            && (hours - 10.5).abs() < 0.05
            && snow == 0.0
            && (cover - 0.28).abs() < 0.001
            && marked == [Control::SavedLook];
        check(world, back, format!("the look is back at once: hour {hours:.2}, snow {snow}, cover {cover}, marked {marked:?}"));
    }), clock_reads()]);
    s
}

/// Every widget on screen that keys can use, found by walking with the arrows from `start`.
pub fn walk(what: &'static str, start: impl Fn(&mut World) -> Option<Entity> + Send + Sync + 'static) -> Step {
    const KEYS: [KeyCode; 4] = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight];
    let mut queue: VecDeque<(Entity, usize)> = VecDeque::new();
    let mut seen: Vec<Entity> = Vec::new();
    let mut frame = 0;
    Step::Until(
        "the walk over the widgets",
        120.0,
        Box::new(move |world| {
            if seen.is_empty() {
                let Some(first) = start(world) else {
                    check(world, false, format!("{what}: there is a widget to start at"));
                    return true;
                };
                seen.push(first);
                queue.extend((0..4).map(|k| (first, k)));
            }
            let Some(&(from, k)) = queue.front() else {
                let all: Vec<Entity> = world
                    .query_filtered::<(Entity, &InheritedVisibility), (With<AutoDirectionalNavigation>, Without<InteractionDisabled>)>()
                    .iter(world)
                    .filter(|(_, v)| v.get())
                    .map(|(e, _)| e)
                    .collect();
                let missed: Vec<String> = all
                    .iter()
                    .filter(|e| !seen.contains(e))
                    .map(|&e| {
                        let name = world.get::<Control>(e).map(|c| format!("{c:?}"));
                        name.unwrap_or_else(|| format!("{:?}", world.get::<LanguageChoice>(e)))
                    })
                    .collect();
                let n = all.len();
                check(world, missed.is_empty(), format!("{what}: the arrows reach all {n} widgets, not {missed:?}"));
                return true;
            };
            // Left and right on a slider turn it.
            if k >= 2 && world.get::<Slider>(from).is_some() {
                queue.pop_front();
                return false;
            }
            match frame {
                0 => world.resource_mut::<InputFocus>().set(from, FocusCause::Navigated),
                1 => send_key(world, KEYS[k], true),
                3 => send_key(world, KEYS[k], false),
                5 => {
                    if let Some(to) = world.resource::<InputFocus>().get()
                        && !seen.contains(&to)
                        && world.get::<AutoDirectionalNavigation>(to).is_some()
                    {
                        seen.push(to);
                        queue.extend((0..4).map(|k| (to, k)));
                    }
                    queue.pop_front();
                }
                _ => {}
            }
            frame = (frame + 1) % 6;
            false
        }),
    )
}

fn by_keys() -> Vec<Step> {
    use KeyCode::{ArrowLeft, ArrowRight, Enter, Space};
    // Enter switches off, Space on again.
    let mut s = graphics(|which| {
        vec![
            focus(which),
            Step::Frames(2),
            act(move |world| {
                let checked = control(world, which).is_some_and(|e| world.get::<bevy::ui::Checked>(e).is_some());
                // InvertY starts off, the rest on.
                let off_now = if which == Control::InvertY { checked } else { !checked };
                send_key(world, if off_now { Space } else { Enter }, true);
            }),
            Step::Frames(3),
            act(|world| {
                send_key(world, Enter, false);
                send_key(world, Space, false);
            }),
            Step::Frames(3),
        ]
    });
    for (which, start) in [(Control::Fov, 80.0), (Control::Master, 1.0), (Control::Engine, 1.0)] {
        let get = move |world: &World| if which == Control::Fov { settings(world).fov_deg } else { volume(world, which) };
        let step = if which == Control::Fov { 1.0 } else { 0.05 };
        s.extend([focus(which), Step::Frames(2)]);
        s.extend(key(ArrowLeft));
        s.push(act(move |world| {
            let got = get(world);
            check(world, (got - (start - step)).abs() < 0.001, format!("left turns {which:?} down to {got}"));
            let shown = control(world, which).and_then(|e| world.get::<SliderValue>(e)).map(|v| v.0);
            check(world, shown.is_some_and(|v| (v - got).abs() < 0.001), format!("its thumb says {shown:?}"));
        }));
        s.extend(key(ArrowRight));
        s.push(act(move |world| {
            let got = get(world);
            check(world, (got - start).abs() < 0.001, format!("right turns {which:?} back up to {got}"));
        }));
    }
    s.extend([focus(Control::Hour(13.0)), Step::Frames(2)]);
    s.extend(key(Enter));
    s.extend([Step::Frames(4), expect("Enter on a time", |w| {
        (w.resource::<bevy_atmos::time::TimeOfDay>().hours - 13.0).abs() < 0.05
    })]);
    s.extend([focus(Control::Weather(WeatherPreset::Rain)), Step::Frames(2)]);
    s.extend(key(Space));
    s.extend([Step::Frames(4), expect("Space on a weather", |w| {
        w.resource::<AtmosControlState>().preset == WeatherPreset::Rain
    })]);
    s.extend([focus(Control::Weather(WeatherPreset::Clear)), Step::Frames(2)]);
    s.extend(key(Enter));
    s.extend([focus_language(Lang::En), Step::Frames(2)]);
    s.extend(key(Enter));
    s.extend([Step::Frames(4), expect("Enter on a language", |w| {
        w.resource::<my_golf_4_car::bukhanka::i18n::Loc>().lang == Lang::En
    })]);
    s.extend([focus_language(Lang::Uk), Step::Frames(2)]);
    s.extend(key(Enter));
    s
}

fn by_pad() -> Vec<Step> {
    let mut s = connect_a_pad();
    s.extend([focus(Control::Effects), Step::Frames(2)]);
    s.extend(pad(GamepadButton::DPadLeft));
    s.push(expect("the d-pad turns a slider down", |w| (settings(w).volume.effects - 0.95).abs() < 0.001));
    s.extend(pad(GamepadButton::DPadRight));
    s.push(expect("and up", |w| (settings(w).volume.effects - 1.0).abs() < 0.001));
    s.extend([focus(Control::InvertY), Step::Frames(2)]);
    s.extend(pad(GamepadButton::South));
    s.push(expect("the pad's lower button ticks a box", |w| settings(w).invert_y));
    s.extend(pad(GamepadButton::South));
    s.push(expect("and unticks it", |w| !settings(w).invert_y));
    s.push(act(|world| {
        let pad = world.resource_mut::<Log>().pad.take();
        if let Some(pad) = pad {
            world.despawn(pad);
        }
    }));
    s
}

fn van_at(world: &mut World) -> Vec3 {
    world.query_filtered::<&Transform, With<BukhankaRoot>>().iter(world).next().map_or(Vec3::MAX, |t| t.translation)
}

/// Looks at the yard from this place with this heading, with the overlay shut.
fn view(name: &'static str, spot: Vec2, yaw: f32, pitch: f32) -> Vec<Step> {
    let mut s = vec![act(move |world| {
        teleport(world, spot);
        if let Ok(mut player) = world.query::<&mut FirstPersonPlayer>().single_mut(world) {
            (player.yaw, player.pitch) = (yaw, pitch);
        }
    })];
    s.push(Step::Seconds(1.5));
    s.extend(shot(name.to_owned()));
    s
}

/// Opens the settings, does `steps` there and shuts them.
fn there(steps: Vec<Step>) -> Vec<Step> {
    let mut s = key(KeyCode::Escape);
    s.push(Step::Frames(6));
    s.extend(steps);
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(6));
    s
}

/// What the picture settings do to the picture, to be looked at.
fn pictures_of_effects() -> Vec<Step> {
    // From the middle of the left wall, the van side on.
    let spot = Vec2::new(-3.5, 0.6);
    let shots = |name| view(name, spot, -std::f32::consts::FRAC_PI_2, -0.15);
    let mut s = there(press(Control::Hour(13.0)));
    s.extend(shots("fx_default"));
    s.extend(there(press_at(Control::Fov, 0.0)));
    s.extend(shots("fx_fov60"));
    s.extend(there(press_at(Control::Fov, 1.0)));
    s.extend(shots("fx_fov100"));
    s.extend(there(press_at(Control::Fov, 0.3)));
    for (which, name) in [(Control::Ssao, "fx_no_ssao"), (Control::Taa, "fx_no_taa"), (Control::Shadows, "fx_no_shadows")] {
        s.extend(there(press(which)));
        s.extend(shots(name));
        s.extend(there(press(which)));
    }
    s.extend(shots("fx_again"));
    let road = |name| view(name, Vec2::new(0.5, 16.0), std::f32::consts::PI, 0.0);
    s.extend(there(press(Control::Weather(WeatherPreset::FoggyMorning))));
    s.push(Step::Seconds(2.0));
    s.extend(road("fx_fog_on"));
    s.extend(there(press(Control::Fog)));
    s.extend(road("fx_fog_off"));
    s.extend(there(press(Control::Fog)));
    s.extend(road("fx_fog_back"));
    let mut back = press(Control::Weather(WeatherPreset::Clear));
    back.extend(press(Control::Hour(10.5)));
    s.extend(there(back));
    s
}

#[derive(Resource)]
struct Clock {
    hours: f32,
    order_s: Option<f32>,
    virtual_s: f32,
}

fn clock(world: &World) -> Clock {
    Clock {
        hours: world.resource::<bevy_atmos::time::TimeOfDay>().hours,
        order_s: world.resource::<OrdersState>().active.as_ref().map(|o| o.time_left_s),
        virtual_s: world.resource::<Time<Virtual>>().elapsed_secs(),
    }
}

/// Where the van's mark is on the map, window pixels: the only mark of its size.
fn van_mark(world: &mut World) -> Option<Vec2> {
    let size = Vec2::new(1.94, 4.3) * PX_PER_M;
    let map = world.query::<(Entity, &Name)>().iter(world).find(|(_, n)| n.as_str() == "Map").map(|(e, _)| e)?;
    let marks: Vec<Entity> = world.get::<Children>(map)?.iter().collect();
    marks.into_iter().find_map(|mark| {
        let node = world.get::<ComputedNode>(mark)?;
        let logical = node.size() * node.inverse_scale_factor;
        (logical.distance(size) < 1.5).then(|| world.get::<UiGlobalTransform>(mark).map(|t| t.translation))?
    })
}

#[derive(Resource)]
struct MarkAt(Vec2);

/// Opens the map and shuts it again, keeping or checking where the van is on it.
fn look_at_the_map(then: impl Fn(&mut World, Vec2) + Send + Sync + 'static, name: &'static str) -> Vec<Step> {
    let mut s = key(KeyCode::Tab);
    s.push(Step::Frames(6));
    s.push(act(move |world| match van_mark(world) {
        Some(at) => then(world, at),
        None => check(world, false, "the van is on the map"),
    }));
    s.extend(shot(name.to_owned()));
    s.extend(key(KeyCode::Tab));
    s.push(Step::Frames(6));
    s
}

fn put_the_van(to: Vec3) -> Step {
    act(move |world| {
        let mut van = world.query_filtered::<(&mut Transform, &mut Position), With<BukhankaRoot>>();
        if let Ok((mut at, mut position)) = van.single_mut(world) {
            (at.translation, position.0) = (to, to);
        }
    })
}

/// The clock, the order's timer and the game's time under the overlay; and the map against the
/// compass, with the van driven, as it were, toward +X.
fn world_and_map() -> Vec<Step> {
    let mut s = key(KeyCode::Escape);
    s.extend([Step::Frames(6), act(|world| {
        let now = clock(world);
        world.insert_resource(now);
    }), Step::Seconds(3.0), act(|world| {
        let (was, now) = (world.remove_resource::<Clock>().unwrap(), clock(world));
        let still = was.hours == now.hours && was.order_s == now.order_s && was.virtual_s == now.virtual_s;
        check(world, still, format!(
            "under the overlay nothing moves: hour {:.4} to {:.4}, order {:?} to {:?}",
            was.hours, now.hours, was.order_s, now.order_s
        ));
    })]);
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(6));
    s.push(act(|world| *world.resource_mut::<Tab>() = Tab::Map));
    s.extend(look_at_the_map(|world, at| world.insert_resource(MarkAt(at)), "map_van_home"));
    s.extend([put_the_van(Vec3::new(14.0, 0.1, 0.0)), Step::Seconds(1.0)]);
    s.extend(look_at_the_map(
        |world, at| {
            let was = world.resource::<MarkAt>().0;
            let moved = at - was;
            check(world, moved.x > 50.0 && moved.y.abs() < 8.0, format!("14 m toward +X, the mark goes right: {moved:?}"));
        },
        "map_van_east",
    ));
    // Home again for what follows.
    s.extend([put_the_van(Vec3::new(0.0, 0.04, 0.0)), Step::Seconds(2.0)]);
    // What the panel says of F9 holds in play.
    s.extend(key(KeyCode::F9));
    s.extend([Step::Seconds(1.0), expect("F9 opens the atmosphere editor in play", |_| bevy_atmos::editor::open())]);
    s.extend(shot("f9_editor".to_owned()));
    s.extend(key(KeyCode::F9));
    s.extend([Step::Seconds(1.0), expect("and shuts it", |_| !bevy_atmos::editor::open())]);
    s
}

/// How far the view turns, right and up, for this much of the mouse, in play.
#[derive(Resource)]
struct Turns(Vec<Vec2>);

fn moved_mouse(sensitivity: f32, invert_y: bool) -> Vec<Step> {
    vec![
        act(move |world| {
            let mut settings = world.resource_mut::<GameSettings>();
            (settings.mouse_sensitivity, settings.invert_y) = (sensitivity, invert_y);
            let mut player = world.query::<&mut FirstPersonPlayer>();
            if let Ok(mut player) = player.single_mut(world) {
                (player.yaw, player.pitch) = (0.0, 0.0);
            }
        }),
        Step::Frames(3),
        // The look system reads this later in the same frame.
        act(|world| world.resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(100.0, 50.0)),
        Step::Frames(2),
        act(|world| {
            let mut player = world.query::<&FirstPersonPlayer>();
            let Ok(player) = player.single(world) else { return };
            let turned = Vec2::new(-player.yaw, player.pitch);
            world.resource_mut::<Turns>().0.push(turned);
        }),
    ]
}

fn mouse_look() -> Vec<Step> {
    let mut s = vec![act(|world| world.insert_resource(Turns(Vec::new())))];
    for (sensitivity, invert) in [(1.0, false), (2.0, false), (1.0, true)] {
        s.extend(moved_mouse(sensitivity, invert));
    }
    s.push(act(|world| {
        let seen = world.resource::<Turns>().0.clone();
        let [once, twice, inverted] = seen[..] else {
            check(world, false, format!("three turns of the view ({seen:?})"));
            return;
        };
        // The mouse moved right and towards the player: the view turns right and down.
        check(world, once.x > 0.1 && once.y < -0.05, format!("the mouse turns the view ({once:?})"));
        check(world, (twice - once * 2.0).length() < 0.01, format!("twice the sensitivity, twice the turn ({twice:?})"));
        let flipped = Vec2::new(once.x, -once.y);
        check(world, (inverted - flipped).length() < 0.01, format!("inverted, up is down ({inverted:?})"));
        let mut settings = world.resource_mut::<GameSettings>();
        (settings.mouse_sensitivity, settings.invert_y) = (1.0, false);
    }));
    s
}

fn said(world: &World, what: LocKey) -> bool {
    world.resource::<SaveNotice>().0.as_ref().is_some_and(|(msg, _)| *msg == what.into())
}

/// Save writes the slot and says so; Load asks first, and on the yes puts the world back from it and
/// shuts the overlay, which is opened again for what follows.
fn save_and_load() -> Vec<Step> {
    let mut s = press(Control::Save);
    s.extend([Step::Seconds(1.0), expect("Save writes the game and says so", |w| {
        let slot = w.resource::<SaveSlot>().0.clone().expect("a slot in the output folder");
        said(w, LocKey::SaveDone) && read(&slot).is_ok_and(|l| !l.backup)
    })]);
    s.extend(press(Control::Load));
    s.extend([Step::Frames(6), expect("Load asks before anything happens", |w| {
        state(w) == AppState::InGame && w.resource::<LookCaptureState>().menu_open
    })]);
    s.extend(press(Control::LoadNo));
    s.push(Step::Frames(6));
    s.extend(press(Control::Load));
    s.push(Step::Frames(6));
    s.extend(press(Control::LoadYes));
    s.extend([until_loaded(), Step::Seconds(1.0), expect("Load ends in the game, the overlay shut", |w| {
        !w.resource::<LookCaptureState>().menu_open && state(w) == AppState::InGame
    })]);
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(8));
    s
}

/// Under the overlay. Ends with it shut.
pub fn script() -> Vec<Step> {
    let mut s = vec![resize(1280, 720), speak(Lang::Uk), Step::Seconds(1.0)];
    s.extend([act(|world| teleport(world, Vec2::new(-2.2, 2.6))), Step::Seconds(1.0)]);
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(6));
    s.extend(pictures("settings_tab"));
    for (w, h, name) in [(1280, 800, "settings_tab_16x10"), (1024, 768, "settings_tab_4x3")] {
        s.extend([resize(w, h), Step::Seconds(0.8)]);
        s.extend(shot(name.to_owned()));
    }
    s.extend([resize(1280, 720), Step::Seconds(0.8)]);
    s.push(walk("the settings tab", |world| {
        world.query::<(Entity, &TabButton)>().iter(world).find(|(_, t)| t.0 == Tab::Settings).map(|(e, _)| e)
    }));

    // Pointer.
    s.extend(graphics(press));
    s.extend(sliders_by_pointer());
    s.extend(time_and_weather());
    s.extend(save_and_load());
    for (lang, key) in [(Lang::En, LocKey::LanguageEnglish), (Lang::Uk, LocKey::LanguageUkrainian)] {
        s.extend(click(key, true));
        s.push(act(move |world| {
            let now = world.resource::<my_golf_4_car::bukhanka::i18n::Loc>().lang;
            check(world, now == lang, format!("the language is {lang:?}"));
        }));
    }

    s.extend(by_keys());
    s.extend(by_pad());

    // The van, moved off and turned, comes home.
    s.push(act(|world| {
        let mut van = world.query_filtered::<(&mut Transform, &mut Position), With<BukhankaRoot>>();
        if let Ok((mut at, mut position)) = van.single_mut(world) {
            let away = Vec3::new(3.0, 0.3, 17.0);
            (at.translation, at.rotation, position.0) = (away, Quat::from_rotation_y(1.0), away);
        }
    }));
    s.extend([Step::Frames(6), expect("the van is off", |w| van_at(w).z > 10.0)]);
    s.extend(press(Control::ResetVan));
    s.extend([Step::Frames(4), expect("reset puts it home at once", |w| van_at(w).distance(Vec3::new(0.0, 0.04, 0.0)) < 0.02)]);
    s.extend(key(KeyCode::Escape));
    s.extend([Step::Seconds(4.0), expect("and it stays there when the world runs on", |w| {
        let at = van_at(w);
        let sim = w.resource::<EngineSimState>();
        println!("QA van at {at:.3}, speed {:.3}, handbrake {}", sim.veh_speed, sim.handbrake);
        at.xz().length() < 0.1 && at.y.abs() < 0.25 && sim.handbrake
    })]);
    s.extend(view("van_reset", Vec2::new(-3.5, 0.6), -std::f32::consts::FRAC_PI_2, -0.15));

    s.extend(pictures_of_effects());
    s.extend(mouse_look());
    s.extend(world_and_map());
    s
}

/// The same panel inside the main menu, from its first screen and back to it.
pub fn in_the_menu() -> Vec<Step> {
    let mut s = vec![resize(1280, 720), speak(Lang::Uk), Step::Seconds(1.0)];
    s.extend(click(LocKey::MenuSettings, true));
    s.push(Step::Frames(6));
    s.extend(pictures("menu_settings"));
    for (w, h, name) in [(1280, 800, "menu_settings_16x10"), (1024, 768, "menu_settings_4x3")] {
        s.extend([resize(w, h), Step::Seconds(0.8)]);
        s.extend(shot(name.to_owned()));
    }
    s.extend([resize(1280, 720), Step::Seconds(0.8)]);
    s.push(walk("the menu's settings", |world| {
        let at = world.resource::<InputFocus>().get();
        at.filter(|&e| world.get::<AutoDirectionalNavigation>(e).is_some())
    }));
    // No game is in play behind the menu: Save and Load are not to be had there.
    for dead in [Control::Save, Control::Load] {
        s.extend(click_on(format!("{dead:?}"), move |world| control(world, dead), 0.5, false));
    }
    s.extend(graphics(press));
    s.extend(press_at(Control::Fov, 1.0));
    s.extend([Step::Frames(4), expect("the menu shows the new field of view", |w| (fov_deg(w) - 100.0).abs() < 0.5)]);
    s.extend(press_at(Control::Fov, 0.3));
    s.extend(press_at(Control::Ambient, 0.5));
    s.extend(press_at(Control::Ambient, 1.0));
    s.extend(press(Control::Hour(17.75)));
    s.extend(press(Control::Weather(WeatherPreset::Overcast)));
    s.extend([Step::Seconds(1.0), expect("still in the menu", |w| state(w) == AppState::MainMenu)]);
    s.extend(shot("menu_settings_dusk".to_owned()));
    s.extend([put_the_van(Vec3::new(1.5, 0.1, 8.0)), Step::Seconds(1.0)]);
    s.extend(press(Control::ResetVan));
    s.extend([Step::Seconds(1.0), expect("reset works behind the menu too", |w| van_at(w).xz().length() < 0.1)]);
    s.extend(press(Control::Weather(WeatherPreset::Clear)));
    s.extend(press(Control::Hour(10.5)));
    s.extend(click(LocKey::MenuBack, true));
    s.push(Step::Frames(6));
    s.push(act(|world| {
        let there = super::widget(world, LocKey::MenuNewGame).is_some();
        check(world, there, "Back leads to the first screen");
    }));
    s.extend(shot("menu_after_settings".to_owned()));
    s
}

fn file_text(world: &World) -> String {
    let path = world.resource::<SettingsFile>().0.clone().expect("a settings file");
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Every setting away from its default, by the pointer in the main menu. The last change is followed
/// at once by Quit, so that it has to be written on the way out.
pub fn change_all() -> Vec<Step> {
    let mut s = vec![resize(1280, 720), Step::Seconds(1.0)];
    s.push(expect("there is no settings file to begin with", |w| file_text(w).is_empty()));
    s.extend(click(LocKey::MenuSettings, true));
    s.push(Step::Frames(6));
    s.extend(click(LocKey::LanguageEnglish, true));
    for which in [Control::Ssao, Control::Taa, Control::Fog, Control::Shadows, Control::InvertY] {
        s.extend(press(which));
    }
    s.extend(press_at(Control::Fov, 1.0));
    s.extend(press_at(Control::Sensitivity, 1.0));
    s.extend(press_at(Control::Master, 0.5));
    s.extend(press_at(Control::Ambient, 0.0));
    s.extend(press(Control::Hour(17.75)));
    s.extend(press(Control::Weather(WeatherPreset::Rain)));
    s.push(Step::Seconds(1.5));
    s.push(expect("they are on disk after a moment's quiet", |w| file_text(w).contains("weather: Some(Rain)")));
    s.extend(shot("restart_chosen".to_owned()));
    s.extend(click(LocKey::MenuBack, true));
    s.push(Step::Frames(6));
    s.extend(click(LocKey::MenuSettings, true));
    s.push(Step::Frames(6));
    s.extend(press_at(Control::Effects, 0.0));
    s.extend(click(LocKey::MenuBack, true));
    s.push(Step::Frames(2));
    s.push(expect("the last change is not on disk yet", |w| !file_text(w).contains("effects: 0.0")));
    s
}

#[derive(Resource)]
struct Found(String);

/// What must already hold while the loading screen is up.
pub fn before_the_menu() -> Vec<Step> {
    let mut s = vec![resize(1280, 720), Step::Seconds(1.0)];
    s.push(act(|world| {
        let found = Found(file_text(world));
        println!("QA found: {}", found.0.split_whitespace().collect::<Vec<_>>().join(" "));
        check(world, found.0.contains("effects: 0.0"), "the change made on the way out was written");
        world.insert_resource(found);
        let lang = world.resource::<Loc>().lang;
        check(world, lang == Lang::En, "the loading screen is in the saved language");
    }));
    s.extend(shot("restart_loading".to_owned()));
    s
}

/// The next start, with the file [`change_all`] left.
pub fn after_a_restart() -> Vec<Step> {
    let mut s = vec![expect("the settings are as they were left", |w| {
        let now = settings(w);
        let v = now.volume;
        now.language == Lang::En
            && (now.ssao, now.fog, now.taa, now.shadows) == (Some(false), Some(false), false, false)
            && (now.fov_deg, now.mouse_sensitivity, now.invert_y) == (100.0, 3.0, true)
            && near(v.master, 0.5)
            && (v.effects, v.ambient, v.engine) == (0.0, 0.0, 1.0)
            && (now.hour, now.weather) == (Some(17.75), Some(WeatherPreset::Rain))
    })];
    s.push(expect("SSAO is off", |w| {
        knobs::get("ssao.enabled", 1.0) == 0.0 && !camera_has::<ScreenSpaceAmbientOcclusion>(w)
    }));
    s.push(expect("TAA is off", |w| !camera_has::<TemporalAntiAliasing>(w) && !camera_has::<MipBias>(w)));
    s.push(expect("fog is off, in the rain too", |w| fog_knobs() == (0.0, 0.0) && !camera_has::<DistanceFog>(w)));
    s.push(expect("shadows are off", |w| shadows(w) == (false, false, 0) && !camera_has::<ContactShadows>(w)));
    s.push(expect("the field of view", |w| (fov_deg(w) - 100.0).abs() < 0.5));
    s.push(act(|world| {
        let hours = world.resource::<bevy_atmos::time::TimeOfDay>().hours;
        check(world, (hours - 17.75).abs() < 0.15, format!("the clock went to the saved hour and runs on ({hours:.3})"));
        let rain = knobs::get("weather.rain", 0.0);
        let preset = world.resource::<AtmosControlState>().preset;
        check(world, preset == WeatherPreset::Rain && rain > 0.5, format!("it rains ({preset:?}, {rain})"));
    }));
    s.extend(shot("restart_menu".to_owned()));
    s.extend(click(LocKey::MenuSettings, true));
    s.push(Step::Frames(6));
    s.push(expect("the panel shows it", |w| {
        [Control::Ssao, Control::Taa, Control::Fog, Control::Shadows, Control::InvertY].into_iter().all(|which| {
            let ticked = control(w, which).is_some_and(|e| w.get::<bevy::ui::Checked>(e).is_some());
            ticked == (which == Control::InvertY)
        })
    }));
    s.extend(shot("restart_settings".to_owned()));
    s.extend(click(LocKey::MenuBack, true));
    s.push(Step::Frames(6));
    s.extend(click(LocKey::MenuNewGame, true));
    s.extend([until_state(AppState::InGame), Step::Seconds(2.0)]);
    s.extend(shot("restart_game".to_owned()));
    s.extend(key(KeyCode::Escape));
    s.push(Step::Frames(6));
    s.extend(shot("restart_overlay".to_owned()));
    s.extend(key(KeyCode::Escape));
    s.push(Step::Seconds(1.0));
    s.extend(super::back_to_the_menu());
    s.push(act(|world| {
        let same = file_text(world) == world.resource::<Found>().0;
        check(world, same, "a start with nothing changed leaves the file as it was");
    }));
    s
}
