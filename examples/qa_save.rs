//! Runs the real game for the saved game: from the menu's New Game, captures the world, changes it
//! by the game's own crosshair, clicks and keys (by the game's own functions where a probe cannot
//! aim), and looks for each change in the difference. It also watches the slot: nothing from the
//! menu, then a save on leaving the cab, on time and on quitting.
//!
//! `cargo run --example qa_save -- OUT_DIR`
//!
//! Set `XDG_DATA_HOME` to a folder of the probe's own: the slot there is deleted and written.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use avian3d::prelude::*;
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::message::MessageUpdateSystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::picking::PickingSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{CursorMoved, PresentMode, WindowFocused};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::environment::{GarageLightSwitch, terrain_height_at};
use my_golf_4_car::bukhanka::fluids::{FluidAssets, FluidKind, FluidServicePoint, ServicePointKind, spawn_pour_stream};
use my_golf_4_car::bukhanka::gearbox_sim::spawn_assembly_socket;
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractKind, InteractionTarget};
use my_golf_4_car::bukhanka::loc_keys::LocKey;
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::save::io::{SaveWriter, read};
use my_golf_4_car::bukhanka::save::{Autosave, Baseline, SaveV1, capture, diff, merge};
use my_golf_4_car::bukhanka::shelf_items::{ShopDisplay, SpawnedId};
use my_golf_4_car::bukhanka::state::{AppState, PlayState};
use my_golf_4_car::bukhanka::tire_physics::TireState;
use my_golf_4_car::bukhanka::ui::main_menu::SaveSlot;
use my_golf_4_car::bukhanka::ui::theme::Tr;

/// Places and angles closer than this are the same.
const TOLERANCE: f32 = 0.01;

/// Where the eye is tried from around a thing outside the van, from that thing.
const AROUND: [Vec3; 10] = [
    Vec3::new(-0.9, 0.8, 0.0),
    Vec3::new(-0.6, 1.3, 0.3),
    Vec3::new(-0.6, 1.3, -0.3),
    Vec3::new(0.0, 1.4, 0.2),
    Vec3::new(-1.3, 0.3, 0.0),
    Vec3::new(0.9, 0.8, 0.0),
    Vec3::new(0.0, 0.3, 1.1),
    Vec3::new(0.0, 0.3, -1.1),
    Vec3::new(0.3, 1.2, 0.8),
    Vec3::new(-0.45, 0.1, 0.2),
];
/// And the eye in the cab, in the van's frame.
const IN_VAN: [Vec3; 8] = [
    Vec3::new(0.62, 1.62, 1.10),
    Vec3::new(-0.55, 1.62, 1.10),
    Vec3::new(0.45, 1.70, 0.55),
    Vec3::new(-0.35, 1.70, 0.55),
    Vec3::new(0.55, 1.45, 1.45),
    Vec3::new(0.0, 1.75, 0.80),
    Vec3::new(1.9, 1.5, 1.2),
    Vec3::new(-1.9, 1.5, 1.2),
];

#[derive(Clone, Copy, Debug)]
enum What {
    /// An item or a part or a hook or a gate, by its name.
    Named(&'static str),
    Display(&'static str),
    /// The bought thing of this node.
    Bought(&'static str),
    Terminal(&'static str),
    Bolt(&'static str),
    Switch,
    Filler(ServicePointKind),
}

type Act = Box<dyn FnMut(&mut World) + Send + Sync>;
type Ready = Box<dyn FnMut(&mut World) -> bool + Send + Sync>;

enum Step {
    Wait(f32),
    Do(Act),
    Until(&'static str, f32, Ready),
    /// Tries eye places until the crosshair names the thing, and keeps looking from there.
    Reach(What),
    /// Looks at a point given in the van's frame, from another.
    Look(Vec3, Vec3),
    Click,
    Press(KeyCode),
    ShiftClick,
    /// Captures, and looks in the difference from the last capture for each of these.
    Changed(&'static str, Vec<&'static str>),
}

#[derive(Resource, Default)]
struct Probe {
    script: VecDeque<Step>,
    since: Option<f32>,
    out: String,
    view: Option<(Vec3, Vec3)>,
    trying: usize,
    press: Vec<KeyCode>,
    click: bool,
    last: Option<SaveV1>,
    fails: u32,
}

/// The capture made just before quitting, to be compared with what is in the file afterwards.
#[derive(Resource, Clone, Default)]
struct AtExit(Arc<Mutex<Option<SaveV1>>>);

fn act(what: impl FnMut(&mut World) + Send + Sync + 'static) -> Step {
    Step::Do(Box::new(what))
}

fn until(what: &'static str, seconds: f32, ready: impl FnMut(&mut World) -> bool + Send + Sync + 'static) -> Step {
    Step::Until(what, seconds, Box::new(ready))
}

fn check(world: &mut World, ok: bool, what: String) {
    println!("QA {} {what}", if ok { "ok  " } else { "FAIL" });
    if !ok {
        world.resource_mut::<Probe>().fails += 1;
    }
}

fn short(line: &str) -> String {
    line.chars().take(170).collect()
}

fn slot(world: &World) -> PathBuf {
    world.resource::<SaveSlot>().0.clone().expect("a slot")
}

/// The capture, and what must hold of every one: laid over the baseline it is itself, and the merge
/// has nothing to say against it.
fn checked_capture(world: &mut World, label: &str) -> SaveV1 {
    let began = Instant::now();
    let save = capture(world);
    let took = began.elapsed().as_secs_f64() * 1000.0;
    let baseline = world.resource::<Baseline>().0.clone();
    let (merged, warnings) = merge(&baseline, save.clone());
    let unlike = diff(&save, &merged, 1e-4);
    check(
        world,
        warnings.is_empty() && unlike.is_empty(),
        format!("{label}: captured in {took:.2} ms, merges over the baseline as it is ({} warnings, {} unlike)", warnings.len(), unlike.len()),
    );
    for line in warnings.iter().chain(&unlike).take(12) {
        println!("QA      {}", short(line));
    }
    save
}

fn stand(label: &'static str) -> Step {
    act(move |world| {
        let save = checked_capture(world, label);
        world.resource_mut::<Probe>().last = Some(save);
    })
}

/// The differences from the last capture, printed.
fn print_diff(world: &mut World, label: &str, tolerance: f32) -> Vec<String> {
    let now = checked_capture(world, label);
    let last = world.resource_mut::<Probe>().last.replace(now.clone()).expect("an earlier capture");
    let lines = diff(&last, &now, tolerance);
    println!("QA diff {label}: {} lines", lines.len());
    for line in lines.iter().take(30) {
        println!("QA      {}", short(line));
    }
    lines
}

fn button(world: &mut World, key: LocKey) -> Option<Entity> {
    let texts: Vec<Entity> = world.query::<(Entity, &Tr)>().iter(world).filter(|(_, t)| t.0.key == key).map(|(e, _)| e).collect();
    texts.into_iter().find_map(|mut at| {
        loop {
            let e = world.entity(at);
            if e.contains::<Button>() {
                return Some(at);
            }
            at = e.get::<ChildOf>()?.parent();
        }
    })
}

fn find(world: &mut World, what: What) -> Option<Entity> {
    match what {
        What::Named(name) => {
            let part = world.resource::<BukhankaRegistry>().parts_by_name.get(name).copied();
            part.or_else(|| {
                world
                    .query_filtered::<(Entity, &Name), (Without<SpawnedId>, Without<ShopDisplay>)>()
                    .iter(world)
                    .find(|(_, n)| n.as_str() == name)
                    .map(|(e, _)| e)
            })
        }
        What::Display(node) => world.query::<(Entity, &ShopDisplay)>().iter(world).find(|(_, d)| d.node == node).map(|(e, _)| e),
        What::Bought(node) => world
            .query_filtered::<(Entity, &Name), With<SpawnedId>>()
            .iter(world)
            .find(|(_, n)| n.as_str() == node)
            .map(|(e, _)| e),
        What::Terminal(name) => world.resource::<BukhankaRegistry>().connectors_by_name.get(name).copied(),
        What::Bolt(name) => world.resource::<BukhankaRegistry>().sockets_by_name.get(name).copied(),
        What::Switch => world.query_filtered::<Entity, With<GarageLightSwitch>>().iter(world).next(),
        What::Filler(kind) => {
            world.query::<(Entity, &FluidServicePoint)>().iter(world).find(|(_, p)| p.kind == kind).map(|(e, _)| e)
        }
    }
}

fn van(world: &mut World) -> GlobalTransform {
    *world.query_filtered::<&GlobalTransform, With<BukhankaRoot>>().single(world).expect("the van")
}

/// What a part is taken off with.
#[derive(SystemParam)]
struct Off<'w, 's> {
    parts: Query<'w, 's, &'static mut DetachablePart>,
    hulls: HullSources<'w, 's>,
    detached: MessageWriter<'w, PartDetached>,
}

/// Takes a part off as the mechanic does, and lays it down.
fn detach(In((part, at)): In<(Entity, Transform)>, mut commands: Commands, off: Off) {
    let Off { mut parts, hulls, mut detached } = off;
    let (name, mount, mount_tf) = {
        let p = parts.get(part).expect("a part");
        (p.name.clone(), p.mount_parent, p.mount_local_tf)
    };
    let world = DetachWorld { parts: &mut parts, detached: &mut detached };
    detach_part(&mut commands, world, &hulls, part, at, true).expect("a part with a shape");
    spawn_assembly_socket(&mut commands, part, name, mount, mount_tf);
    let_go(&mut commands, part, at);
}

fn take_off(name: &'static str, at: Vec3) -> Step {
    act(move |world| {
        let part = world.resource::<BukhankaRegistry>().parts_by_name[name];
        world.run_system_cached_with(detach, (part, Transform::from_translation(at))).expect("the part comes off");
    })
}

fn script() -> Vec<Step> {
    use Step::*;
    use What::*;
    const NUT_BOLT: &str = "Socket_Bolt_M6_AirFilter_Wingnut";
    const DRAIN_PLUG: &str = "Socket_Bolt_M10_DrainPlug";
    vec![
        until("the main menu", 120.0, |w| *w.resource::<State<AppState>>().get() == AppState::MainMenu),
        Wait(14.0),
        act(|world| {
            let b = world.resource::<Baseline>().0.clone();
            let cab = b.cab.clone().unwrap_or_default();
            let surroundings = b.world.clone().unwrap_or_default();
            let registry = world.resource::<BukhankaRegistry>();
            let (parts, sockets) = (registry.parts_count, registry.sockets_count);
            println!(
                "QA baseline: parts {}/{parts}, bolts {}/{sockets}, wires {}, items {}, tyres {}, jacks {}, hinges {}, gates {}, hooks {}",
                b.parts.len(), b.bolts.len(), b.wires.len(), b.items.len(), b.tires.len(), b.jacks.len(),
                cab.hinges.len(), surroundings.gates.len(), surroundings.hooks.len(),
            );
            check(world, b.parts.len() == parts && b.bolts.len() == sockets, "the baseline has every part and socket".into());
            let blocks = [
                b.hands.is_some(), b.fluids.is_some(), b.engine.is_some(), b.cab.is_some(),
                b.world.is_some(), b.orders.is_some(), b.player.is_some(), b.van.is_some(),
            ];
            check(world, blocks == [true; 8], format!("the baseline has every block: {blocks:?}"));
            let (_, warnings) = merge(&b, b.clone());
            check(world, warnings.is_empty(), format!("the baseline merges over itself: {warnings:?}"));
            // The menu is not a game: a save that is due must not be made.
            world.resource_mut::<Autosave>().every_s = 0.5;
            world.resource_mut::<Autosave>().ask();
        }),
        Wait(3.0),
        act(|world| {
            let path = slot(world);
            check(world, !path.exists() && !world.resource::<SaveWriter>().armed(), "nothing is written from the menu".into());
            world.resource_mut::<Autosave>().every_s = 120.0;
            let new_game = button(world, LocKey::MenuNewGame).expect("New Game");
            world.trigger(Activate { entity: new_game });
        }),
        until("the game", 20.0, |w| *w.resource::<State<AppState>>().get() == AppState::InGame),
        Wait(3.0),
        act(|world| {
            let armed = world.resource::<SaveWriter>().armed();
            check(world, armed, "New Game arms the writer".into());
        }),
        stand("born"),
        // Twice over, the world standing still.
        act(|world| world.resource_mut::<NextState<PlayState>>().set(PlayState::Overlay)),
        Wait(0.5),
        stand("paused, first"),
        Wait(2.0),
        act(|world| {
            let lines = print_diff(world, "paused, second", 0.0);
            check(world, lines.is_empty(), "two captures of a world that stands still are the same".into());
            world.resource_mut::<NextState<PlayState>>().set(PlayState::Running);
        }),
        Wait(0.5),
        stand("running, first"),
        Wait(2.0),
        act(|world| {
            print_diff(world, "running, 2 s later", TOLERANCE);
        }),
        // Gate and light.
        Reach(Named("Garage_Gate_L")), Click, Wait(2.0),
        Reach(Switch), Click, Wait(0.5),
        Changed("gate and lights", vec!["world.gates.Garage_Gate_L", "world.garage_lights"]),
        // The shop.
        Reach(Display("Item_Spare_SparkPlug")), Click, Wait(2.0),
        Changed("a plug bought", vec!["items.spawned:sparkplug:1", "orders.money_uah", "orders.bought"]),
        // A lid opened, a wrench taken and packed.
        Reach(Named("Part_Toolbox_Lid")), Click, Wait(1.0),
        Reach(Named("Tool_Wrench_13mm")), Click, Wait(0.5),
        Changed("a wrench in the hand", vec!["cab.hinges.Part_Toolbox_Lid", "hands.main", "items.Tool_Wrench_13mm.place"]),
        Reach(Named("Tool_Toolbox_Metal")), Press(KeyCode::KeyF), Wait(1.0),
        Changed("the wrench packed", vec!["items.Tool_Wrench_13mm.place~Stowed", "hands.main"]),
        // The lamp on a hook.
        Reach(Named("Tool_WorkLamp")), Click, Wait(0.5),
        Reach(Named("Workbench Lamp Hook")), Click, Wait(1.0),
        Changed("the lamp hung", vec!["items.Tool_WorkLamp.place~Hung("]),
        // A socket on the ratchet.
        Reach(Named("Tool_Ratchet_Handle")), Click, Wait(0.5),
        Reach(Named("Tool_Socket_13mm")), Click, Wait(1.0),
        Changed("a socket on the ratchet", vec!["items.Tool_Socket_13mm.place~Ratchet("]),
        Press(KeyCode::KeyQ), Wait(1.5),
        // The backpack on.
        Reach(Named("Item_Backpack_Canvas")), Press(KeyCode::KeyB), Wait(1.0),
        Changed("the backpack worn", vec!["hands.worn", "items.Item_Backpack_Canvas.place"]),
        // The engine cover off, a wing nut slackened and drawn.
        take_off("Part_Body_EngineDoghouse", Vec3::new(-3.6, 0.6, -1.0)),
        Wait(2.0),
        Changed("the engine cover off", vec!["parts.Part_Body_EngineDoghouse.installed", "parts.Part_Body_EngineDoghouse.place"]),
        Reach(Named("Tool_Wrench_10mm")), Click, Wait(0.5),
        Reach(Bolt(NUT_BOLT)), ShiftClick, Wait(0.6), ShiftClick, Wait(0.6),
        Changed("a nut slackened", vec!["bolts.Socket_Bolt_M6_AirFilter_Wingnut.tightness"]),
        Press(KeyCode::KeyQ), Wait(1.5),
        // A wing nut has no thread to be drawn out by: the drain plug has.
        Reach(Named("Tool_Wrench_17mm")), Click, Wait(0.5),
        Reach(Bolt(DRAIN_PLUG)),
        ShiftClick, Wait(0.6), ShiftClick, Wait(0.6), ShiftClick, Wait(0.6), ShiftClick, Wait(0.6), ShiftClick, Wait(0.8),
        Changed("a bolt drawn", vec!["bolts.Socket_Bolt_M10_DrainPlug.occupied", "loose_fasteners.bolt:000", "fluids.oil_l"]),
        Press(KeyCode::KeyQ), Wait(1.0), Press(KeyCode::KeyQ), Wait(1.5),
        // A wire off, and the funnel into the oil filler.
        Reach(Terminal("Conn_SparkPlug_1")), Click, Wait(1.0),
        Changed("a lead pulled", vec!["wires.Wire_HV_Spark_1"]),
        Press(KeyCode::KeyQ), Wait(0.5),
        Reach(Named("Item_Funnel")), Click, Wait(0.5),
        Reach(Filler(ServicePointKind::OilFiller)), Click, Wait(1.0),
        Changed("the funnel in the filler", vec!["items.Item_Funnel.place~Filler("]),
        // A part off and in the hand.
        take_off("Part_Wheel_Rim_RR", Vec3::new(3.0, 0.8, -1.3)),
        Wait(2.0),
        Changed("a wheel off", vec!["parts.Part_Wheel_Rim_RR.installed"]),
        // Chains on the wheel that lies loose.
        Reach(Display("Item_Spare_Chains")), Click, Wait(2.0),
        Reach(Bought("Item_Spare_Chains")), Click, Wait(0.5),
        Reach(Named("Part_Wheel_Rim_RR")), Click, Wait(1.0),
        Changed("chains on a wheel", vec!["items.spawned:chains:2~Chains(", "orders.money_uah"]),
        // A jack under the van, and pumped.
        Reach(Named("Tool_BottleJack")), Click, Wait(0.5),
        Look(Vec3::new(-2.2, 0.45, -1.2), Vec3::new(-0.62, 0.0, -1.2)), Wait(0.5), Click, Wait(1.0),
        // `G` works the jack nearest the eye, one only lying there too: come close to the one stood.
        Look(Vec3::new(-1.3, 0.45, -0.75), Vec3::new(-0.83, 0.1, -1.18)),
        Press(KeyCode::KeyG), Wait(1.0), Press(KeyCode::KeyG), Wait(1.0), Press(KeyCode::KeyG), Wait(2.0),
        Changed("a corner jacked", vec!["jacks.Tool_BottleJack.height", "jacks.Tool_BottleJack.saddle", "items.Tool_BottleJack.place~Stood(", "van."]),
        // Oil on the floor, a flat tyre, rain.
        act(|world| {
            world
                .run_system_cached(|mut commands: Commands, assets: Option<Res<FluidAssets>>| {
                    spawn_pour_stream(&mut commands, assets.as_ref(), FluidKind::MotorOil, Vec3::new(2.6, 0.9, 1.5), Vec3::X, 0.4);
                })
                .expect("oil is poured");
            let rim = world.resource::<BukhankaRegistry>().parts_by_name["Part_Wheel_Rim_FR"];
            let mut tyre = world.get_mut::<TireState>(rim).expect("a tyre");
            (tyre.punctured, tyre.leak_rate_bar_s) = (true, 0.26);
            apply_weather_preset(&mut world.resource_mut::<AtmosControlState>(), WeatherPreset::Rain);
        }),
        Wait(3.0),
        Changed("oil, a puncture, rain", vec!["puddles.puddle:00", "tires.Part_Wheel_Rim_FR.punctured", "tires.Part_Wheel_Rim_FR.pressure_bar", "world.weather"]),
        // A can into the cargo bay, where the game locks it down.
        act(|world| {
            let at = van(world).transform_point(Vec3::new(0.35, 1.05, -1.1));
            let can = find(world, Named("Item_Jerrycan_20L")).expect("a jerrycan");
            world.entity_mut(can).insert((
                Transform::from_translation(at),
                Position(at),
                Rotation(Quat::IDENTITY),
                LinearVelocity::ZERO,
                AngularVelocity::ZERO,
            ));
        }),
        Wait(4.0),
        Changed("cargo", vec!["items.Item_Jerrycan_20L.place~Cargo("]),
        // Into the cab, the switches, and out: the game is to be saved.
        Reach(Named("Part_Body_Seat_Driver")), Click, Wait(1.0),
        Press(KeyCode::KeyL), Wait(0.3), Press(KeyCode::Space), Wait(0.3), Press(KeyCode::KeyT), Wait(0.5),
        Changed("in the cab", vec!["player.in_cab", "engine.headlights_on", "engine.handbrake", "engine.drive_mode"]),
        act(|world| {
            let path = slot(world);
            check(world, !path.exists(), "no save yet: not two minutes, and not out of the cab".into());
        }),
        Press(KeyCode::KeyF), Wait(1.5),
        act(|world| {
            let now = checked_capture(world, "out of the cab");
            let path = slot(world);
            match read(&path) {
                Ok(loaded) => {
                    let lines = diff(&loaded.save, &now, 0.05);
                    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                    let out_of_the_cab = loaded.save.player.as_ref().is_some_and(|p| !p.in_cab);
                    check(world, out_of_the_cab, format!("leaving the cab saved the game, {size} bytes, the player on foot"));
                    println!("QA diff the slot against the world 1.5 s later: {} lines", lines.len());
                    for line in lines.iter().take(12) {
                        println!("QA      {}", short(line));
                    }
                    check(
                        world,
                        loaded.save.player.as_ref().zip(now.player.as_ref()).is_some_and(|(a, b)| {
                            Vec3::from_array(a.pos).distance(Vec3::from_array(b.pos)) < 0.3
                        }),
                        "the player was saved beside the van, not inside it".into(),
                    );
                }
                Err(error) => check(world, false, format!("leaving the cab saved the game: {error:?}")),
            }
            world.resource_mut::<Probe>().last = Some(now);
        }),
        // The van moved, as far as it takes to be seen.
        act(|world| {
            let root = world.resource::<BukhankaRegistry>().root.expect("the van");
            let at = Vec3::new(0.0, terrain_height_at(0.0, 0.6) + 0.05, 0.6);
            world.entity_mut(root).insert((
                Transform::from_translation(at),
                Position(at),
                Rotation(Quat::IDENTITY),
                LinearVelocity::ZERO,
                AngularVelocity::ZERO,
            ));
        }),
        Wait(2.0),
        Changed("the van moved", vec!["van.pos"]),
        // On time.
        act(|world| {
            world.resource_mut::<HandsState>().toast = None;
            let path = slot(world);
            let _ = std::fs::remove_file(&path);
            world.resource_mut::<Autosave>().every_s = 2.0;
        }),
        Wait(3.0),
        act(|world| {
            let path = slot(world);
            check(world, path.exists(), "a save on time".into());
            world.resource_mut::<Autosave>().every_s = 120.0;
        }),
        act(|world| {
            let out = world.resource::<Probe>().out.clone();
            world.commands().spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{out}/at_the_end.png")));
        }),
        Wait(1.0),
        // And on quitting, under the overlay as from its Quit button.
        act(|world| world.resource_mut::<NextState<PlayState>>().set(PlayState::Overlay)),
        Wait(0.5),
        act(|world| {
            // Only the quit save can put this in the file.
            world.resource_mut::<my_golf_4_car::bukhanka::orders::OrdersState>().money_uah = 4321;
            let save = checked_capture(world, "at quitting");
            *world.resource::<AtExit>().0.lock().unwrap() = Some(save);
            let fails = world.resource::<Probe>().fails;
            println!("QA script done, {fails} failures so far");
            world.write_message(AppExit::Success);
        }),
        // Nothing is to run after the quit.
        Wait(30.0),
    ]
}

fn probe(world: &mut World) {
    world.resource_scope(|world, mut probe: Mut<Probe>| {
        let now = world.resource::<Time<Real>>().elapsed_secs();
        let since = *probe.since.get_or_insert(now);
        let waited = now - since;
        let Some(step) = probe.script.pop_front() else { return };
        let done = match step {
            Step::Wait(s) => (waited >= s).then_some(()).ok_or(Step::Wait(s)),
            Step::Do(mut what) => {
                // The action may use the probe itself.
                in_probe(world, &mut probe, |world| what(world));
                Ok(())
            }
            Step::Until(what, seconds, mut ready) => {
                if ready(world) {
                    Ok(())
                } else if waited > seconds {
                    println!("QA FAIL never {what}");
                    probe.fails += 1;
                    Ok(())
                } else {
                    Err(Step::Until(what, seconds, ready))
                }
            }
            Step::Reach(what) => reach(world, &mut probe, what, waited).then_some(()).ok_or(Step::Reach(what)),
            Step::Look(eye, at) => {
                let van = van(world);
                probe.view = Some((van.transform_point(eye), van.transform_point(at)));
                (waited >= 0.5).then_some(()).ok_or(Step::Look(eye, at))
            }
            Step::Click => {
                probe.click = true;
                Ok(())
            }
            Step::ShiftClick => {
                probe.click = true;
                probe.press.push(KeyCode::ShiftLeft);
                Ok(())
            }
            Step::Press(key) => {
                probe.press.push(key);
                Ok(())
            }
            Step::Changed(label, expected) => {
                in_probe(world, &mut probe, |world| {
                    let lines = print_diff(world, label, TOLERANCE);
                    // "path~text": a line about the path that also says the text.
                    let found = |wanted: &str| {
                        let (path, text) = wanted.split_once('~').unwrap_or((wanted, ""));
                        lines.iter().any(|l| l.starts_with(path) && l.contains(text))
                    };
                    for wanted in &expected {
                        check(world, found(wanted), format!("{label}: {wanted} is in the difference"));
                    }
                    if !expected.iter().all(|w| found(w)) {
                        let hands = world.resource::<HandsState>();
                        let toast = hands.toast.as_ref().map(|t| format!("{t:?}"));
                        let held = hands.main_hand.and_then(|e| world.get::<Name>(e)).map(Name::to_string);
                        println!("QA      the game said {toast:?}; in the hand: {held:?}");
                    }
                });
                Ok(())
            }
        };
        match done {
            Ok(()) => probe.since = None,
            Err(step) => probe.script.push_front(step),
        }
    });
}

/// Runs an action with the probe back in the world, so that it may count failures.
fn in_probe(world: &mut World, probe: &mut Probe, what: impl FnOnce(&mut World)) {
    world.insert_resource(std::mem::take(probe));
    what(world);
    *probe = world.remove_resource::<Probe>().expect("the probe");
}

/// True once the crosshair is on the thing, or there is no eye place left to try.
fn reach(world: &mut World, probe: &mut Probe, what: What, waited: f32) -> bool {
    let Some(entity) = find(world, what) else {
        println!("QA FAIL reach {what:?}: there is no such thing");
        probe.fails += 1;
        return true;
    };
    let at = world.get::<GlobalTransform>(entity).map_or(Vec3::ZERO, GlobalTransform::translation);
    let van = van(world);
    let in_van = (at - van.translation()).xz().length() < 2.6;
    let eyes: Vec<Vec3> = if in_van {
        IN_VAN.iter().map(|&e| van.transform_point(e)).chain(AROUND.iter().map(|&o| at + o)).collect()
    } else {
        AROUND.iter().map(|&o| at + o).collect()
    };
    probe.view = Some((eyes[probe.trying.min(eyes.len() - 1)], at));
    // A few frames for the view to take and the ray to be cast.
    if waited < 0.3 {
        return false;
    }
    let target = world.resource::<InteractionTarget>();
    let hit = target.entity == Some(entity);
    if !hit && probe.trying + 1 < eyes.len() {
        probe.trying += 1;
        probe.since = None;
        return false;
    }
    if !hit {
        // Some things answer through another: a lid for its box, a tyre for its rim.
        let kind = world.resource::<InteractionTarget>().kind;
        let instead = target_name(world);
        println!("QA reach {what:?}: NO, the crosshair has {instead} ({kind:?})");
        probe.view = Some((eyes[0], at));
    }
    probe.trying = 0;
    true
}

fn target_name(world: &World) -> String {
    let target = world.resource::<InteractionTarget>();
    let name = target.entity.and_then(|e| world.get::<Name>(e)).map_or("nothing".to_owned(), |n| n.to_string());
    if target.kind == InteractKind::None { "nothing".to_owned() } else { name }
}

/// Written last, after the player's own camera system: the local pose is what physics propagates
/// before the next `Update` and the crosshair reads; the global one is what is drawn this frame.
fn hold_view(
    probe: Res<Probe>,
    mut cam: Query<(&mut Transform, &mut GlobalTransform, Option<&ChildOf>), With<PlayerCamera>>,
    parents: Query<&GlobalTransform, Without<PlayerCamera>>,
) {
    let (Some((eye, look)), Ok((mut local, mut global, parent))) = (probe.view, cam.single_mut()) else {
        return;
    };
    let dir = (look - eye).normalize_or(Vec3::NEG_Z);
    let up = if dir.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
    let view = GlobalTransform::from(Transform::from_translation(eye).looking_at(look, up));
    let parent = parent.and_then(|p| parents.get(p.parent()).ok()).copied().unwrap_or_default();
    *local = view.reparented_to(&parent);
    *global = view;
}

/// What comes from the desk is thrown away, so that whoever sits at it cannot press anything.
fn nothing_from_the_desk(
    mut keys: ResMut<Messages<KeyboardInput>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut motion: ResMut<Messages<MouseMotion>>,
    mut moved: ResMut<Messages<CursorMoved>>,
    mut lost: ResMut<Messages<KeyboardFocusLost>>,
    mut focus: ResMut<Messages<WindowFocused>>,
) {
    keys.clear();
    buttons.clear();
    motion.clear();
    moved.clear();
    lost.clear();
    focus.clear();
}

/// The game hears only what the probe presses.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<LookCaptureState>,
    mut probe: ResMut<Probe>,
    state: Res<State<AppState>>,
    playing: Option<Res<State<PlayState>>>,
) {
    keys.reset_all();
    mouse.reset_all();
    if *state.get() != AppState::InGame || playing.is_none_or(|p| *p.get() != PlayState::Running) {
        return;
    }
    capture.captured = true;
    for key in std::mem::take(&mut probe.press) {
        keys.press(key);
    }
    if std::mem::take(&mut probe.click) {
        mouse.press(MouseButton::Left);
    }
}

/// The slot and every file the game keeps beside it.
fn beside(slot: &Path) -> Vec<PathBuf> {
    let Some(dir) = slot.parent() else { return Vec::new() };
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("slot.ron"))).collect()
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    let xdg = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap_or_default());
    let slot = SaveSlot::default();
    let path = slot.0.clone().filter(|p| xdg.is_absolute() && p.starts_with(&xdg));
    let path = path.expect("set XDG_DATA_HOME to an absolute folder of the probe's own");
    for old in beside(&path) {
        let _ = std::fs::remove_file(old);
    }
    let at_exit = AtExit::default();
    let exit = App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(slot)
        .insert_resource(at_exit.clone())
        .insert_resource(Probe { script: script().into(), out, ..default() })
        // A window that is hidden gets no frame callbacks: do not wait for them.
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
            }
        })
        .add_systems(First, nothing_from_the_desk.after(MessageUpdateSystems).before(PickingSystems::Input))
        .add_systems(PreUpdate, keys.after(InputSystems))
        .add_systems(Update, probe)
        // Twice: before culling, so the picture has what this eye sees, and last, for the crosshair.
        .add_systems(PostUpdate, hold_view.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .add_systems(Last, hold_view)
        .run();

    // The program has ended: what did the quit save leave?
    let captured = at_exit.0.lock().unwrap().take();
    match (captured, read(&path)) {
        (Some(captured), Ok(loaded)) => {
            let lines = diff(&captured, &loaded.save, TOLERANCE);
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let quit = loaded.save.orders.as_ref().is_some_and(|o| o.money_uah == 4321);
            println!("QA {} the quit save is in the slot, {size} bytes", if quit { "ok  " } else { "FAIL" });
            println!("QA diff the capture at quitting against the file: {} lines", lines.len());
            for line in lines.iter().take(12) {
                println!("QA      {}", short(line));
            }
        }
        (captured, loaded) => println!("QA FAIL nothing to compare: {} {:?}", captured.is_some(), loaded.err()),
    }
    println!("QA exit {exit:?}");
}
