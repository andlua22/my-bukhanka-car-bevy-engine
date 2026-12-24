//! The settings file: where it is, what survives it, when it is written, and what is made of it.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use bevy::light::{DirectionalLightShadowMap, FogVolume, PointLightShadowMap};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode};
use bevy_atmos::{AtmosLevel, AtmosSettings, knobs};
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset};
use my_golf_4_car::bukhanka::environment::{LAMP_SHADOW_PX, SUN_SHADOW_PX};
use my_golf_4_car::bukhanka::i18n::{Lang, Loc};
use my_golf_4_car::bukhanka::input::{Action, Bindings, Input};
use my_golf_4_car::bukhanka::player::LookCaptureState;
use my_golf_4_car::bukhanka::settings::{
    FOV_RANGE, GameSettings, LookEditor, SENSITIVITY_RANGE, SettingsFile, SettingsFilePlugin, SettingsPlugin, Volumes, data_dir,
    show_window,
};
use my_golf_4_car::bukhanka::state::SkipMainMenu;

/// The knobs are the whole process's: the tests that turn them take turns.
static KNOBS: Mutex<()> = Mutex::new(());

/// A folder of this test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("settings-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The file's part of the game, with a tenth of a second to a frame.
fn game(file: &std::path::Path) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .insert_resource(SettingsFile(Some(file.to_owned())))
        .add_plugins(SettingsFilePlugin);
    app
}

fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        app.update();
    }
}

fn settings(app: &mut App) -> Mut<'_, GameSettings> {
    app.world_mut().resource_mut::<GameSettings>()
}

fn on_disk(file: &std::path::Path) -> GameSettings {
    GameSettings::from_ron(&fs::read_to_string(file).unwrap()).unwrap()
}

/// Everything away from its default.
fn changed() -> GameSettings {
    GameSettings {
        language: Lang::En,
        ssao: Some(false),
        taa: false,
        fog: Some(true),
        shadows: false,
        low_graphics: true,
        low_ssao: true,
        fullscreen: true,
        vsync: false,
        fov_deg: 91.0,
        volume: Volumes { master: 0.5, engine: 0.25, effects: 0.0, ambient: 0.75, interface: 0.1 },
        mouse_sensitivity: 2.5,
        invert_y: true,
        bindings: {
            let mut bindings = Bindings::default();
            bindings.bind(Action::Drop, Input::Key(KeyCode::KeyZ));
            bindings.bind(Action::Jump, Input::Pad(GamepadButton::North));
            bindings
        },
        hour: Some(17.75),
        weather: Some(WeatherPreset::Rain),
        picks: [0; 2],
    }
}

#[test]
fn the_data_folder_follows_the_environment() {
    let some = |s: &str| Some(OsString::from(s));
    if cfg!(windows) {
        let appdata = some(r"C:\Users\a\AppData\Roaming");
        let want = PathBuf::from(r"C:\Users\a\AppData\Roaming").join("Bukhanka");
        assert_eq!(data_dir(some(r"C:\x"), None, appdata), Some(want));
        assert_eq!(data_dir(some(r"C:\x"), some(r"C:\a"), None), None);
        return;
    }
    assert_eq!(data_dir(some("/x"), some("/home/a"), None), Some("/x/bukhanka".into()));
    assert_eq!(data_dir(None, some("/home/a"), some("/y")), Some("/home/a/.local/share/bukhanka".into()));
    for unusable in ["", "rel"] {
        assert_eq!(data_dir(some(unusable), some("/home/a"), None), Some("/home/a/.local/share/bukhanka".into()));
        assert_eq!(data_dir(None, some(unusable), None), None);
    }
    assert_eq!(data_dir(None, None, None), None);
}

#[test]
fn what_is_written_reads_back_the_same() {
    for settings in [GameSettings::default(), changed()] {
        assert_eq!(GameSettings::from_ron(&settings.to_ron()).unwrap(), settings);
    }
    // How often a thing was chosen is this run's business only.
    let mut chosen = GameSettings::default();
    chosen.choose_hour(13.0);
    assert!(!chosen.to_ron().contains("picks"));
    assert_eq!(GameSettings::from_ron(&chosen.to_ron()).unwrap().picks, [0; 2]);
}

#[test]
fn what_a_file_leaves_out_is_at_its_default() {
    assert_eq!(GameSettings::from_ron("()").unwrap(), GameSettings::default());
    let read = GameSettings::from_ron("(fov_deg: 90.0, volume: (engine: 0.5), gone_since: true)").unwrap();
    let volume = Volumes { engine: 0.5, ..default() };
    assert_eq!(read, GameSettings { fov_deg: 90.0, volume, ..default() });
}

#[test]
fn what_is_out_of_range_is_brought_in() {
    let read = GameSettings::from_ron(
        "(fov_deg: 500.0, mouse_sensitivity: 0.0, volume: (master: -1.0, engine: 7.0, effects: NaN), hour: Some(30.0))",
    )
    .unwrap();
    assert_eq!(read.fov_deg, FOV_RANGE.1);
    assert_eq!(read.mouse_sensitivity, SENSITIVITY_RANGE.0);
    assert_eq!((read.volume.master, read.volume.engine, read.volume.effects), (0.0, 1.0, 1.0));
    assert_eq!(read.hour, Some(6.0));
    let read = GameSettings::from_ron("(fov_deg: inf, hour: Some(NaN))").unwrap();
    assert_eq!((read.fov_deg, read.hour), (GameSettings::default().fov_deg, None));
}

#[test]
fn a_file_that_is_not_understood_gives_the_defaults_and_stays_until_a_change() {
    let file = folder("broken").join("settings.ron");
    for broken in ["(fov_deg: ", "(fov_deg: \"wide\")", "(weather: Some(Hail))", ""] {
        assert!(GameSettings::from_ron(broken).is_err(), "{broken:?}");
        fs::write(&file, broken).unwrap();
        let mut app = game(&file);
        frames(&mut app, 20);
        assert_eq!(*settings(&mut app), GameSettings::default());
        // Touched, not changed.
        settings(&mut app).set_changed();
        frames(&mut app, 20);
        app.world_mut().write_message(AppExit::Success);
        frames(&mut app, 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);
        settings(&mut app).invert_y = true;
        frames(&mut app, 20);
        assert!(on_disk(&file).invert_y);
    }
}

#[test]
fn a_saved_file_is_read_at_start_and_left_alone() {
    let file = folder("read").join("settings.ron");
    let text = "(language: En, taa: false, fov_deg: 90.0)";
    fs::write(&file, text).unwrap();
    let mut app = game(&file);
    frames(&mut app, 20);
    let read = settings(&mut app).clone();
    assert_eq!((read.language, read.taa, read.fov_deg), (Lang::En, false, 90.0));
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn it_is_written_when_the_changes_stop_and_not_while_they_go_on() {
    let dir = folder("drag");
    // The folder is made when there is something to put in it.
    let file = dir.join("bukhanka/settings.ron");
    let mut app = game(&file);
    frames(&mut app, 20);
    assert!(!file.exists(), "nothing changed, nothing written");
    for step in 0..30 {
        settings(&mut app).volume.master = step as f32 / 40.0;
        app.update();
        assert!(!file.exists(), "written during a drag, at step {step}");
    }
    frames(&mut app, 4);
    assert!(!file.exists(), "written before the changes had stopped for half a second");
    frames(&mut app, 3);
    assert_eq!(on_disk(&file).volume.master, 29.0 / 40.0);
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "no temporary file is left");
    // And back to what it was at start: that is a change of the file too.
    settings(&mut app).volume.master = 1.0;
    frames(&mut app, 20);
    assert_eq!(on_disk(&file), GameSettings::default());
}

#[test]
fn closing_the_game_writes_at_once() {
    let file = folder("exit").join("settings.ron");
    let mut app = game(&file);
    frames(&mut app, 2);
    settings(&mut app).taa = false;
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert!(!on_disk(&file).taa);
}

/// Bevy says `AppExit` for a closed window in `Last` itself, where the file is written too.
#[test]
fn closing_the_window_writes_at_once() {
    let file = folder("window").join("settings.ron");
    let mut app = game(&file);
    app.add_plugins(WindowPlugin::default());
    frames(&mut app, 2);
    settings(&mut app).taa = false;
    frames(&mut app, 1);
    assert!(!file.exists());
    let world = app.world_mut();
    let window = world.query_filtered::<Entity, With<PrimaryWindow>>().single(world).unwrap();
    world.despawn(window);
    app.update();
    assert!(app.should_exit().is_some(), "the window's closing did not end the game");
    assert!(!on_disk(&file).taa);
}

/// The data folder cannot be made while a file stands where it should be.
#[test]
fn a_write_that_failed_is_tried_again_and_once_more_on_the_way_out() {
    for leaving in [false, true] {
        let dir = folder(if leaving { "retry-exit" } else { "retry" });
        let blocker = dir.join("bukhanka");
        let file = blocker.join("settings.ron");
        fs::write(&blocker, "in the way").unwrap();
        let mut app = game(&file);
        frames(&mut app, 2);
        settings(&mut app).invert_y = true;
        frames(&mut app, 10);
        assert!(!file.exists());
        fs::remove_file(&blocker).unwrap();
        if leaving {
            app.world_mut().write_message(AppExit::Success);
            frames(&mut app, 1);
        } else {
            frames(&mut app, 20);
            assert!(!file.exists(), "tried again at once");
            frames(&mut app, 40);
        }
        assert!(on_disk(&file).invert_y, "leaving {leaving}");
    }
}

#[test]
fn a_probe_reads_nothing_and_writes_nothing() {
    let file = folder("probe").join("settings.ron");
    let text = "(taa: false)";
    fs::write(&file, text).unwrap();
    let mut app = game(&file);
    app.insert_resource(SkipMainMenu);
    frames(&mut app, 2);
    assert!(settings(&mut app).taa, "the file was read");
    settings(&mut app).invert_y = true;
    frames(&mut app, 20);
    app.world_mut().write_message(AppExit::Success);
    frames(&mut app, 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

/// Knobs are global: this is the only test here that goes near them.
#[test]
fn what_was_saved_is_handed_to_the_game_and_time_and_weather_only_once() {
    let _knobs = KNOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let file = folder("apply").join("settings.ron");
    fs::write(&file, "(language: En, fov_deg: 90.0, hour: Some(17.75), weather: Some(FoggyMorning))").unwrap();
    knobs::set("fog.distance", Some(200.0));
    knobs::set("ssao.enabled", Some(0.0));
    // The look as it was saved: a dull morning.
    let looks = folder("apply-look");
    fs::write(looks.join("yard.txt"), "sky.cover = 0.6\nweather.rain = 0.2\ntime.hour = 8\nfog.distance = 180\n").unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(AtmosLevel("yard".into()))
        .insert_resource(AtmosSettings {
            save_dir: looks,
            builtin: &[],
            editor_key: KeyCode::F9,
            flycam_key: KeyCode::F8,
            water_words: Vec::new(),
        })
        .init_resource::<Loc>()
        .init_resource::<AtmosControlState>()
        .init_resource::<LookCaptureState>()
        .insert_resource(SettingsFile(Some(file)))
        .add_plugins(SettingsPlugin);
    app.update();
    let world = app.world();
    assert_eq!(world.resource::<Loc>().lang, Lang::En);
    assert_eq!(world.resource::<LookCaptureState>().base_fov_deg, 90.0);
    let atmos = world.resource::<AtmosControlState>();
    assert_eq!(atmos.preset, WeatherPreset::FoggyMorning);
    // The hour chosen after the fog came has the last word over the fog's own.
    assert_eq!((atmos.hour, knobs::get("time.hour", 0.0)), (17.75, 17.75));
    // Never chosen, so the look's.
    assert!(!atmos.ssao_enabled && atmos.fog_enabled);
    assert_eq!((knobs::get("ssao.enabled", 1.0), knobs::get("fog.distance", 0.0)), (0.0, 200.0));

    // The clock runs on, and another setting does not put it back.
    knobs::set("time.hour", None);
    app.world_mut().resource_mut::<AtmosControlState>().dirty = false;
    app.world_mut().resource_mut::<GameSettings>().volume.master = 0.5;
    app.update();
    assert!(!knobs::is_set("time.hour"));
    assert!(!app.world().resource::<AtmosControlState>().dirty, "the weather was applied again");

    // The same hour chosen again is done again; so is the same weather.
    app.world_mut().resource_mut::<GameSettings>().choose_hour(17.75);
    app.update();
    assert_eq!(knobs::get("time.hour", 0.0), 17.75);
    app.world_mut().resource_mut::<GameSettings>().choose_weather(WeatherPreset::FoggyMorning);
    app.update();
    let atmos = app.world().resource::<AtmosControlState>();
    assert!(atmos.dirty);
    assert_eq!((atmos.hour, app.world().resource::<GameSettings>().hour), (6.4, None));

    // Given up, both: the look's sky, haze and clock are back at once, not at the next start.
    knobs::set("sky.cover", Some(0.95));
    knobs::set("sky.darkness", Some(0.75));
    app.world_mut().resource_mut::<AtmosControlState>().dirty = false;
    settings(&mut app).follow_the_look();
    app.update();
    let atmos = app.world().resource::<AtmosControlState>();
    assert_eq!((atmos.preset, atmos.hour, atmos.dirty), (WeatherPreset::Clear, 8.0, false));
    assert_eq!(knobs::get("time.hour", 0.0), 8.0);
    assert_eq!((knobs::get("sky.cover", 0.0), knobs::get("weather.rain", 0.0)), (0.6, 0.2));
    // What the look does not set is the game's own again.
    assert!(!knobs::is_set("sky.darkness") && !knobs::is_set("weather.snow"));
    assert_eq!((knobs::get("fog.distance", 0.0), knobs::get("shafts.strength", 0.0)), (180.0, 0.85));
    let kept = app.world().resource::<GameSettings>();
    assert!(kept.follows_the_look() && GameSettings::from_ron(&kept.to_ron()).unwrap().follows_the_look());

    // The player's own switch for the fog outlasts it.
    settings(&mut app).fog = Some(false);
    settings(&mut app).choose_weather(WeatherPreset::Rain);
    app.update();
    settings(&mut app).follow_the_look();
    app.update();
    let atmos = app.world().resource::<AtmosControlState>();
    assert_eq!((atmos.fog_enabled, atmos.fog_before), (false, Some((180.0, 0.85))));
    assert_eq!(knobs::get("fog.distance", 1.0), 0.0);
}

#[test]
fn the_window_follows_its_two_settings_and_is_left_alone_at_the_defaults() {
    let mut app = App::new();
    app.init_resource::<GameSettings>()
        .add_systems(Update, show_window.run_if(resource_changed::<GameSettings>));
    // As a probe opens it: at the defaults that stays.
    let window = Window { present_mode: PresentMode::AutoNoVsync, ..default() };
    let window = app.world_mut().spawn((window, PrimaryWindow)).id();
    let shown = |app: &App| {
        let window = app.world().get::<Window>(window).unwrap();
        (window.mode, window.present_mode)
    };
    app.update();
    assert_eq!(shown(&app), (WindowMode::Windowed, PresentMode::AutoNoVsync));

    let borderless = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
    settings(&mut app).fullscreen = true;
    app.update();
    assert_eq!(shown(&app), (borderless, PresentMode::AutoNoVsync));
    settings(&mut app).vsync = false;
    app.update();
    settings(&mut app).vsync = true;
    app.update();
    assert_eq!(shown(&app), (borderless, PresentMode::Fifo));
    settings(&mut app).fullscreen = false;
    app.update();
    assert_eq!(shown(&app), (WindowMode::Windowed, PresentMode::Fifo));
}

#[test]
fn settings_read_from_a_file_reach_the_window_at_the_start() {
    let mut app = App::new();
    app.insert_resource(GameSettings::from_ron("(fullscreen: true, vsync: false)").unwrap())
        .add_systems(Update, show_window.run_if(resource_changed::<GameSettings>));
    let window = app.world_mut().spawn((Window::default(), PrimaryWindow)).id();
    app.update();
    let window = app.world().get::<Window>(window).unwrap();
    assert_eq!(window.mode, WindowMode::BorderlessFullscreen(MonitorSelection::Current));
    assert_eq!(window.present_mode, PresentMode::AutoNoVsync);
}

#[test]
fn an_older_file_leaves_the_window_as_it_was() {
    let old = GameSettings::from_ron("(language: En, taa: false)").unwrap();
    assert_eq!((old.fullscreen, old.vsync), (false, true));
}

#[test]
fn the_lower_graphics_holds_the_costly_things_down_and_gives_them_back() {
    let _knobs = KNOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(SettingsFile(None))
        .insert_resource(AtmosControlState::default())
        .insert_resource(Loc::default())
        .insert_resource(LookCaptureState::default())
        .insert_resource(DirectionalLightShadowMap { size: SUN_SHADOW_PX })
        .insert_resource(PointLightShadowMap { size: LAMP_SHADOW_PX })
        .add_plugins(SettingsPlugin);
    knobs::set("clouds.quality", Some(2.0));
    knobs::set("shadows.cascades", Some(4.0));
    knobs::set("ssao.enabled", Some(1.0));
    let ssao = || knobs::get("ssao.enabled", 1.0);
    let held = |app: &App| {
        (
            knobs::get("clouds.quality", 2.0),
            knobs::get("shadows.cascades", 4.0),
            app.world().resource::<DirectionalLightShadowMap>().size,
            app.world().resource::<PointLightShadowMap>().size,
        )
    };
    // The shafts' volume is moved, and no knob of theirs is.
    let volume = app.world_mut().spawn(FogVolume::default()).id();
    let shafts_at = |app: &App| app.world().get::<GlobalTransform>(volume).unwrap().translation().length();
    app.update();
    assert_eq!(held(&app), (2.0, 4.0, SUN_SHADOW_PX, LAMP_SHADOW_PX), "the usual graphics touches nothing");
    assert_eq!(shafts_at(&app), 0.0);

    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    assert_eq!(held(&app), (1.0, 2.0, SUN_SHADOW_PX / 2, LAMP_SHADOW_PX / 2));
    assert!(shafts_at(&app) > 1.0e4);
    // The atmosphere takes it back to the camera every frame, as here; it is put away again.
    *app.world_mut().get_mut::<GlobalTransform>(volume).unwrap() = GlobalTransform::IDENTITY;
    frames(&mut app, 1);
    assert!(shafts_at(&app) > 1.0e4);
    assert_eq!((ssao(), settings(&mut app).ssao), (0.0, None), "off, and nothing chosen for the player");
    // A look loaded over it, or the editor, does not undo it.
    knobs::set("clouds.quality", Some(3.0));
    frames(&mut app, 1);
    assert_eq!(knobs::get("clouds.quality", 2.0), 1.0);

    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!(held(&app), (3.0, 4.0, SUN_SHADOW_PX, LAMP_SHADOW_PX));
    assert_eq!((ssao(), settings(&mut app).ssao), (1.0, None));

    // Clouds already off stay off.
    knobs::set("clouds.quality", Some(0.0));
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    assert_eq!(knobs::get("clouds.quality", 2.0), 0.0);
    // And so does what is turned down while it is chosen.
    knobs::set("shadows.cascades", Some(1.0));
    frames(&mut app, 2);
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!(knobs::get("shadows.cascades", 4.0), 1.0);

    // With the editor open the look is what it was, so that a Save writes that; closed, held again.
    let look = |clouds: f32, cascades: f32| {
        knobs::set("clouds.quality", Some(clouds));
        knobs::set("shadows.cascades", Some(cascades));
    };
    look(3.0, 4.0);
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    app.insert_resource(LookEditor(|| true));
    app.update();
    let saved = knobs::parse(&knobs::to_text("test"));
    assert_eq!((saved["clouds.quality"], saved["shadows.cascades"]), (3.0, 4.0), "{saved:?}");
    // What the editor turns stays through its closing and the lower graphics' going.
    knobs::set("clouds.quality", Some(0.0));
    app.insert_resource(LookEditor(|| false));
    app.update();
    assert_eq!((knobs::get("clouds.quality", 2.0), knobs::get("shadows.cascades", 4.0)), (0.0, 2.0));
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!((knobs::get("clouds.quality", 2.0), knobs::get("shadows.cascades", 4.0)), (0.0, 4.0));

    // Off before, by the player's own box or by the look's: off after.
    settings(&mut app).choose_ssao(false);
    frames(&mut app, 2);
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!((ssao(), settings(&mut app).ssao), (0.0, Some(false)));
    settings(&mut app).ssao = None;
    knobs::set("ssao.enabled", Some(0.0));
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!(ssao(), 0.0);

    // Ticked again under the lower graphics: on, and it stays on.
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    settings(&mut app).choose_ssao(true);
    frames(&mut app, 2);
    assert_eq!(ssao(), 1.0);
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!(ssao(), 1.0);

    // Held under it, the editor sees and saves what the look has.
    settings(&mut app).ssao = None;
    settings(&mut app).set_low_graphics(true);
    frames(&mut app, 2);
    assert_eq!(ssao(), 0.0);
    app.insert_resource(LookEditor(|| true));
    app.update();
    assert_eq!(knobs::parse(&knobs::to_text("test"))["ssao.enabled"], 1.0);
    app.insert_resource(LookEditor(|| false));
    app.update();
    assert_eq!(ssao(), 0.0);
}

/// A player who had the occlusion off and chose the lower graphics last time, under a look that has
/// it on.
#[test]
fn an_occlusion_turned_off_stays_off_through_a_start_in_the_lower_graphics() {
    let _knobs = KNOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let file = folder("low-ssao").join("settings.ron");
    fs::write(&file, "(ssao: Some(false), low_graphics: true)").unwrap();
    knobs::set("ssao.enabled", Some(1.0));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(SettingsFile(Some(file)))
        .init_resource::<Loc>()
        .init_resource::<AtmosControlState>()
        .init_resource::<LookCaptureState>()
        .add_plugins(SettingsPlugin);
    frames(&mut app, 2);
    assert_eq!(knobs::get("ssao.enabled", 1.0), 0.0);
    settings(&mut app).set_low_graphics(false);
    frames(&mut app, 2);
    assert_eq!(knobs::get("ssao.enabled", 1.0), 0.0);
}
