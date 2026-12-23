//! The settings file: where it is, what survives it, when it is written, and what is made of it.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_atmos::knobs;
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset};
use my_golf_4_car::bukhanka::i18n::{Lang, Loc};
use my_golf_4_car::bukhanka::player::LookCaptureState;
use my_golf_4_car::bukhanka::settings::{
    FOV_RANGE, GameSettings, SENSITIVITY_RANGE, SettingsFile, SettingsFilePlugin, SettingsPlugin, Volumes, data_dir,
};
use my_golf_4_car::bukhanka::state::SkipMainMenu;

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
        fov_deg: 91.0,
        volume: Volumes { master: 0.5, engine: 0.25, effects: 0.0, ambient: 0.75, interface: 0.1 },
        mouse_sensitivity: 2.5,
        invert_y: true,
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
    let file = folder("apply").join("settings.ron");
    fs::write(&file, "(language: En, fov_deg: 90.0, hour: Some(17.75), weather: Some(FoggyMorning))").unwrap();
    knobs::set("fog.distance", Some(200.0));
    knobs::set("ssao.enabled", Some(0.0));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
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
}
