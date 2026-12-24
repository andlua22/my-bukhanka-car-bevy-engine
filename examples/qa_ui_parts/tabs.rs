//! The overlay part of `qa_ui`: opens the tabs by key, pad and pointer, looks at them on a sound van
//! and on a sorry one, and checks that nothing in them runs off the panel.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::ui_widgets::ScrollArea;
use bevy::window::{CursorMoved, WindowEvent};
use my_golf_4_car::bukhanka::assets::{BoltSocket, BukhankaRegistry, DetachablePart, WheelCorner};
use my_golf_4_car::bukhanka::flexible_wiring::{CableEnd, Harness, HeldEnd};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::fluids::VehicleFluids;
use my_golf_4_car::bukhanka::gearbox_sim::PartCondition;
use my_golf_4_car::bukhanka::i18n::{Lang, LocKey};
use my_golf_4_car::bukhanka::inventory::{HandsState, PhysicalItem, StorageContainer};
use my_golf_4_car::bukhanka::player::FirstPersonPlayer;
use my_golf_4_car::bukhanka::state::PlayState;
use my_golf_4_car::bukhanka::storage::stow;
use my_golf_4_car::bukhanka::tire_physics::TireState;
use my_golf_4_car::bukhanka::ui::overlay::{Page, Tab};
use my_golf_4_car::bukhanka::ui::tabs::map::SeenHazards;

use super::hud::{Thing, aim, find, teleport};
use super::{Log, Step, act, check, click, connect_a_pad, expect_focus, key, pad, pictures, resize, shot, speak};

pub fn expect_tab(want: Option<Tab>, how: &'static str) -> Step {
    act(move |world| {
        let play = world.get_resource::<State<PlayState>>().map(|s| *s.get());
        let pages: Vec<Tab> = world.query::<&Page>().iter(world).map(|p| p.0).collect();
        let paused = world.resource::<Time<Virtual>>().is_paused();
        let good = match want {
            Some(tab) => play == Some(PlayState::Overlay) && pages == [tab] && paused,
            None => play == Some(PlayState::Running) && pages.is_empty() && !paused,
        };
        check(world, good, format!("{how}: wanted {want:?}, got {play:?} {pages:?}, paused {paused}"));
    })
}

/// Every node of the page is inside the room under the tab buttons. What the map and the fault list
/// hold is cut or scrolled by them, so it is not looked into.
fn fits(what: &'static str) -> Step {
    act(move |world| {
        let Some(page) = world.query_filtered::<Entity, With<Page>>().iter(world).next() else {
            check(world, false, format!("{what}: there is a page"));
            return;
        };
        let rect = |world: &World, e: Entity| {
            let (node, at) = (world.get::<ComputedNode>(e)?, world.get::<UiGlobalTransform>(e)?);
            Some(Rect::from_center_size(at.translation, node.size()))
        };
        let Some(room) = world.get::<ChildOf>(page).and_then(|p| rect(world, p.parent())) else { return };
        let room = room.inflate(1.0);
        let mut stack = vec![page];
        let (mut seen, mut out) = (0, Vec::new());
        while let Some(at) = stack.pop() {
            let entity = world.entity(at);
            let name = entity.get::<Name>().map(Name::as_str);
            if let Some(r) = rect(world, at).filter(|r| !r.is_empty()) {
                seen += 1;
                if !(room.contains(r.min) && room.contains(r.max)) {
                    out.push(format!("{:?} {:?} {:?}", entity.get::<Text>().map(|t| t.0.clone()), r.min, r.max));
                }
            }
            if name != Some("Map") && !entity.contains::<ScrollArea>() {
                stack.extend(entity.get::<Children>().into_iter().flat_map(|c| c.iter()));
            }
        }
        out.truncate(4);
        check(world, out.is_empty(), format!("{what}: {seen} nodes fit in {room:?}: {out:?}"));
        let wide = too_wide(world, page);
        check(world, wide.is_empty(), format!("{what}: every text is within the width of what holds it: {wide:?}"));
    })
}

/// The texts under `page` that run past the left or right edge of any node that holds them.
fn too_wide(world: &mut World, page: Entity) -> Vec<String> {
    let texts: Vec<Entity> = world.query_filtered::<Entity, With<Text>>().iter(world).collect();
    let span = |world: &World, e: Entity| {
        let (node, at) = (world.get::<ComputedNode>(e)?, world.get::<UiGlobalTransform>(e)?);
        Some((at.translation.x - node.size().x / 2.0, at.translation.x + node.size().x / 2.0))
    };
    let mut wide = Vec::new();
    'texts: for text in texts {
        let Some((left, right)) = span(world, text).filter(|(l, r)| r > l) else { continue };
        let (mut at, mut past) = (text, None);
        while let Some(parent) = world.get::<ChildOf>(at).map(ChildOf::parent) {
            // The map cuts its own marks.
            if world.get::<Name>(parent).is_some_and(|n| n.as_str() == "Map") {
                continue 'texts;
            }
            if let Some((l, r)) = span(world, parent).filter(|(l, r)| r > l)
                && (left < l - 1.5 || right > r + 1.5)
            {
                past = Some((l, r));
            }
            if parent == page {
                if let Some(past) = past {
                    let words = world.get::<Text>(text).map(|t| t.0.clone()).unwrap_or_default();
                    wide.push(format!("{words:?} {left:.0}..{right:.0} past {past:?}"));
                }
                continue 'texts;
            }
            at = parent;
        }
    }
    wide.truncate(4);
    wide
}

fn expect_scrolled(ok: fn(f32) -> bool, what: &'static str) -> Step {
    act(move |world| {
        let at = world.query_filtered::<&ScrollPosition, With<ScrollArea>>().iter(world).next().map(|p| p.y);
        check(world, at.is_some_and(ok), format!("{what} ({at:?})"));
    })
}

/// Puts the pointer on the list and turns the wheel by so many lines.
fn wheel_over_the_list(lines: f32) -> Vec<Step> {
    vec![
        act(|world| {
            let window = super::window_of(world);
            let scale = world.get::<Window>(window).map_or(1.0, Window::scale_factor);
            let mut list = world.query_filtered::<&UiGlobalTransform, With<ScrollArea>>();
            let Some(at) = list.iter(world).next().map(|t| t.translation / scale) else { return };
            let to = CursorMoved { window, position: at, delta: None };
            world.resource_mut::<super::Sent>().pointer.push(WindowEvent::CursorMoved(to));
        }),
        Step::Frames(4),
        act(move |world| {
            let window = super::window_of(world);
            let turn = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: lines, window, phase: TouchPhase::Moved };
            world.resource_mut::<super::Sent>().pointer.push(WindowEvent::MouseWheel(turn));
        }),
        Step::Frames(4),
    ]
}

/// How much of the fault list is below its window.
fn read_scroll() -> Step {
    act(|world| {
        let mut lists = world.query_filtered::<&ComputedNode, With<ScrollArea>>();
        for node in lists.iter(world) {
            println!("QA fault list: {:.0} of {:.0} px shown", node.size().y, node.content_size().y);
        }
    })
}

/// Pictures of the tab on screen, and the fit of it at 1280x720 in both languages.
fn look(name: &'static str) -> Vec<Step> {
    let mut steps = vec![resize(1280, 720), speak(Lang::En), Step::Seconds(0.5), fits(name)];
    steps.extend([speak(Lang::Uk), Step::Seconds(0.5), fits(name)]);
    steps.extend(pictures(name));
    steps
}

fn item(world: &mut World, label: &str) -> Option<Entity> {
    find(world, Thing::Item(Box::leak(label.to_owned().into_boxed_str())))
}

/// Three spanners and a screwdriver go into the worn pack.
fn fill_the_pack(world: &mut World) {
    let Some(bag) = world.resource::<HandsState>().worn_backpack else {
        check(world, false, "a pack is worn");
        return;
    };
    let Some(slots) = world.get::<StorageContainer>(bag).map(|b| b.slots.clone()) else { return };
    let mut slot = 0;
    for label in ["Wrench 10mm", "Wrench 17mm", "Wrench 19mm", "Screwdriver", "Socket 13mm"] {
        let Some(thing) = item(world, label) else { continue };
        stow(&mut world.commands(), thing, bag, slot, slots[slot]);
        world.flush();
        if let Some(mut pack) = world.get_mut::<StorageContainer>(bag) {
            pack.stored_items.push(thing);
        }
        if let Some(mut packed) = world.get_mut::<PhysicalItem>(thing) {
            packed.stowed_in = Some(bag);
        }
        // Not side by side, to show the slots are the pack's own.
        slot += 2;
    }
    check(world, slot >= 6, format!("things went into the pack ({})", slot / 2));
}

/// Things go wrong all over the van.
fn break_the_van(world: &mut World) {
    let part = |world: &World, name: &str| world.resource::<BukhankaRegistry>().parts_by_name.get(name).copied();
    for (rim, punctured, bar, wear) in [("Part_Wheel_Rim_FL", true, 0.4, 0.2), ("Part_Wheel_Rim_RR", false, 1.5, 0.86)] {
        if let Some(mut tyre) = part(world, rim).and_then(|e| world.get_mut::<TireState>(e)) {
            (tyre.punctured, tyre.pressure_bar, tyre.tread_wear) = (punctured, bar, wear);
        }
    }
    {
        let mut fluids = world.resource_mut::<VehicleFluids>();
        (fluids.oil_liters, fluids.coolant_liters) = (2.1, 6.4);
    }
    if let Some(mut shock) = part(world, "Part_Susp_Shock_RL").and_then(|e| world.get_mut::<DetachablePart>(e)) {
        shock.installed = false;
    }
    if let Some(mut synchro) = part(world, "Part_Drive_Synchro_3_4").and_then(|e| world.get_mut::<PartCondition>(e)) {
        synchro.condition = 0.25;
    }
    let (mut pan, mut lugs) = (0, 0);
    // Enough to overfill the list of faults.
    for name in ["Part_Susp_LeafSpring_FR", "Part_Susp_Shock_FL", "Part_Fuel_Tank_Left"] {
        if let Some(mut gone) = part(world, name).and_then(|e| world.get_mut::<DetachablePart>(e)) {
            gone.installed = false;
        }
    }
    for mut bolt in world.query::<&mut BoltSocket>().iter_mut(world) {
        if bolt.name.contains("OilPan") && pan < 2 {
            (bolt.tightness, pan) = (0.25, pan + 1);
        }
        if bolt.is_wheel_lug == Some(WheelCorner::RearLeft) && lugs < 2 {
            (bolt.tightness, lugs) = (0.0, lugs + 1);
        }
    }
    let mut harness = world.resource_mut::<Harness>();
    // The battery's positive cable, which leaves the van with no voltage to read.
    let positive = (0..14)
        .flat_map(|cable| [CableEnd::A, CableEnd::B].map(|end| HeldEnd { cable, end }))
        .find(|at| harness.at(at.cable, at.end) == Some("Conn_Battery_Pos"));
    let cut = positive.is_some_and(|at| harness.pull(at).is_ok());
    let pulled = (0..14).filter(|&cable| harness.pull(HeldEnd { cable, end: CableEnd::B }).is_ok()).take(2).count();
    println!("QA broke: {pan} pan bolts, {lugs} lug nuts, {pulled} wires, battery cable {cut}");
}

fn said(key: LocKey) -> Step {
    act(move |world| {
        let there = world.query::<&my_golf_4_car::bukhanka::ui::theme::Tr>().iter(world).any(|tr| tr.0.key == key);
        check(world, there, format!("the tab says {key:?}"));
    })
}

/// `fresh` is a game nothing has been done to yet: only there is the van known to be sound and the
/// back bare.
pub fn script(fresh: bool) -> Vec<Step> {
    use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter, Escape, Tab as TabKey};
    let mut s = vec![resize(1280, 720), speak(Lang::Uk), Step::Seconds(1.0)];
    s.push(act(|world| teleport(world, Vec2::new(-2.2, 2.6))));
    s.extend([Step::Seconds(1.0), expect_tab(None, "before")]);

    // Keys: Tab where it was left, Esc at the settings, either shuts.
    s.push(act(|world| *world.resource_mut::<Tab>() = Tab::Diagnostics));
    s.extend(key(TabKey));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Diagnostics), "Tab opens")]);
    s.push(expect_focus(LocKey::TabDiagnostics));
    if fresh {
        s.push(said(LocKey::DiagNoFaults));
    }
    s.push(read_scroll());
    s.extend(look("tab_diag_sound"));
    s.extend(key(ArrowRight));
    s.push(expect_focus(LocKey::TabBackpack));
    s.extend(key(Enter));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Backpack), "Enter on a tab button")]);
    if fresh {
        s.push(said(LocKey::PackNone));
    }
    s.extend(look("tab_pack_bare"));
    s.extend(key(ArrowRight));
    s.extend(key(Enter));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Map), "the map"), expect_focus(LocKey::TabMap)]);
    // Nothing below takes the focus on a tab with no widgets.
    s.extend(key(ArrowDown));
    s.push(expect_focus(LocKey::TabMap));
    s.extend(look("tab_map_start"));
    s.extend(key(TabKey));
    s.extend([Step::Frames(4), expect_tab(None, "Tab shuts")]);
    s.extend(key(TabKey));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Map), "Tab opens the last tab")]);
    s.extend(key(Escape));
    s.extend([Step::Frames(4), expect_tab(None, "Esc shuts")]);
    s.extend(key(Escape));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Settings), "Esc opens the settings")]);
    s.push(expect_focus(LocKey::MenuSettings));
    s.extend(look("tab_settings"));
    s.extend(key(ArrowLeft));
    s.push(expect_focus(LocKey::TabManual));
    s.extend(key(Enter));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Manual), "the manual")]);
    s.extend(look("tab_manual"));
    for (w, h, name) in [(1280, 800, "tab_manual_16x10"), (1024, 768, "tab_manual_4x3")] {
        s.extend([resize(w, h), Step::Seconds(0.8), fits(name)]);
        s.extend(shot(name.to_owned()));
    }
    s.extend([resize(1280, 720), Step::Seconds(0.8)]);
    s.push(read_scroll());
    // Nothing on the page takes the focus: up and down from the tab button turn the pages.
    for _ in 0..30 {
        s.extend(key(ArrowDown));
    }
    s.push(expect_focus(LocKey::TabManual));
    s.push(expect_scrolled(|at| at > 1.0, "down scrolls the manual"));
    s.extend(shot("tab_manual_end_uk".to_owned()));
    s.extend([speak(Lang::En), Step::Seconds(0.5)]);
    s.extend(shot("tab_manual_end_en".to_owned()));
    s.extend([speak(Lang::Uk), Step::Seconds(0.5)]);
    s.extend(key(Escape));
    s.extend([Step::Frames(4), expect_tab(None, "Esc shuts")]);

    // A pad.
    s.extend(connect_a_pad());
    s.extend(pad(GamepadButton::Start));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Manual), "Start opens")]);
    s.extend(pad(GamepadButton::DPadLeft));
    s.extend(pad(GamepadButton::South));
    s.extend([Step::Frames(4), expect_tab(Some(Tab::Map), "the pad turns a tab")]);
    s.extend(pad(GamepadButton::East));
    s.extend([Step::Frames(4), expect_tab(None, "the right button shuts")]);
    s.extend(pad(GamepadButton::East));
    s.extend([Step::Frames(4), expect_tab(None, "and opens nothing")]);
    s.extend(pad(GamepadButton::Start));
    s.extend(pad(GamepadButton::Start));
    s.extend([Step::Frames(4), expect_tab(None, "Start shuts")]);
    s.push(act(|world| {
        // The next part of the probe connects its own.
        let pad = world.resource_mut::<Log>().pad.take();
        if let Some(pad) = pad {
            world.despawn(pad);
        }
    }));

    // The pointer, on every tab button.
    s.extend(key(TabKey));
    s.push(Step::Frames(4));
    for (button, tab) in [
        (LocKey::TabDiagnostics, Tab::Diagnostics),
        (LocKey::TabBackpack, Tab::Backpack),
        (LocKey::TabMap, Tab::Map),
        (LocKey::TabManual, Tab::Manual),
        (LocKey::MenuSettings, Tab::Settings),
        (LocKey::TabDiagnostics, Tab::Diagnostics),
    ] {
        // The title of a page says what its tab button says: the button is the one found first.
        s.extend(click(button, true));
        s.extend([Step::Frames(4), expect_tab(Some(tab), "a click on a tab button")]);
    }
    s.extend(key(TabKey));
    s.push(Step::Frames(4));

    // The pack on the back, with things in it, and a spanner in the hand.
    s.extend(aim(Thing::Item("Backpack"), Vec2::X, 1.0, Vec3::ZERO));
    s.extend(put_the_pack_on());
    s.push(act(fill_the_pack));
    s.extend(aim(Thing::Item("Wrench 13mm"), Vec2::X, 0.9, Vec3::ZERO));
    s.extend(key(KeyCode::KeyE));
    s.push(Step::Seconds(0.6));

    // Out on the road, past two hazards, and then things go wrong.
    for spot in [Vec2::new(2.0, 17.0), Vec2::new(-1.0, 27.0)] {
        s.extend([act(move |world| teleport(world, spot)), Step::Seconds(1.2)]);
    }
    s.push(act(|world| {
        let seen = world.resource::<SeenHazards>().0.iter().filter(|s| **s).count();
        check(world, seen >= 2, format!("hazards walked past are remembered ({seen})"));
        teleport(world, Vec2::new(12.0, 30.0));
        if let Ok(mut player) = world.query::<&mut FirstPersonPlayer>().single_mut(world) {
            (player.yaw, player.pitch) = (-std::f32::consts::FRAC_PI_2, 0.0);
        }
    }));
    s.extend([Step::Seconds(1.0), act(break_the_van), Step::Seconds(1.0)]);

    s.extend(key(TabKey));
    s.push(Step::Frames(4));
    s.extend(click(LocKey::TabDiagnostics, true));
    s.push(Step::Frames(4));
    for fault in [
        LocKey::DiagFaultPuncture,
        LocKey::DiagFaultOilLeak,
        LocKey::DiagFaultLowOil,
        LocKey::DiagFaultWires,
        LocKey::DiagFaultMissing,
        LocKey::DiagFaultLugs,
        LocKey::DiagFaultBald,
        LocKey::DiagNotConnected,
    ] {
        s.push(said(fault));
    }
    s.push(act(|world| {
        let flat = world.query::<&my_golf_4_car::bukhanka::ui::theme::Tr>().iter(world).any(|tr| tr.0.key == LocKey::DiagFaultFlat);
        let volts = world.resource::<EngineSimState>().battery_volts;
        check(world, !flat && volts < 10.2, format!("a cable off is not a flat battery ({volts:.1} V, said flat: {flat})"));
    }));
    s.push(read_scroll());
    s.extend(look("tab_diag_broken"));
    // Windows narrower than 16:9, for the eye: the design asks for the fit at 1280x720 only.
    for (w, h, name) in [(1280, 800, "tab_diag_16x10"), (1024, 768, "tab_diag_4x3")] {
        s.extend([resize(w, h), Step::Seconds(0.8)]);
        s.extend(shot(name.to_owned()));
    }
    s.extend([resize(1280, 720), Step::Seconds(0.8)]);
    // The list scrolls by down and up from the tab buttons, and by the wheel over it.
    s.extend(key(ArrowDown));
    s.extend(key(ArrowDown));
    s.push(expect_scrolled(|at| at > 1.0, "down scrolls the faults"));
    s.extend(shot("tab_diag_scrolled".to_owned()));
    s.extend(key(ArrowUp));
    s.extend(key(ArrowUp));
    s.push(expect_scrolled(|at| at == 0.0, "up scrolls them back"));
    s.extend(wheel_over_the_list(-3.0));
    s.push(expect_scrolled(|at| at > 1.0, "the wheel scrolls the faults"));
    s.extend(click(LocKey::TabBackpack, true));
    s.push(Step::Frames(4));
    s.push(said(LocKey::PackWeight));
    s.extend(look("tab_pack_full"));
    s.extend(click(LocKey::TabMap, true));
    s.push(Step::Frames(4));
    s.extend(look("tab_map_road"));
    s.extend(key(TabKey));
    s.extend([Step::Frames(4), expect_tab(None, "shut at the end")]);
    s
}

/// B wears the pack that is aimed at, unless it is worn already.
fn put_the_pack_on() -> Vec<Step> {
    let mut steps = Vec::new();
    steps.push(act(|world| {
        let worn = world.resource::<HandsState>().worn_backpack.is_some();
        world.insert_resource(PackWasOn(worn));
    }));
    steps.push(Step::Frames(1));
    for down in [true, false] {
        steps.push(act(move |world| {
            if world.resource::<PackWasOn>().0 {
                return;
            }
            super::send_key(world, KeyCode::KeyB, down);
        }));
        steps.push(Step::Frames(3));
    }
    steps.extend([Step::Seconds(0.8), resize(1280, 720)]);
    steps
}

#[derive(Resource)]
struct PackWasOn(bool);
