//! The saved game without a world: the round trip, what a file may leave out or get wrong, and the
//! rules that keep a good file from being lost.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use my_golf_4_car::bukhanka::assets::WheelCorner;
use my_golf_4_car::bukhanka::atmos_weather::WeatherPreset;
use my_golf_4_car::bukhanka::cab_controls::WiperMode;
use my_golf_4_car::bukhanka::engine_sim::DriveMode;
use my_golf_4_car::bukhanka::fluids::{FluidKind, FuelTankSelect, OIL_BRIM_L, ServicePointKind};
use my_golf_4_car::bukhanka::save::io::{
    ReadError, SaveWriter, Unreadable, WriteError, exists, keep_old, keep_partial, parse, read, to_ron,
};
use my_golf_4_car::bukhanka::save::*;
use my_golf_4_car::bukhanka::tire_physics::TireCompound;

const RIM: &str = "Part_Wheel_Rim_FL";
const DOOR: &str = "Part_Door_FL";
const HEAD: &str = "Part_UMZ417_CylinderHead";
const TOOLBOX: &str = "Tool_Toolbox_Metal";
const BAG: &str = "Item_Backpack_Canvas";
const WRENCH: &str = "Tool_Wrench_13mm";
const RATCHET: &str = "Tool_Ratchet_Handle";
const SOCKET: &str = "Tool_Socket_13mm";
const LAMP: &str = "Tool_WorkLamp";
const FUNNEL: &str = "Item_Funnel";
const JACK: &str = "Tool_BottleJack";
const HOOK: &str = "Workbench Lamp Hook";
const WIRE: &str = "Wire_HV_Spark_1";
const CHAINS_ID: &str = "spawned:chains:1";
const TYRE_ID: &str = "spawned:tire_summer:2";

fn at(x: f32, y: f32, z: f32) -> Pose {
    Pose { pos: [x, y, z], ..Pose::default() }
}

fn loose(x: f32, y: f32, z: f32) -> Option<Place> {
    Some(Place::Loose { at: at(x, y, z), clear: false })
}

fn thing(node: &str, x: f32) -> ItemDto {
    ItemDto { node: node.into(), place: loose(x, 0.9, -4.0), ..ItemDto::default() }
}

fn named<T: Clone>(entries: &[(&str, T)]) -> BTreeMap<String, T> {
    entries.iter().map(|(name, value)| (name.to_string(), value.clone())).collect()
}

/// A small world as it is born, with every block filled.
fn born() -> SaveV1 {
    let fluid = |kind, litres| Some(FluidDto { kind, litres });
    let items = [
        (TOOLBOX, ItemDto { slots: 8, ..thing(TOOLBOX, 1.0) }),
        (BAG, ItemDto { slots: 10, ..thing(BAG, 2.0) }),
        (WRENCH, thing(WRENCH, 3.0)),
        (RATCHET, thing(RATCHET, 4.0)),
        (SOCKET, thing(SOCKET, 5.0)),
        (LAMP, thing(LAMP, 6.0)),
        (FUNNEL, thing(FUNNEL, 7.0)),
        (JACK, thing(JACK, 8.0)),
        (
            "Item_Canister_MotorOil_5L",
            ItemDto { fluid: fluid(FluidKind::MotorOil, 4.0), ..thing("Item_Canister_MotorOil_5L", 9.0) },
        ),
    ];
    let parts = [
        (DOOR, PartDto::default()),
        (RIM, PartDto::default()),
        (HEAD, PartDto { condition: Some(1.0), ..PartDto::default() }),
    ];
    SaveV1 {
        version: VERSION,
        parts: named(&parts),
        bolts: named(&[("Socket_Bolt_Head_01", BoltDto::default()), ("Socket_Bolt_Head_02", BoltDto::default())]),
        wires: named(&[(
            WIRE,
            WireDto { a: WireEnd::On("Conn_Dist_1".into()), b: WireEnd::On("Conn_SparkPlug_1".into()) },
        )]),
        items: named(&items),
        hands: Some(HandsDto::default()),
        fluids: Some(FluidsDto {
            waste_drum: FluidDto { kind: FluidKind::MotorOil, litres: 0.0 },
            ..FluidsDto::default()
        }),
        tires: named(&[(RIM, TyreDto::default()), ("Part_Wheel_Spare", TyreDto::default())]),
        engine: Some(EngineDto::default()),
        cab: Some(CabDto { hinges: named(&[(DOOR, false), ("Part_Toolbox_Lid", false)]), ..CabDto::default() }),
        jacks: named(&[(JACK, JackDto::default())]),
        world: Some(WorldDto {
            hour: 9.0,
            gates: named(&[("Garage_Gate_L", true), ("Garage_Gate_R", true)]),
            hooks: BTreeSet::from([HOOK.to_string()]),
            ..WorldDto::default()
        }),
        orders: Some(OrdersDto::default()),
        player: Some(PlayerDto { pos: [-2.0, 1.0, -3.0], ..PlayerDto::default() }),
        van: Some(at(0.0, 0.02, 0.0)),
        ..SaveV1::default()
    }
}

/// The same world after a while of play: something in every block differs.
fn played() -> SaveV1 {
    let mut save = born();
    save.saved_at = 1_800_000_000;
    let turned = [0.0, 0.707_106_77, 0.0, 0.707_106_77];
    save.parts.insert(DOOR.into(), PartDto { installed: false, condition: None, place: loose(2.0, 0.4, 1.0) });
    save.parts.insert(
        HEAD.into(),
        PartDto {
            installed: false,
            condition: Some(0.4),
            place: Some(Place::Cargo(Pose { pos: [0.1, 0.8, -1.0], rot: turned })),
        },
    );
    save.bolts.insert("Socket_Bolt_Head_01".into(), BoltDto { tightness: 0.25, occupied: true });
    save.bolts.insert("Socket_Bolt_Head_02".into(), BoltDto { tightness: 0.0, occupied: false });
    save.wires.get_mut(WIRE).unwrap().b = WireEnd::Hanging;

    let stowed = |container: &str, slot, order| Some(Place::Stowed { container: container.into(), slot, order });
    let mut place = |id: &str, to| save.items.get_mut(id).unwrap().place = to;
    place(WRENCH, stowed(TOOLBOX, 0, 0));
    place(SOCKET, Some(Place::Ratchet(RATCHET.into())));
    place(RATCHET, stowed(TOOLBOX, 1, 1));
    place(LAMP, Some(Place::Hung(HOOK.into())));
    place(FUNNEL, Some(Place::Filler(ServicePointKind::OilFiller)));
    place(BAG, Some(Place::Held));
    place(JACK, Some(Place::Stood(at(-1.0, 0.0, 1.5))));
    save.items.get_mut("Item_Canister_MotorOil_5L").unwrap().fluid =
        Some(FluidDto { kind: FluidKind::MotorOil, litres: 1.5 });
    save.items.insert(
        CHAINS_ID.into(),
        ItemDto { node: "Item_Spare_Chains".into(), place: Some(Place::Chains(RIM.into())), ..ItemDto::default() },
    );
    let summer = TyreDto { compound: TireCompound::Summer, pressure_bar: 1.8, ..TyreDto::default() };
    save.items.insert(
        TYRE_ID.into(),
        ItemDto { tyre: Some(summer), place: stowed(BAG, 0, 0), ..thing("Item_Spare_Tire_Summer", 1.0) },
    );
    save.loose_fasteners = named(&[
        ("bolt:000", FastenerDto { size: 10, count: 2, place: Some(Place::Held) }),
        ("bolt:001", FastenerDto { size: 13, count: 3, place: stowed(BAG, 1, 1) }),
        ("bolt:002", FastenerDto { size: 13, count: 1, place: loose(1.0, 0.05, 2.0) }),
    ]);
    save.hands = Some(HandsDto { main: Some("bolt:000".into()), off: None, worn: Some(BAG.into()) });
    save.fluids = Some(FluidsDto {
        oil_l: 1.2,
        fuel_right_l: 3.0,
        valve: FuelTankSelect::Right,
        boiled_off_l: 0.5,
        waste_drum: FluidDto { kind: FluidKind::Coolant, litres: 6.0 },
        ..FluidsDto::default()
    });
    save.puddles = named(&[
        ("puddle:00", PuddleDto { litres: 0.4, pos: [0.0, 0.006, 1.0], yaw: 1.0, ..PuddleDto::default() }),
        (
            "puddle:01",
            PuddleDto { kind: FluidKind::Coolant, litres: 1.1, aspect: 1.2, pos: [2.0, 0.004, 0.0], yaw: -2.0 },
        ),
    ]);
    save.tires.insert(
        RIM.into(),
        TyreDto { pressure_bar: 0.3, punctured: true, leak_rate_bar_s: 0.26, tread_wear: 0.2, ..TyreDto::default() },
    );
    save.engine = Some(EngineDto {
        ignition_on: true,
        choke: 0.5,
        coolant_temp_c: 74.0,
        headlights_on: true,
        gear: 1,
        lever_gap: (1, 2),
        drive_mode: DriveMode::FourWdLow,
        handbrake: true,
        cabin_temp_c: 15.0,
        windshield_frost: 0.3,
        ..EngineDto::default()
    });
    save.cab = Some(CabDto {
        wiper_mode: WiperMode::Slow,
        heater_fan_on: true,
        cabin_light_on: true,
        doghouse_latched: [false, true, false, true],
        window_crank_l_turns: 2.5,
        window_crank_r_turns: 0.5,
        hinges: named(&[(DOOR, true), ("Part_Toolbox_Lid", true)]),
    });
    save.jacks = named(&[(
        JACK,
        JackDto {
            corner: Some(WheelCorner::FrontLeft),
            axle: None,
            height: 0.12,
            target: 0.14,
            saddle: Some(SaddleDto { at: [-0.7, 0.4, 1.1], rest: 0.35 }),
        },
    )]);
    let world = save.world.as_mut().unwrap();
    (world.hour, world.weather) = (17.5, Some(WeatherPreset::Rain));
    (world.wetness, world.snow_depth, world.van_wetness, world.van_mud) = (0.7, 0.05, 0.6, 0.4);
    world.garage_lights = false;
    world.gates.insert("Garage_Gate_L".into(), false);
    world.hazards_seen = vec![true, false, true];
    save.orders =
        Some(OrdersDto { money_uah: 1420, completed: 2, failed: 1, next_job_in: 0.0, time_left_s: Some(95.5), bought: 2 });
    save.player = Some(PlayerDto { pos: [3.0, 0.6, 1.0], yaw: 2.1, pitch: -0.4, in_cab: false, crouching: true });
    save.van = Some(Pose { pos: [4.0, 0.1, 12.0], rot: turned });
    save
}

fn assert_same(a: &SaveV1, b: &SaveV1) {
    assert_eq!(diff(a, b, 1e-4), Vec::<String>::new());
}

#[track_caller]
fn warned(warnings: &[String], about: &str) {
    assert!(warnings.iter().any(|w| w.contains(about)), "no warning about {about:?} in {warnings:#?}");
}

/// A folder of this test's own, empty, and the slot in it.
fn slot(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("save-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.join("slot.ron")
}

fn files(slot: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(slot.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn starting<'a>(files: &'a [String], with: &str) -> Vec<&'a String> {
    files.iter().filter(|f| f.starts_with(with)).collect()
}

fn read_text(slot: &Path, name: &str) -> String {
    fs::read_to_string(slot.with_file_name(name)).unwrap()
}

fn saved(slot: &Path, money: i32) {
    let mut save = born();
    save.orders.as_mut().unwrap().money_uah = money;
    let mut writer = SaveWriter::default();
    writer.arm(None);
    writer.write_now(slot, save).unwrap();
}

fn money(text: &str) -> i32 {
    parse(text).unwrap().orders.unwrap().money_uah
}

#[test]
fn every_block_survives_the_file_and_the_merge() {
    let played = played();
    let text = to_ron(&played);
    let read = parse(&text).unwrap();
    assert_eq!(read, played);
    assert_eq!(to_ron(&read), text, "one save, one text");
    let (merged, warnings) = merge(&born(), read);
    assert_eq!(warnings, Vec::<String>::new());
    assert_same(&played, &merged);
    // And the world as born, over itself.
    let (merged, warnings) = merge(&born(), born());
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(merged, born());
}

#[test]
fn the_played_world_differs_from_the_born_one_in_every_block() {
    let found = diff(&born(), &played(), 0.01);
    for block in [
        "parts.", "bolts.", "loose_fasteners.", "wires.", "items.", "hands.", "fluids.", "puddles.", "tires.",
        "engine.", "cab.", "jacks.", "world.", "orders.", "player.", "van.",
    ] {
        assert!(found.iter().any(|d| d.starts_with(block)), "no difference in {block} {found:#?}");
    }
}

#[test]
fn diff_names_the_field_and_allows_places_the_tolerance() {
    let a = played();
    let mut b = a.clone();
    b.saved_at += 60;
    b.van.as_mut().unwrap().pos[2] += 0.02;
    // The same turn, said the other way round.
    b.van.as_mut().unwrap().rot = a.van.unwrap().rot.map(|v| -v);
    b.player.as_mut().unwrap().yaw += std::f32::consts::TAU;
    assert_eq!(diff(&a, &b, 0.05), Vec::<String>::new());
    assert_eq!(diff(&a, &b, 0.01).len(), 1, "{:?}", diff(&a, &b, 0.01));
    assert!(diff(&a, &b, 0.01)[0].starts_with("van.pos.z: "));
    b = a.clone();
    b.bolts.get_mut("Socket_Bolt_Head_01").unwrap().tightness = 0.5;
    assert_eq!(diff(&a, &b, 0.05), ["bolts.Socket_Bolt_Head_01.tightness: 0.25 != 0.5"]);
    b = a.clone();
    b.items.remove(WRENCH);
    assert!(diff(&a, &b, 0.05)[0].starts_with("items.Tool_Wrench_13mm: only in the first"));
    assert!(diff(&b, &a, 0.05)[0].starts_with("items.Tool_Wrench_13mm: only in the second"));
}

#[test]
fn loose_bolts_and_puddles_are_matched_whatever_their_numbers() {
    let a = played();
    let mut b = a.clone();
    let fasteners: Vec<_> = std::mem::take(&mut b.loose_fasteners).into_values().rev().collect();
    b.loose_fasteners = fasteners.into_iter().enumerate().map(|(n, f)| (format!("e{n}"), f)).collect();
    b.hands.as_mut().unwrap().main = Some("e2".into());
    let puddles: Vec<_> = std::mem::take(&mut b.puddles).into_values().rev().collect();
    b.puddles = puddles.into_iter().enumerate().map(|(n, p)| (format!("p{n}"), p)).collect();
    assert_same(&a, &b);
    // Numbered again, the two are one file.
    let mut a = a.clone();
    a.renumber();
    b.renumber();
    assert_eq!(to_ron(&a), to_ron(&b));
    assert_eq!(b.hands.as_ref().unwrap().main.as_deref(), Some("bolt:000"));
    assert_eq!(b.loose_fasteners["bolt:000"].size, 10);
    // A handful more or less is one difference, not a shuffle of the whole list.
    b.loose_fasteners.remove("bolt:002");
    let found = diff(&a, &b, 0.01);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("only in the first"));
}

#[test]
fn a_name_the_file_lacks_keeps_the_world_s() {
    let mut file = played();
    file.parts.remove(DOOR);
    file.items.remove(LAMP);
    file.tires.remove(RIM);
    file.world.as_mut().unwrap().gates.remove("Garage_Gate_L");
    file.cab.as_mut().unwrap().hinges.remove(DOOR);
    let (merged, _) = merge(&born(), file);
    assert_eq!(merged.parts[DOOR], born().parts[DOOR]);
    assert_eq!(merged.items[LAMP], born().items[LAMP]);
    assert_eq!(merged.tires[RIM], born().tires[RIM]);
    assert_eq!(merged.world.unwrap().gates["Garage_Gate_L"], true);
    assert_eq!(merged.cab.unwrap().hinges[DOOR], false);
}

#[test]
fn a_name_the_world_lacks_is_warned_of_and_dropped() {
    let mut file = born();
    file.parts.insert("Part_Flux_Capacitor".into(), PartDto::default());
    file.bolts.insert("Socket_Bolt_Nowhere".into(), BoltDto::default());
    file.items.insert("Tool_Sonic".into(), thing("Tool_Sonic", 0.0));
    file.items.insert("spawned:anvil:3".into(), thing("Item_Spare_Anvil", 0.0));
    file.wires.insert("Wire_Imaginary".into(), WireDto::default());
    file.tires.insert("Part_Wheel_Rim_Sixth".into(), TyreDto::default());
    file.jacks.insert("Tool_Skyhook".into(), JackDto::default());
    file.world.as_mut().unwrap().gates.insert("Garage_Gate_Up".into(), true);
    file.loose_fasteners.insert("bolt:000".into(), FastenerDto { size: 7, count: 1, place: loose(0.0, 0.0, 0.0) });
    let (merged, warnings) = merge(&born(), file);
    for name in [
        "Part_Flux_Capacitor", "Socket_Bolt_Nowhere", "Tool_Sonic", "spawned:anvil:3", "Wire_Imaginary",
        "Part_Wheel_Rim_Sixth", "Tool_Skyhook", "Garage_Gate_Up", "no size 7",
    ] {
        warned(&warnings, name);
    }
    assert_same(&born(), &merged);
}

#[test]
fn a_missing_block_or_field_is_as_the_factory_had_it() {
    let (merged, warnings) = merge(&born(), parse("(version: 1)").unwrap());
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(merged, born());

    let text = r#"(
        version: 1,
        parts: {"Part_UMZ417_CylinderHead": ()},
        bolts: {"Socket_Bolt_Head_01": ()},
        wires: {"Wire_HV_Spark_1": (b: Hanging)},
        items: {"Item_Canister_MotorOil_5L": (), "Tool_Toolbox_Metal": (place: Some(Loose()))},
        engine: Some((gear: 2)),
        cab: Some(()),
        player: Some((yaw: 1.0)),
        world: Some((van_mud: 0.5)),
        orders: Some(()),
    )"#;
    let (merged, warnings) = merge(&born(), parse(text).unwrap());
    let head = &merged.parts[HEAD];
    assert!(head.installed);
    assert_eq!(head.condition, Some(1.0));
    assert_eq!(merged.bolts["Socket_Bolt_Head_01"], BoltDto { tightness: 1.0, occupied: true });
    assert_eq!(merged.wires[WIRE].a, born().wires[WIRE].a);
    assert_eq!(merged.wires[WIRE].b, WireEnd::Hanging);
    let can = "Item_Canister_MotorOil_5L";
    assert_eq!(merged.items[can], born().items[can]);
    assert_eq!(merged.items[TOOLBOX].slots, 8, "the world says how many slots");
    assert_eq!(merged.items[TOOLBOX].place, born().items[TOOLBOX].place);
    let engine = merged.engine.unwrap();
    assert_eq!((engine.gear, engine.lever_gap), (2, (-1, 1)));
    assert_eq!(merged.cab.as_ref().unwrap().doghouse_latched, [true; 4]);
    assert_eq!(merged.cab.unwrap().hinges, born().cab.unwrap().hinges);
    let player = merged.player.unwrap();
    assert_eq!((player.pos, player.yaw), (born().player.unwrap().pos, 1.0));
    let world = merged.world.unwrap();
    assert_eq!((world.hour, world.van_mud, world.garage_lights), (9.0, 0.5, true));
    assert_eq!(merged.orders.unwrap().money_uah, 850);
    // Only what had no factory value to take was worth a word.
    assert!(warnings.iter().all(|w| w.contains("position") || w.contains("number")), "{warnings:#?}");
}

#[test]
fn what_is_not_born_with_the_world_is_the_file_s_own() {
    let (merged, warnings) = merge(&born(), played());
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(merged.items[CHAINS_ID].place, Some(Place::Chains(RIM.into())));
    assert_eq!(merged.items[TYRE_ID].tyre.as_ref().unwrap().compound, TireCompound::Summer);
    assert_eq!(merged.loose_fasteners.len(), 3);
    assert_eq!(merged.puddles.len(), 2);
    // A bought thing the file no longer has is gone, whatever the world being loaded over holds.
    let (merged, _) = merge(&played(), born());
    assert!(!merged.items.contains_key(CHAINS_ID));
    assert!(merged.loose_fasteners.is_empty() && merged.puddles.is_empty());
}

#[test]
fn bad_numbers_are_put_right() {
    let mut file = played();
    let nan = f32::NAN;
    file.parts.get_mut(HEAD).unwrap().condition = Some(nan);
    file.items.get_mut(TYRE_ID).unwrap().tyre.as_mut().unwrap().pressure_bar = nan;
    file.parts.get_mut(DOOR).unwrap().place = loose(nan, 0.0, 0.0);
    file.bolts.get_mut("Socket_Bolt_Head_01").unwrap().tightness = f32::INFINITY;
    file.items.get_mut(TYRE_ID).unwrap().condition = Some(nan);
    file.items.get_mut(WRENCH).unwrap().place = Some(Place::Stood(Pose { pos: [1.0; 3], rot: [0.0; 4] }));
    file.fluids.as_mut().unwrap().oil_l = -3.0;
    file.engine.as_mut().unwrap().gear = 9;
    file.engine.as_mut().unwrap().coolant_temp_c = nan;
    file.van = Some(Pose { pos: [1e30, 0.0, nan], rot: [0.0; 4] });
    file.player.as_mut().unwrap().yaw = f32::NEG_INFINITY;
    file.puddles.get_mut("puddle:00").unwrap().pos = [nan; 3];
    file.jacks.get_mut(JACK).unwrap().saddle = Some(SaddleDto { at: [0.0; 3], rest: nan });
    file.orders.as_mut().unwrap().completed = u32::MAX;
    file.world.as_mut().unwrap().hour = 30.0;
    // Through the text, as from a hand-edited file.
    let (merged, warnings) = merge(&born(), parse(&to_ron(&file)).unwrap());
    assert!(!warnings.is_empty());
    assert_eq!(merged.parts[HEAD].condition, Some(1.0));
    assert!(merged.parts[DOOR].installed, "a part that is nowhere goes back on");
    assert_eq!(merged.bolts["Socket_Bolt_Head_01"].tightness, 1.0);
    assert_eq!(merged.items[TYRE_ID].condition, Some(1.0));
    assert_eq!(merged.items[TYRE_ID].tyre.as_ref().unwrap().pressure_bar, TyreDto::default().pressure_bar);
    assert_eq!(merged.fluids.as_ref().unwrap().oil_l, 0.0);
    let engine = merged.engine.as_ref().unwrap();
    assert_eq!((engine.gear, engine.coolant_temp_c), (4, 22.0));
    assert_eq!(merged.van.unwrap().pos, [0.0, 0.02, 0.0]);
    assert_eq!(merged.van.unwrap().rot, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(merged.player.as_ref().unwrap().yaw, 0.0);
    assert!(!merged.puddles.contains_key("puddle:00"));
    assert_eq!(merged.jacks[JACK], JackDto::default());
    assert_eq!(merged.orders.as_ref().unwrap().completed, 1_000_000);
    assert_eq!(merged.world.as_ref().unwrap().hour, 6.0);
    assert!(!to_ron(&merged).contains("NaN") && !to_ron(&merged).contains("inf"));
    // What came out is sound: nothing more to put right.
    assert_eq!(merge(&born(), merged).1, Vec::<String>::new());
}

#[test]
fn impossible_places_and_references_are_undone() {
    let stowed = |container: &str, slot| Some(Place::Stowed { container: container.into(), slot, order: 0 });
    let ground = |save: &SaveV1, id: &str| matches!(save.items[id].place, Some(Place::Loose { .. }));
    let case = |change: &dyn Fn(&mut SaveV1), about: &str| {
        let mut file = played();
        change(&mut file);
        let (merged, warnings) = merge(&born(), file);
        warned(&warnings, about);
        assert_eq!(merge(&born(), merged.clone()).1, Vec::<String>::new(), "{about}");
        merged
    };
    let set = |save: &mut SaveV1, id: &str, place| save.items.get_mut(id).unwrap().place = place;

    let merged = case(&|f| set(f, WRENCH, stowed(TOOLBOX, 8)), "no slot 8");
    assert_eq!(merged.items[WRENCH].place, born().items[WRENCH].place);
    let merged = case(&|f| set(f, WRENCH, stowed("Tool_Gone", 0)), "no container");
    assert!(ground(&merged, WRENCH));
    let merged = case(&|f| set(f, WRENCH, stowed(LAMP, 0)), "no container");
    assert!(ground(&merged, WRENCH));
    let merged = case(&|f| set(f, TOOLBOX, stowed(TOOLBOX, 3)), "does not go in a container");
    assert!(ground(&merged, TOOLBOX));
    let merged = case(&|f| set(f, FUNNEL, stowed(TOOLBOX, 0)), "is taken");
    assert!(ground(&merged, WRENCH) ^ ground(&merged, FUNNEL), "one of the two stays");
    case(&|f| set(f, LAMP, Some(Place::Hung("Sky Hook".into()))), "cannot hang");
    case(&|f| set(f, WRENCH, Some(Place::Hung(HOOK.into()))), "cannot hang");
    case(&|f| set(f, WRENCH, Some(Place::Ratchet(RATCHET.into()))), "cannot be fitted");
    case(&|f| set(f, SOCKET, Some(Place::Ratchet("Tool_Gone".into()))), "cannot be fitted");
    case(&|f| set(f, CHAINS_ID, Some(Place::Chains("Part_Door_FL".into()))), "cannot be chains");
    case(&|f| set(f, WRENCH, Some(Place::Filler(ServicePointKind::OilFiller))), "only the funnel");
    let merged = case(&|f| set(f, WRENCH, Some(Place::Stood(at(0.0, 0.0, 0.0)))), "only a jack");
    assert!(ground(&merged, WRENCH));
    let merged = case(&|f| set(f, WRENCH, Some(Place::Held)), "held by no hand");
    assert!(ground(&merged, WRENCH));

    let merged = case(&|f| f.hands.as_mut().unwrap().main = Some("Tool_Gone".into()), "not there");
    assert_eq!(merged.hands.unwrap().main, None);
    // In a hand and in the toolbox at once: the toolbox has it.
    let merged = case(&|f| f.hands.as_mut().unwrap().main = Some(WRENCH.into()), "not there");
    assert!(matches!(merged.items[WRENCH].place, Some(Place::Stowed { .. })));
    // An installed part in a hand stays installed.
    let merged = case(&|f| f.hands.as_mut().unwrap().main = Some(RIM.into()), "not there");
    assert!(merged.parts[RIM].installed);
    let merged = case(&|f| f.parts.get_mut(RIM).unwrap().place = stowed(TOOLBOX, 5), "installed, and also");
    assert_eq!(merged.parts[RIM], born().parts[RIM]);
    let merged = case(&|f| f.parts.get_mut(DOOR).unwrap().place = stowed(TOOLBOX, 9), "no slot 9");
    assert!(merged.parts[DOOR].installed);
    let merged = case(&|f| f.hands.as_mut().unwrap().off = Some("bolt:000".into()), "other hand already");
    assert_eq!(merged.hands.unwrap().off, None);
    let merged = case(&|f| f.hands.as_mut().unwrap().worn = Some("bolt:000".into()), "only the backpack");
    assert!(merged.hands.unwrap().worn.is_none());
    let merged = case(&|f| f.orders.as_mut().unwrap().bought = 0, "less than the things there are");
    assert_eq!(merged.orders.unwrap().bought, 2);

    let end = |end: WireEnd| move |f: &mut SaveV1| f.wires.get_mut(WIRE).unwrap().a = end.clone();
    for bad in [WireEnd::On("Conn_Nowhere".into()), WireEnd::On("Conn_Battery_Pos".into())] {
        let merged = case(&end(bad), "cannot be");
        assert_eq!(merged.wires[WIRE].a, born().wires[WIRE].a);
    }
    let merged = case(&end(WireEnd::Hanging), "both ends hanging");
    assert_eq!(merged.wires[WIRE].a, born().wires[WIRE].a);
    let both = |f: &mut SaveV1| {
        let wire = f.wires.get_mut(WIRE).unwrap();
        (wire.a, wire.b) = (WireEnd::On("Conn_SparkPlug_1".into()), WireEnd::On("Conn_SparkPlug_1".into()));
    };
    let merged = case(&both, "one terminal");
    assert_eq!(merged.wires[WIRE], born().wires[WIRE]);

    // A jack that is not standing holds nothing up.
    let merged = case(&|f| set(f, JACK, loose(0.0, 0.1, 0.0)), "lifting nothing");
    assert_eq!(merged.jacks[JACK], JackDto::default());
    let merged = case(&|f| f.jacks.get_mut(JACK).unwrap().saddle = None, "lifting nothing");
    assert_eq!(merged.jacks[JACK].height, 0.0);
}

#[test]
fn a_bolt_in_the_second_hand_alone_moves_to_the_first() {
    let mut file = played();
    file.hands = Some(HandsDto { main: None, off: Some("bolt:000".into()), worn: Some(BAG.into()) });
    let (merged, warnings) = merge(&born(), file);
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(merged.hands.unwrap().main.as_deref(), Some("bolt:000"));
}

#[test]
fn what_is_not_a_save_is_broken_and_a_later_one_is_newer() {
    for text in ["", "()", "(version: 0)", "(version: 1, parts: 7)", "hello", "(version: 1"] {
        assert!(matches!(parse(text), Err(Unreadable::Broken(_))), "{text:?}");
    }
    let later = r#"(
        saved_at: 5,
        parts: [Moved(to: (1.0, 2.0), why: Some("a }) in a string")), Sold, Kept(3)],
        engine: Rotary(rotors: 2, kind: Wankel(1)),
        hands: (left: 'a', right: {1: [()]}),
        version: 2,
    )"#;
    assert_eq!(parse(later), Err(Unreadable::Newer(2)));
}

#[test]
fn a_truncated_slot_falls_back_to_the_backup() {
    let slot = slot("truncated");
    assert!(!exists(&slot));
    assert_eq!(read(&slot).unwrap_err(), ReadError::Missing);
    saved(&slot, 1);
    saved(&slot, 2);
    assert_eq!(files(&slot), ["slot.ron", "slot.ron.bak"]);
    let loaded = read(&slot).unwrap();
    assert!(!loaded.backup);
    assert_eq!(loaded.save.orders.unwrap().money_uah, 2);

    let whole = fs::read(&slot).unwrap();
    fs::write(&slot, &whole[..whole.len() / 2]).unwrap();
    let loaded = read(&slot).unwrap();
    assert!(loaded.backup);
    assert_eq!(loaded.from, slot.with_file_name("slot.ron.bak"));
    assert_eq!(loaded.save.orders.unwrap().money_uah, 1);
    assert_eq!(fs::read(&slot).unwrap().len(), whole.len() / 2, "reading changes nothing");

    // A crash between the two renames leaves only the backup.
    fs::remove_file(&slot).unwrap();
    assert!(exists(&slot));
    assert!(read(&slot).unwrap().backup);

    fs::write(&slot, "nonsense").unwrap();
    fs::write(slot.with_file_name("slot.ron.bak"), "(").unwrap();
    assert!(matches!(read(&slot).unwrap_err(), ReadError::Broken(_)));
    fs::remove_file(slot.with_file_name("slot.ron.bak")).unwrap();
    assert!(matches!(read(&slot).unwrap_err(), ReadError::Broken(_)));
}

#[test]
fn a_newer_save_is_refused_and_kept() {
    let slot = slot("newer");
    saved(&slot, 1);
    saved(&slot, 2);
    let later = "(version: 3, shape: Unknown(1))";
    fs::write(&slot, later).unwrap();
    // Not passed over for the older one that could be read.
    assert_eq!(read(&slot).unwrap_err(), ReadError::Newer(3));
    assert_eq!(read_text(&slot, "slot.ron"), later);
    assert_eq!(money(&read_text(&slot, "slot.ron.bak")), 1);

    saved(&slot, 4);
    saved(&slot, 5);
    let names = files(&slot);
    let aside = starting(&names, "slot.ron.v3-");
    assert_eq!(aside.len(), 1, "{names:?}");
    assert_eq!(read_text(&slot, aside[0]), later);
    assert_eq!(money(&read_text(&slot, "slot.ron")), 5);
    assert_eq!(money(&read_text(&slot, "slot.ron.bak")), 4);
}

#[test]
fn a_broken_file_is_never_rotated_over_a_good_backup() {
    let slot = slot("broken");
    saved(&slot, 1);
    saved(&slot, 2);
    fs::write(&slot, "(version: 1, parts: ").unwrap();
    saved(&slot, 3);
    assert_eq!(money(&read_text(&slot, "slot.ron")), 3);
    assert_eq!(money(&read_text(&slot, "slot.ron.bak")), 1);
    let names = files(&slot);
    let aside = starting(&names, "slot.ron.broken-");
    assert_eq!(aside.len(), 1, "{names:?}");
    assert_eq!(read_text(&slot, aside[0]), "(version: 1, parts: ");

    // A backup that is not ours is not written over either, and two set aside in one second differ.
    fs::write(slot.with_file_name("slot.ron.bak"), "junk").unwrap();
    saved(&slot, 4);
    fs::write(&slot, "more junk").unwrap();
    saved(&slot, 5);
    let names = files(&slot);
    let mut kept: Vec<String> =
        starting(&names, "slot.ron.broken-").iter().map(|f| read_text(&slot, f)).collect();
    kept.sort();
    assert_eq!(kept, ["(version: 1, parts: ", "junk", "more junk"]);
    assert_eq!(money(&read_text(&slot, "slot.ron.bak")), 3);
}

#[test]
fn a_new_game_copies_the_old_one_aside() {
    let slot = slot("old");
    assert_eq!(keep_old(&slot).unwrap(), Vec::<PathBuf>::new());
    saved(&slot, 1);
    saved(&slot, 2);
    let first = keep_old(&slot).unwrap();
    let second = keep_old(&slot).unwrap();
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first, second, "never over an earlier copy");
    assert_eq!(money(&fs::read_to_string(&first[0]).unwrap()), 2);
    // The autosaves of the new game leave the copies alone.
    saved(&slot, 3);
    saved(&slot, 4);
    assert_eq!(money(&fs::read_to_string(&first[0]).unwrap()), 2);

    // A damaged slot leaves the backup as the only game: it is copied too.
    fs::write(&slot, "junk").unwrap();
    let copies = keep_old(&slot).unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(money(&fs::read_to_string(&copies[1]).unwrap()), 3);

    let partial = keep_partial(&slot.with_file_name("slot.ron.bak"), &slot).unwrap();
    assert!(partial.file_name().unwrap().to_str().unwrap().starts_with("slot.ron.partial-"));
    assert_eq!(money(&fs::read_to_string(partial).unwrap()), 3);
}

#[test]
fn an_unarmed_game_writes_nothing() {
    let slot = slot("unarmed");
    let mut writer = SaveWriter::default();
    assert!(!writer.armed());
    assert_eq!(writer.start(slot.clone(), born()), Err(WriteError::Unarmed));
    assert_eq!(writer.write_now(&slot, born()), Err(WriteError::Unarmed));
    writer.arm(None);
    writer.disarm();
    assert_eq!(writer.start(slot.clone(), born()), Err(WriteError::Unarmed));
    assert_eq!(writer.write_now(&slot, born()), Err(WriteError::Unarmed));
    assert!(writer.poll().is_none() && writer.wait().is_none());
    assert_eq!(files(&slot), Vec::<String>::new());
}

#[test]
fn a_save_with_a_bad_number_is_not_written() {
    let slot = slot("nan");
    saved(&slot, 1);
    let mut writer = SaveWriter::default();
    writer.arm(None);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut save = born();
        save.van.as_mut().unwrap().pos[1] = bad;
        assert_eq!(writer.write_now(&slot, save), Err(WriteError::NotFinite));
    }
    assert_eq!(files(&slot), ["slot.ron"]);
    // A save built without its version is still ours.
    let unversioned = SaveV1 { version: 0, ..born() };
    assert_eq!(writer.write_now(&slot, unversioned), Ok(()));
    assert!(read(&slot).is_ok());
    // The words in a name are not numbers.
    let mut save = born();
    save.world.as_mut().unwrap().hooks.insert("inf \" NaN".into());
    assert_eq!(writer.write_now(&slot, save), Ok(()));
}

#[test]
fn the_writer_on_the_pool_and_the_one_at_exit_take_turns() {
    let slot = slot("turns");
    let big = |money| {
        let mut save = born();
        save.orders.as_mut().unwrap().money_uah = money;
        for n in 0..3000 {
            let pos = [n as f32 * 0.01, 0.0, 0.0];
            save.puddles.insert(format!("puddle:{n}"), PuddleDto { pos, ..PuddleDto::default() });
        }
        save
    };
    let mut writer = SaveWriter::default();
    writer.arm(None);
    for round in 0..5 {
        writer.start(slot.clone(), big(round * 2)).unwrap();
        assert!(writer.busy());
        assert_eq!(writer.start(slot.clone(), big(99)), Err(WriteError::Busy));
        writer.write_now(&slot, big(round * 2 + 1)).unwrap();
        assert!(!writer.busy());
        assert_eq!(money(&read_text(&slot, "slot.ron")), round * 2 + 1);
        assert_eq!(money(&read_text(&slot, "slot.ron.bak")), round * 2);
    }
    assert_eq!(files(&slot), ["slot.ron", "slot.ron.bak"]);

    // Left to itself, the result is collected once.
    writer.start(slot.clone(), born()).unwrap();
    let done = loop {
        if let Some(done) = writer.poll() {
            break done;
        }
        std::thread::yield_now();
    };
    assert_eq!(done, Ok(()));
    assert!(writer.poll().is_none() && !writer.busy());

    // A failure is told, and the old file stays.
    let under_a_file = slot.join("slot.ron");
    writer.start(under_a_file, born()).unwrap();
    assert!(matches!(writer.wait(), Some(Err(WriteError::Io(_)))));
    assert_eq!(money(&read_text(&slot, "slot.ron")), 850);
}

#[test]
fn oil_over_the_upper_mark_is_not_cut() {
    // The filler takes more than the mark: what was poured in is in the sump when it is loaded.
    let mut file = born();
    file.fluids.as_mut().unwrap().oil_l = 6.2;
    let (merged, warnings) = merge(&born(), file.clone());
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(merged.fluids.unwrap().oil_l, 6.2);
    file.fluids.as_mut().unwrap().oil_l = 7.0;
    let (merged, warnings) = merge(&born(), file);
    warned(&warnings, "oil_l");
    assert_eq!(merged.fluids.unwrap().oil_l, OIL_BRIM_L);
}

#[test]
fn a_misspelled_name_is_not_passed_over() {
    for text in [
        "(version: 1, oders: Some((money_uah: 5)))",
        "(version: 1, orders: Some((mony_uah: 5)))",
        r#"(version: 1, parts: {"a": (instaled: false)})"#,
        r#"(version: 1, items: {"a": (place: Some(Loose(att: (), clear: true)))})"#,
        r#"(version: 1, van: Some((pos: (0.0, 0.0, 0.0), turn: 1)))"#,
    ] {
        assert!(matches!(parse(text), Err(Unreadable::Broken(_))), "{text}");
    }
}

#[test]
fn only_one_run_of_the_game_writes_a_slot() {
    let slot = slot("two-runs");
    let (mut first, mut second) = (SaveWriter::default(), SaveWriter::default());
    assert!(first.arm(Some(&slot)));
    assert!(!second.arm(Some(&slot)), "the first has it");
    assert_eq!(second.start(slot.clone(), born()), Err(WriteError::Unarmed));
    assert_eq!(second.write_now(&slot, born()), Err(WriteError::Unarmed));
    assert!(!slot.exists());
    // A load disarms and arms again: the slot stays the first's all along.
    first.disarm();
    assert!(!second.arm(Some(&slot)));
    assert!(first.arm(Some(&slot)));
    drop(first);
    assert!(second.arm(Some(&slot)), "free once that run has ended");
}
