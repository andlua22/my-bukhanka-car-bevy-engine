//! The save in a running app, on entities built by hand: what `capture` reads of them, and when the
//! slot is written and when it must not be.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use avian3d::prelude::*;
use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart, VehicleModule};
use my_golf_4_car::bukhanka::bolts::LooseFastener;
use my_golf_4_car::bukhanka::detach::ClearOfVehicle;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::fluids::{DipstickFilm, ServicePointKind, VehicleFluids};
use my_golf_4_car::bukhanka::inventory::{HandsState, ItemSizeClass, PhysicalItem, StorageContainer, WorkshopKind};
use my_golf_4_car::bukhanka::loc_keys::LocKey;
use my_golf_4_car::bukhanka::orders::OrdersState;
use my_golf_4_car::bukhanka::player::LookCaptureState;
use my_golf_4_car::bukhanka::save::io::{SaveWriter, read, to_ron};
use my_golf_4_car::bukhanka::save::apply;
use my_golf_4_car::bukhanka::save::load::{self, LoadError, LoadJob};
use my_golf_4_car::bukhanka::save::{
    Autosave, Baseline, Place, PlayerDto, SaveNotice, SavePlugin, SaveV1, capture, diff, goes_unsaved, merge,
};
use my_golf_4_car::bukhanka::shelf_items::SpawnedId;
use my_golf_4_car::bukhanka::state::{AppState, AppStatePlugin, PlayState, SkipMainMenu};
use my_golf_4_car::bukhanka::storage::Stowed;
use my_golf_4_car::bukhanka::tire_physics::TireState;
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("save-game-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn game(slot: &Path) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, AppStatePlugin))
        .insert_resource(SaveSlot(Some(slot.to_owned())))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .add_plugins(SavePlugin)
        .init_resource::<BukhankaRegistry>()
        .init_resource::<LookCaptureState>()
        .init_resource::<HandsState>()
        .init_resource::<EngineSimState>()
        .init_resource::<OrdersState>();
    app.update();
    app
}

fn go(app: &mut App, state: AppState) {
    app.world_mut().resource_mut::<NextState<AppState>>().set(state);
    app.update();
}

fn arm(app: &mut App) {
    let slot = app.world().resource::<SaveSlot>().0.clone();
    assert!(app.world_mut().resource_mut::<SaveWriter>().arm(slot.as_deref()));
}

fn playing(slot: &Path) -> App {
    let mut app = game(slot);
    go(&mut app, AppState::InGame);
    arm(&mut app);
    app
}

/// Frames until the writer has nothing left to do, and a few more.
fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        app.update();
        let began = std::time::Instant::now();
        while app.world().resource::<SaveWriter>().busy() {
            std::thread::sleep(Duration::from_millis(1));
            app.update();
            assert!(began.elapsed() < Duration::from_secs(10), "the write never ends");
        }
    }
}

fn set_money(app: &mut App, money: i32) {
    app.world_mut().resource_mut::<OrdersState>().money_uah = money;
}

fn money(slot: &Path) -> Option<i32> {
    read(slot).ok().and_then(|l| l.save.orders).map(|o| o.money_uah)
}

fn every(app: &mut App, seconds: f32) {
    app.world_mut().resource_mut::<Autosave>().every_s = seconds;
}

fn quit(app: &mut App) {
    app.world_mut().write_message(AppExit::Success);
    app.update();
}

fn toast(app: &App) -> Option<String> {
    app.world().resource::<HandsState>().toast.as_ref().map(|t| format!("{t:?}"))
}

#[test]
fn a_game_that_is_not_in_progress_is_never_written() {
    let dir = folder("unarmed");
    // In the menu and playing but never armed: the timer, the cab, the button and quitting.
    for (name, state, armed_too) in [
        ("boot", AppState::Boot, true),
        ("menu", AppState::MainMenu, true),
        ("unarmed", AppState::InGame, false),
    ] {
        let slot = dir.join(name);
        let mut app = game(&slot);
        go(&mut app, state);
        if armed_too {
            arm(&mut app);
        }
        every(&mut app, 0.5);
        app.world_mut().resource_mut::<EngineSimState>().driving_mode = true;
        frames(&mut app, 3);
        app.world_mut().resource_mut::<EngineSimState>().driving_mode = false;
        app.world_mut().resource_mut::<Autosave>().ask();
        frames(&mut app, 20);
        quit(&mut app);
        assert!(!slot.exists(), "{name}");
    }

    // A model that would not load: what is in the world is less than what was saved.
    let slot = dir.join("lacking");
    let mut app = playing(&slot);
    app.world_mut().resource_mut::<BukhankaRegistry>().failed_files.push("06_ToolsWorkshop.glb");
    every(&mut app, 0.5);
    frames(&mut app, 20);
    quit(&mut app);
    assert!(!slot.exists(), "lacking");
}

#[test]
fn the_game_is_written_in_time_on_leaving_the_cab_and_on_quitting() {
    let slot = folder("triggers").join("slot.ron");
    let mut app = playing(&slot);
    every(&mut app, 2.0);
    set_money(&mut app, 1);
    frames(&mut app, 10);
    assert_eq!(money(&slot), None, "before its time");
    frames(&mut app, 15);
    assert_eq!(money(&slot), Some(1), "in time");
    assert_eq!(toast(&app), None, "a save of its own is quiet");

    every(&mut app, 1000.0);
    set_money(&mut app, 2);
    app.world_mut().resource_mut::<EngineSimState>().driving_mode = true;
    frames(&mut app, 3);
    assert_eq!(money(&slot), Some(1), "getting in");
    app.world_mut().resource_mut::<EngineSimState>().driving_mode = false;
    frames(&mut app, 1);
    assert_eq!(money(&slot), Some(2), "getting out");

    set_money(&mut app, 3);
    frames(&mut app, 3);
    quit(&mut app);
    assert_eq!(money(&slot), Some(3), "quitting");
}

#[test]
fn a_save_waits_for_the_hands_and_quitting_does_not() {
    let slot = folder("busy").join("slot.ron");
    let mut app = playing(&slot);
    let thing = app.world_mut().spawn_empty().id();
    app.world_mut().resource_mut::<HandsState>().dragging = Some(thing);
    every(&mut app, 0.5);
    frames(&mut app, 20);
    assert!(!slot.exists(), "while something is dragged");
    app.world_mut().resource_mut::<HandsState>().dragging = None;
    frames(&mut app, 1);
    assert!(slot.exists(), "once it is let go");

    app.world_mut().resource_mut::<HandsState>().pour_tilt = 1.0;
    set_money(&mut app, 7);
    frames(&mut app, 20);
    assert_ne!(money(&slot), Some(7), "while pouring");
    quit(&mut app);
    assert_eq!(money(&slot), Some(7));
}

#[test]
fn an_asked_for_save_works_under_the_menu_and_says_how_it_went() {
    let slot = folder("asked").join("slot.ron");
    let mut app = playing(&slot);
    app.world_mut().resource_mut::<NextState<PlayState>>().set(PlayState::Overlay);
    app.update();
    app.world_mut().resource_mut::<Autosave>().ask();
    assert_eq!(toast(&app), None);
    frames(&mut app, 2);
    assert!(slot.exists());
    assert!(toast(&app).unwrap().contains(LocKey::SaveDone.id()), "{:?}", toast(&app));

    // Under a file there is no folder to write in.
    let not_a_folder = folder("asked-fail").join("file");
    fs::write(&not_a_folder, "").unwrap();
    let mut app = playing(&not_a_folder.join("slot.ron"));
    app.world_mut().resource_mut::<Autosave>().ask();
    frames(&mut app, 3);
    assert!(toast(&app).unwrap().contains(LocKey::SaveFailed.id()), "{:?}", toast(&app));
    // And it is not tried again every frame.
    app.world_mut().resource_mut::<HandsState>().toast = None;
    every(&mut app, 0.1);
    frames(&mut app, 20);
    assert_eq!(toast(&app), None);
}

#[test]
fn a_probe_has_no_slot() {
    let slot = folder("probe").join("slot.ron");
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(SaveSlot(Some(slot)))
        .insert_resource(SkipMainMenu)
        .add_plugins(SavePlugin);
    app.update();
    assert_eq!(app.world().resource::<SaveSlot>().0, None);
}

fn item(world: &mut World, name: &str, kind: WorkshopKind, x: f32) -> Entity {
    world
        .spawn((
            Name::new(name.to_owned()),
            PhysicalItem {
                label: name.to_owned(),
                kind,
                weight_kg: 1.0,
                volume_l: 1.0,
                size: ItemSizeClass::Small,
                stowed_in: None,
                hung_on: None,
            },
            Transform::from_xyz(x, 0.5, 0.0),
            RigidBody::Dynamic,
        ))
        .id()
}

fn part(world: &mut World, name: &str, installed: bool) -> Entity {
    world
        .spawn(DetachablePart {
            name: name.to_owned(),
            module: VehicleModule::BodyBukhanka,
            installed,
            required_bolts: Vec::new(),
            mass_kg: 10.0,
            mount_parent: None,
            mount_local_tf: Transform::IDENTITY,
        })
        .id()
}

#[test]
fn capture_says_where_each_thing_is() {
    let mut world = World::new();
    world.init_resource::<HandsState>();
    world.init_resource::<VehicleFluids>();
    let w = &mut world;
    w.spawn((BukhankaRoot, Transform::from_xyz(1.0, 0.0, 2.0)));

    let toolbox = item(w, "Tool_Toolbox_Metal", WorkshopKind::Toolbox, 0.0);
    let wrench = item(w, "Tool_Wrench_13mm", WorkshopKind::Wrench(13), 1.0);
    let pliers = item(w, "Tool_Pliers", WorkshopKind::Pliers, 2.0);
    for (thing, slot) in [(pliers, 2), (wrench, 0)] {
        w.get_mut::<PhysicalItem>(thing).unwrap().stowed_in = Some(toolbox);
        w.entity_mut(thing).insert(Stowed { slot });
    }
    w.entity_mut(toolbox).insert(StorageContainer {
        max_kg: 18.0,
        max_volume_l: 16.0,
        stored_items: vec![pliers, wrench],
        allow_medium: true,
        slots: vec![Transform::IDENTITY; 8],
    });
    let held = item(w, "Tool_Hammer", WorkshopKind::Hammer, 3.0);
    let chains = item(w, "Item_Spare_Chains", WorkshopKind::Spare, 4.0);
    w.entity_mut(chains).insert(SpawnedId("spawned:chains:1".to_owned()));
    let funnel = item(w, "Item_Funnel", WorkshopKind::Funnel, 5.0);
    w.resource_mut::<VehicleFluids>().funnel_at = Some((ServicePointKind::OilFiller, funnel));
    let clear = item(w, "Item_Rag", WorkshopKind::Rag, 6.0);
    w.entity_mut(clear).insert(ClearOfVehicle);
    let bolt = item(w, "Loose_Bolt_M8_13mm", WorkshopKind::Fastener, 7.0);
    w.entity_mut(bolt).insert(LooseFastener { size: 13, count: 3 });
    {
        let mut hands = w.resource_mut::<HandsState>();
        (hands.main_hand, hands.off_hand) = (Some(held), Some(bolt));
    }

    let rim = part(w, "Part_Wheel_Rim_FL", true);
    w.entity_mut(rim).insert(TireState { chains: Some(chains), pressure_bar: 0.4, punctured: true, ..default() });
    let door = part(w, "Part_Door_FL", false);
    w.entity_mut(door).insert((
        PhysicalItem {
            label: "Part_Door_FL".to_owned(),
            kind: WorkshopKind::VehiclePart,
            weight_kg: 20.0,
            volume_l: 10.0,
            size: ItemSizeClass::Heavy,
            stowed_in: None,
            hung_on: None,
        },
        Transform::from_xyz(8.0, 0.1, 0.0),
    ));

    let save = capture(w);
    assert_eq!(save.parts.len(), 2);
    assert!(save.parts["Part_Wheel_Rim_FL"].installed && save.parts["Part_Wheel_Rim_FL"].place.is_none());
    assert!(matches!(save.parts["Part_Door_FL"].place, Some(Place::Loose { clear: false, .. })));
    assert!(!save.items.contains_key("Part_Door_FL"));
    assert_eq!(save.items.len(), 7);
    let place = |id: &str| save.items[id].place.clone().unwrap();
    let stowed = |slot, order| Place::Stowed { container: "Tool_Toolbox_Metal".to_owned(), slot, order };
    assert_eq!(place("Tool_Pliers"), stowed(2, 0));
    assert_eq!(place("Tool_Wrench_13mm"), stowed(0, 1));
    assert_eq!(place("Tool_Hammer"), Place::Held);
    assert_eq!(place("spawned:chains:1"), Place::Chains("Part_Wheel_Rim_FL".to_owned()));
    assert_eq!(save.items["spawned:chains:1"].node, "Item_Spare_Chains");
    assert_eq!(place("Item_Funnel"), Place::Filler(ServicePointKind::OilFiller));
    assert!(matches!(place("Item_Rag"), Place::Loose { clear: true, .. }));
    assert_eq!(save.items["Tool_Toolbox_Metal"].slots, 8);
    assert_eq!(save.loose_fasteners.len(), 1);
    assert_eq!(save.loose_fasteners["bolt:000"].count, 3);
    let hands = save.hands.clone().unwrap();
    assert_eq!((hands.main.as_deref(), hands.off.as_deref()), (Some("Tool_Hammer"), Some("bolt:000")));
    assert!(save.tires["Part_Wheel_Rim_FL"].punctured);
    assert_eq!(save.van.unwrap().pos, [1.0, 0.0, 2.0]);
    assert_eq!(save.wires.len(), 0, "no harness, no block");

    // What is captured goes to the file and back, and is a world the merge finds nothing wrong in.
    let back: SaveV1 = my_golf_4_car::bukhanka::save::io::parse(&to_ron(&save)).unwrap();
    assert_eq!(diff(&save, &back, 0.0), Vec::<String>::new());
    let (merged, warnings) = merge(&save, back);
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(diff(&save, &merged, 1e-4), Vec::<String>::new());
    assert_eq!(diff(&save, &capture(w), 0.0), Vec::<String>::new(), "twice over");
}

#[test]
fn an_angle_is_not_unlike_itself() {
    let mut save = SaveV1::default();
    save.player = Some(PlayerDto { pos: [0.0; 3], yaw: -0.735_439_8, pitch: 0.011_769_881_5, ..default() });
    assert_eq!(diff(&save, &save, 0.0), Vec::<String>::new());
}

/// What the folder holds: each file's name and bytes.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), fs::read(e.path()).unwrap()))
        .collect();
    all.sort();
    all
}

/// A slot that holds a game with this much money, and an app that has its baseline.
fn saved_game(dir: &Path, money: i32) -> (PathBuf, App) {
    let slot = dir.join("slot.ron");
    let mut app = playing(&slot);
    set_money(&mut app, money);
    quit(&mut app);
    let mut app = game(&slot);
    let baseline = capture(app.world_mut());
    app.insert_resource(Baseline(baseline));
    (slot, app)
}

fn stage_of_play(app: &App) -> Option<PlayState> {
    app.world().get_resource::<State<PlayState>>().map(|s| *s.get())
}

fn armed(app: &App) -> bool {
    app.world().resource::<SaveWriter>().armed()
}

/// Frames of a load until the world is the player's.
fn until_loaded(app: &mut App, mut each: impl FnMut(&App)) {
    for _ in 0..2000 {
        app.update();
        if stage_of_play(app) == Some(PlayState::Running) {
            return;
        }
        each(app);
    }
    panic!("the load never ends");
}

#[test]
fn a_save_that_cannot_be_opened_changes_nothing() {
    let newer = "(version: 99)";
    for (name, text, both) in [("missing", None, false), ("broken", Some("(version: 1, pla"), true), ("newer", Some(newer), false)] {
        let dir = folder(&format!("unreadable-{name}"));
        let (slot, mut app) = saved_game(&dir, 100);
        for file in [slot.clone(), dir.join("slot.ron.bak")] {
            let _ = fs::remove_file(&file);
        }
        if let Some(text) = text {
            fs::write(&slot, text).unwrap();
            if both {
                fs::write(dir.join("slot.ron.bak"), text).unwrap();
            }
        }
        let before = files(&dir);

        // From the menu, as Continue asks.
        go(&mut app, AppState::MainMenu);
        set_money(&mut app, 5);
        let why = load::begin(app.world_mut()).unwrap_err();
        match name {
            "missing" => assert_eq!(why, LoadError::Missing),
            "newer" => assert_eq!(why, LoadError::Newer(99)),
            _ => assert!(matches!(why, LoadError::Broken(_)), "{why:?}"),
        }
        load::ask(app.world_mut());
        assert!(app.world().resource::<SaveNotice>().0.as_ref().is_some_and(|(_, wrong)| *wrong), "{name}: said");
        every(&mut app, 0.5);
        frames(&mut app, 20);
        assert_eq!(*app.world().resource::<State<AppState>>().get(), AppState::MainMenu, "{name}");
        assert!(!app.world().contains_resource::<LoadJob>() && !armed(&app), "{name}");
        quit(&mut app);
        assert_eq!(app.world().resource::<OrdersState>().money_uah, 5, "{name}");
        assert_eq!(files(&dir), before, "{name}: from the menu");
    }
}

#[test]
fn a_load_that_is_refused_leaves_the_game_in_play_as_it_was() {
    let dir = folder("refused");
    let (slot, mut app) = saved_game(&dir, 100);
    go(&mut app, AppState::InGame);
    arm(&mut app);
    // A newer game's file is never fallen back from, even with a good one beside it.
    fs::write(dir.join("slot.ron.bak"), fs::read(&slot).unwrap()).unwrap();
    fs::write(&slot, "(version: 99)").unwrap();
    let before = files(&dir);
    load::ask(app.world_mut());
    app.update();
    assert_eq!(stage_of_play(&app), Some(PlayState::Running));
    assert!(armed(&app), "the game in play is still the player's");
    assert_eq!(files(&dir), before);

    // A model that would not load.
    fs::write(&slot, fs::read(dir.join("slot.ron.bak")).unwrap()).unwrap();
    app.world_mut().resource_mut::<BukhankaRegistry>().failed_files.push("06_ToolsWorkshop.glb");
    let why = load::begin(app.world_mut()).unwrap_err();
    assert!(matches!(why, LoadError::Models(_)), "{why:?}");
    assert!(!app.world().contains_resource::<LoadJob>());
}

#[test]
fn nothing_is_written_while_a_save_is_loading() {
    for quit_in_the_middle in [false, true] {
        let dir = folder(&format!("loading-{quit_in_the_middle}"));
        let (slot, mut app) = saved_game(&dir, 100);
        // Over a game in play, which is armed and due to be written every frame.
        go(&mut app, AppState::InGame);
        arm(&mut app);
        set_money(&mut app, 5);
        let before = files(&dir);
        load::begin(app.world_mut()).unwrap();
        assert!(!armed(&app), "disarmed before the next frame");
        every(&mut app, 0.01);
        app.update();
        assert_eq!(stage_of_play(&app), Some(PlayState::Loading));
        app.world_mut().resource_mut::<Autosave>().ask();
        if quit_in_the_middle {
            app.update();
            quit(&mut app);
            assert_eq!(files(&dir), before);
            continue;
        }
        until_loaded(&mut app, |app| {
            // The job's last frame arms the writer while the state still says Loading.
            assert!(!armed(app) || !app.world().contains_resource::<LoadJob>());
            assert_eq!(files(&dir), before);
        });
        assert_eq!(app.world().resource::<OrdersState>().money_uah, 100);
        assert!(armed(&app));
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        every(&mut app, 1000.0);
        set_money(&mut app, 101);
        quit(&mut app);
        assert_eq!(money(&slot), Some(101), "written once it is the player's game");
    }
}

#[test]
fn a_file_that_was_not_all_loaded_is_kept_beside_the_slot() {
    let dir = folder("partial");
    let (slot, mut app) = saved_game(&dir, 100);
    // A bought thing the shop does not sell: the merge drops it.
    let mut save = read(&slot).unwrap().save;
    save.items.insert(
        "spawned:nothing:1".to_owned(),
        my_golf_4_car::bukhanka::save::ItemDto { node: "Item_Nothing".to_owned(), ..default() },
    );
    fs::write(&slot, to_ron(&save)).unwrap();
    let bytes = fs::read(&slot).unwrap();
    go(&mut app, AppState::MainMenu);
    load::begin(app.world_mut()).unwrap();
    until_loaded(&mut app, |_| {});
    let copy = files(&dir).into_iter().find(|(name, _)| name.starts_with("slot.ron.partial-"));
    assert_eq!(copy.map(|(_, held)| held), Some(bytes));
    assert!(toast(&app).unwrap().contains(LocKey::LoadPartial.id()), "{:?}", toast(&app));
    assert!(armed(&app));
}

#[test]
fn a_dipstick_s_film_made_while_a_load_waits_does_not_outlive_it() {
    let mut world = World::new();
    apply::strip(&mut world);
    // With the stick out, the game wets it from the old world's oil while the load waits.
    let film = world.spawn(DipstickFilm).id();
    apply::apply(&mut world, &SaveV1::default(), &apply::Made::default());
    assert!(world.get_entity(film).is_err(), "left showing what the sump held before");
}

#[test]
fn a_game_that_will_not_be_saved_is_known_for_one() {
    let slot = folder("unsaved").join("slot.ron");
    let mut app = playing(&slot);
    let unsaved = |app: &App| {
        let w = app.world();
        goes_unsaved(w.resource::<SaveSlot>(), w.resource::<SaveWriter>(), w.get_resource::<BukhankaRegistry>())
    };
    assert!(!unsaved(&app));
    // As a load leaves it that dropped something and could keep no copy.
    app.world_mut().resource_mut::<SaveWriter>().disarm();
    assert!(unsaved(&app));
    arm(&mut app);
    app.world_mut().resource_mut::<BukhankaRegistry>().failed_files.push("08_Jack_Bottle5T.glb");
    assert!(unsaved(&app), "New Game with a model that did not load");
    // A probe has no slot, and nothing to say.
    app.world_mut().resource_mut::<SaveSlot>().0 = None;
    assert!(!unsaved(&app));
}

#[test]
fn a_game_whose_slot_another_run_has_is_loaded_and_not_written() {
    let dir = folder("elsewhere");
    let (slot, mut app) = saved_game(&dir, 100);
    let mut other = SaveWriter::default();
    assert!(other.arm(Some(&slot)));
    go(&mut app, AppState::MainMenu);
    load::begin(app.world_mut()).unwrap();
    until_loaded(&mut app, |_| {});
    assert!(!armed(&app));
    assert!(toast(&app).unwrap().contains(LocKey::SaveElsewhere.id()), "{:?}", toast(&app));
    set_money(&mut app, 5);
    quit(&mut app);
    assert_eq!(money(&slot), Some(100), "the other's game");
}

/// A slot under a file, which nothing can be written to.
fn blocked(name: &str) -> PathBuf {
    let not_a_folder = folder(name).join("file");
    fs::write(&not_a_folder, "").unwrap();
    not_a_folder.join("slot.ron")
}

#[test]
fn a_quit_whose_save_fails_is_stopped_once_and_said() {
    let mut app = playing(&blocked("quit-fail"));
    quit(&mut app);
    assert_eq!(app.should_exit(), None, "the game stays");
    assert!(toast(&app).unwrap().contains(LocKey::SaveFailedQuit.id()), "{:?}", toast(&app));
    app.update();
    assert_eq!(stage_of_play(&app), Some(PlayState::Overlay), "where it can be read");
    quit(&mut app);
    assert_eq!(app.should_exit(), Some(AppExit::Success), "asked again, it goes");

    // Gone back to the game, the next quit is warned of anew.
    let mut app = playing(&blocked("quit-fail-twice"));
    quit(&mut app);
    app.update();
    app.world_mut().resource_mut::<NextState<PlayState>>().set(PlayState::Running);
    app.update();
    app.update();
    quit(&mut app);
    assert_eq!(app.should_exit(), None);
}

/// The window's close button, where there is a window.
fn close_the_window(app: &mut App) {
    app.add_message::<WindowCloseRequested>();
    let window = app.world_mut().spawn(PrimaryWindow).id();
    app.world_mut().write_message(WindowCloseRequested { window });
    app.update();
}

#[test]
fn closing_the_window_writes_the_game_before_it_goes() {
    let slot = folder("close").join("slot.ron");
    let mut app = playing(&slot);
    set_money(&mut app, 9);
    close_the_window(&mut app);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    assert_eq!(money(&slot), Some(9));

    let mut app = playing(&blocked("close-fail"));
    close_the_window(&mut app);
    assert_eq!(app.should_exit(), None);
    assert!(app.world().resource::<Messages<WindowCloseRequested>>().is_empty(), "the window stays open");

    // With no game in play the window is Bevy's to close.
    let mut app = game(&slot);
    go(&mut app, AppState::MainMenu);
    close_the_window(&mut app);
    assert!(!app.world().resource::<Messages<WindowCloseRequested>>().is_empty());
}
