//! Cold starting: below freezing the UMZ-4178 should not catch on the starter alone.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, DetachablePart, VehicleModule};
use my_golf_4_car::bukhanka::cab_controls::{
    CabControlKind, CabControlsState, IgnitionPos, sync_ignition_key_state, trigger_cab_control,
};
use my_golf_4_car::bukhanka::drivetrain::{DrivetrainState, EngineInputs, step_engine_and_clutch};
use my_golf_4_car::bukhanka::engine_sim::{
    COLD_START_CATCH_CHANCE, EngineSimPlugin, EngineSimState, cold_start_chance,
};
use my_golf_4_car::bukhanka::environment::MudPatchZones;
use my_golf_4_car::bukhanka::flexible_wiring::{CableEnd, Harness, HeldEnd, cable_label};
use my_golf_4_car::bukhanka::fluids::VehicleFluids;
use my_golf_4_car::bukhanka::inventory::HandsState;
use my_golf_4_car::bukhanka::surface::SurfaceState;

#[test]
fn frosty_cold_engine_needs_the_choke() {
    let no_choke = cold_start_chance(0.0, -6.0, -6.0);
    let full_choke = cold_start_chance(1.0, -6.0, -6.0);
    assert!(no_choke < COLD_START_CATCH_CHANCE, "started without choke: {no_choke}");
    assert!(full_choke > COLD_START_CATCH_CHANCE, "choke did not help: {full_choke}");
}

#[test]
fn a_warm_summer_engine_starts_on_the_button() {
    let warm = cold_start_chance(0.0, 22.0, 20.0);
    assert!(warm > COLD_START_CATCH_CHANCE, "summer start failed: {warm}");
}

#[test]
fn a_hot_engine_restarts_without_choke_in_winter() {
    let hot = cold_start_chance(0.0, 85.0, -10.0);
    assert!(hot > COLD_START_CATCH_CHANCE, "hot restart failed: {hot}");
}

#[test]
fn the_colder_it_is_the_harder_it_starts() {
    let mild = cold_start_chance(0.5, -3.0, -3.0);
    let bitter = cold_start_chance(0.5, -3.0, -25.0);
    assert!(mild > bitter, "cold penalty missing: {mild} vs {bitter}");
    assert!(bitter < COLD_START_CATCH_CHANCE, "should need more choke at -25: {bitter}");
}

const DT: f32 = 1.0 / 60.0;

/// Everything the engine asks for before it will catch.
const FITTED: [&str; 21] = [
    "Part_Elec_Battery_12V",
    "Part_UMZ417_Starter",
    "Part_UMZ417_IgnitionCoil",
    "Part_UMZ417_Distributor",
    "Part_UMZ417_DistributorCap",
    "Part_UMZ417_DistributorRotor",
    "Part_UMZ417_Carburetor_K151",
    "Part_UMZ417_FuelPump_Mech",
    "Part_UMZ417_FuelFilter",
    "Part_UMZ417_SparkPlug_1",
    "Part_UMZ417_SparkPlug_2",
    "Part_UMZ417_SparkPlug_3",
    "Part_UMZ417_SparkPlug_4",
    "Part_UMZ417_Piston_1",
    "Part_UMZ417_Piston_2",
    "Part_UMZ417_ConRod_1",
    "Part_UMZ417_ConRod_2",
    "Part_UMZ417_Piston_3",
    "Part_UMZ417_Piston_4",
    "Part_UMZ417_ConRod_3",
    "Part_UMZ417_ConRod_4",
];

/// The cab without its physics: the keys, the engine, and the drivetrain it turns.
fn cab(coolant_c: f32, air_c: f32, choke: f32, without: &str) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, EngineSimPlugin))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<BukhankaRegistry>()
        .init_resource::<VehicleFluids>()
        .init_resource::<HandsState>()
        .init_resource::<CabControlsState>()
        .init_resource::<MudPatchZones>()
        .insert_resource(SurfaceState { air_temp_c: air_c, ..default() })
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(DT)))
        .add_systems(PreUpdate, turn_the_crank)
        .add_systems(PostUpdate, sync_ignition_key_state);
    for name in FITTED.iter().filter(|n| **n != without) {
        let part = DetachablePart {
            name: (*name).to_owned(),
            module: VehicleModule::EngineUmz417,
            installed: true,
            required_bolts: Vec::new(),
            mass_kg: 1.0,
            mount_parent: None,
            mount_local_tf: Transform::default(),
        };
        let e = app.world_mut().spawn(part).id();
        app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert((*name).to_owned(), e);
    }
    app.world_mut().resource_mut::<DrivetrainState>().engine_omega = 0.0;
    app.world_mut().resource_mut::<DrivetrainState>().rpm = 0.0;
    let mut sim = app.world_mut().resource_mut::<EngineSimState>();
    (sim.driving_mode, sim.ignition_on) = (true, true);
    (sim.coolant_temp_c, sim.ambient_temp_c, sim.choke) = (coolant_c, air_c, choke);
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn turn_the_crank(sim: Res<EngineSimState>, mut drive: ResMut<DrivetrainState>) {
    let input = EngineInputs {
        running: sim.running,
        throttle: sim.throttle,
        clutch_pedal: sim.clutch,
        gear: sim.gear,
        drive_mode: sim.drive_mode,
        starter_cranking: sim.starter_cranking && sim.starter_powered,
        choke: sim.choke,
        filter_power: 1.0,
        seized: sim.seized,
    };
    step_engine_and_clutch(&mut drive, input, [4_000.0; 4], [0.9; 4], 0.372, DT);
}

fn sim(app: &App) -> &EngineSimState {
    app.world().resource::<EngineSimState>()
}

/// Seconds of `X` until it runs, or `None` if it never does in `limit`.
fn crank(app: &mut App, limit: f32) -> Option<f32> {
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyX);
    for tick in 1..=(limit / DT) as u32 {
        app.update();
        if sim(app).running {
            return Some(tick as f32 * DT);
        }
        assert!(sim(app).rpm < 220.0, "the starter spun it to {}", sim(app).rpm);
    }
    None
}

#[test]
fn at_minus_six_it_starts_only_on_the_choke_and_takes_a_while() {
    let mut app = cab(-6.0, -6.0, 0.0, "");
    assert_eq!(crank(&mut app, 10.0), None, "{:?}", sim(&app).missing_reason);
    assert!(sim(&app).missing_reason.is_none(), "{:?}", sim(&app).missing_reason);
    let mut app = cab(-6.0, -6.0, 1.0, "");
    let t = crank(&mut app, 10.0).expect("the choke did not help");
    assert!((1.0..3.0).contains(&t), "{t}");
}

#[test]
fn a_warm_engine_catches_in_under_a_second() {
    for (coolant, air) in [(22.0, 12.0), (85.0, -10.0)] {
        let t = crank(&mut cab(coolant, air, 0.0, ""), 5.0).expect("warm engine did not start");
        assert!((0.55..1.0).contains(&t), "{t}");
    }
}

#[test]
fn letting_go_of_the_starter_begins_the_count_again() {
    let mut app = cab(-6.0, -6.0, 1.0, "");
    assert_eq!(crank(&mut app, 1.0), None);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyX);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(crank(&mut app, 1.0), None);
}

#[test]
fn an_engine_that_cannot_fire_only_turns_as_fast_as_the_starter() {
    let mut app = cab(22.0, 12.0, 0.0, "Part_UMZ417_IgnitionCoil");
    assert_eq!(crank(&mut app, 5.0), None);
    assert!(sim(&app).rpm > 150.0, "{}", sim(&app).rpm);
    // With no battery the key turns nothing.
    let mut app = cab(22.0, 12.0, 0.0, "Part_Elec_Battery_12V");
    assert_eq!(crank(&mut app, 2.0), None);
    assert_eq!(sim(&app).rpm, 0.0);
}

fn click_the_key(app: &mut App, shift: bool) {
    app.world_mut()
        .run_system_once(
            move |mut cab: ResMut<CabControlsState>,
                  mut sim: ResMut<EngineSimState>,
                  mut fluids: ResMut<VehicleFluids>,
                  mut hands: ResMut<HandsState>| {
                trigger_cab_control(CabControlKind::IgnitionKey, &mut cab, &mut sim, &mut fluids, &mut hands, shift);
            },
        )
        .unwrap();
}

fn button(app: &mut App, down: bool) {
    let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if down { mouse.press(MouseButton::Left) } else { mouse.release(MouseButton::Left) }
}

fn key_stands(app: &App) -> IgnitionPos {
    app.world().resource::<CabControlsState>().ignition_pos
}

#[test]
fn the_key_is_at_start_only_while_it_is_held() {
    for driving in [true, false] {
        let mut app = cab(-6.0, -6.0, 0.0, "");
        let mut state = app.world_mut().resource_mut::<EngineSimState>();
        (state.driving_mode, state.ignition_on) = (driving, false);
        app.update();
        button(&mut app, true);
        click_the_key(&mut app, false);
        app.update();
        assert_eq!(key_stands(&app), IgnitionPos::Acc, "driving {driving}");
        assert!(!sim(&app).starter_cranking);
        click_the_key(&mut app, false);
        for _ in 0..90 {
            app.update();
        }
        assert!(sim(&app).starter_cranking, "driving {driving}");
        assert_eq!(key_stands(&app), IgnitionPos::Start);
        button(&mut app, false);
        app.update();
        assert!(!sim(&app).starter_cranking, "driving {driving}");
        assert_eq!(key_stands(&app), IgnitionPos::Acc);
        // A click that is already over cranks nothing.
        click_the_key(&mut app, false);
        app.update();
        app.update();
        assert!(!sim(&app).starter_cranking, "driving {driving}");
        click_the_key(&mut app, true);
        app.update();
        assert_eq!(key_stands(&app), IgnitionPos::Off);
        assert!(!sim(&app).ignition_on);
    }
}

#[test]
fn the_key_springs_back_when_the_engine_catches() {
    let mut app = cab(22.0, 12.0, 0.0, "");
    button(&mut app, true);
    click_the_key(&mut app, false);
    for _ in 0..90 {
        app.update();
    }
    assert!(sim(&app).running, "{:?}", sim(&app).missing_reason);
    assert!(!sim(&app).starter_cranking);
    assert_eq!(key_stands(&app), IgnitionPos::Acc);
}

fn key(app: &mut App, code: KeyCode, down: bool) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    if down { keys.press(code) } else { keys.release(code) }
}

#[test]
fn the_clutch_pedal_takes_a_quarter_second_each_way() {
    let mut app = cab(22.0, 12.0, 0.0, "");
    key(&mut app, KeyCode::ShiftLeft, true);
    for _ in 0..6 {
        app.update();
    }
    assert!((sim(&app).clutch - 0.4).abs() < 0.02, "{}", sim(&app).clutch);
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(sim(&app).clutch, 1.0);
    key(&mut app, KeyCode::ShiftLeft, false);
    for _ in 0..16 {
        app.update();
    }
    assert_eq!(sim(&app).clutch, 0.0);
}

#[test]
fn the_choke_keys_go_by_time_and_the_knob_reaches_full_on_a_click() {
    let mut app = cab(22.0, 12.0, 0.0, "");
    key(&mut app, KeyCode::KeyC, true);
    for _ in 0..30 {
        app.update();
    }
    assert!((sim(&app).choke - 0.45).abs() < 0.02, "{}", sim(&app).choke);
    key(&mut app, KeyCode::KeyC, false);
    app.world_mut().resource_mut::<EngineSimState>().choke = 0.0;
    let mut seen = Vec::new();
    for _ in 0..5 {
        app.world_mut()
            .run_system_once(
                |mut cab: ResMut<CabControlsState>,
                 mut sim: ResMut<EngineSimState>,
                 mut fluids: ResMut<VehicleFluids>,
                 mut hands: ResMut<HandsState>| {
                    trigger_cab_control(CabControlKind::ChokeLever, &mut cab, &mut sim, &mut fluids, &mut hands, false);
                },
            )
            .unwrap();
        seen.push(sim(&app).choke);
    }
    assert_eq!(seen, [0.25, 0.5, 0.75, 1.0, 0.0]);
}

#[test]
fn the_choke_raises_the_idle() {
    let idle = |choke: f32| {
        let mut app = cab(22.0, 12.0, choke, "");
        crank(&mut app, 5.0).expect("did not start");
        key(&mut app, KeyCode::KeyX, false);
        for _ in 0..600 {
            app.update();
        }
        app.world().resource::<DrivetrainState>().rpm
    };
    let (closed, open) = (idle(0.0), idle(1.0));
    assert!((700.0..780.0).contains(&closed), "{closed}");
    assert!((1150.0..1300.0).contains(&open), "{open}");
}

#[test]
fn the_battery_stays_live_with_its_starter_cable_off() {
    let mut app = cab(20.0, 12.0, 0.0, "");
    let cable = (0..15).find(|&i| cable_label(i) == "Power BatToStarter").unwrap();
    app.world_mut().resource_mut::<Harness>().pull(HeldEnd { cable, end: CableEnd::B }).unwrap();
    for _ in 0..300 {
        app.update();
    }
    assert!(sim(&app).battery_volts < 1.0, "the starting circuit is broken");
    assert!(sim(&app).battery_live, "but the hanging cable is still on a charged battery");
}
