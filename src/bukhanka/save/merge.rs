//! A save file laid over the world as it was born. What the file does not say the world keeps, what
//! the world does not know is dropped, and whatever a hand-edited or damaged file could break (a
//! bad number, a place that is not there, one thing in two places) is put right and reported.

use std::collections::{BTreeMap, BTreeSet};

use super::super::bolts::{HANDFUL, prototype};
use super::super::flexible_wiring::{GROUND, terminal_gauge, terminal_name};
use super::super::fluids::{OIL_BRIM_L, PUDDLES_MAX, VehicleFluids};
use super::super::orders::shop_price;
use super::dto::*;
use super::walk::{Fields, Walk, sane};

const RATCHET: &str = "Tool_Ratchet_Handle";
const SOCKET: &str = "Tool_Socket_";
const WORK_LAMP: &str = "Tool_WorkLamp";
const FUNNEL: &str = "Item_Funnel";
const CHAINS: &str = "Item_Spare_Chains";
const BACKPACK: &str = "Item_Backpack_Canvas";

/// The save to apply, and what was dropped or changed in the file to make it. `baseline` is the
/// capture of the world as it was born: everything it names is in the result.
pub fn merge(baseline: &SaveV1, mut file: SaveV1) -> (SaveV1, Vec<String>) {
    let w = &mut Walk::mend();
    scrub(&mut file, w);
    let mut out = SaveV1 {
        version: VERSION,
        saved_at: file.saved_at,
        parts: known("parts", &baseline.parts, file.parts, w, |part, born| {
            part.condition = part.condition.or(born.condition);
        }),
        bolts: known("bolts", &baseline.bolts, file.bolts, w, |_, _| {}),
        loose_fasteners: own("loose_fasteners", file.loose_fasteners, w),
        wires: known("wires", &baseline.wires, file.wires, w, |_, _| {}),
        items: items(baseline, file.items, w),
        hands: block("hands", &baseline.hands, file.hands, w),
        fluids: block("fluids", &baseline.fluids, file.fluids, w),
        puddles: own("puddles", file.puddles, w),
        tires: known("tires", &baseline.tires, file.tires, w, |_, _| {}),
        engine: block("engine", &baseline.engine, file.engine, w),
        cab: block("cab", &baseline.cab, file.cab, w),
        jacks: known("jacks", &baseline.jacks, file.jacks, w, |_, _| {}),
        world: block("world", &baseline.world, file.world, w),
        orders: block("orders", &baseline.orders, file.orders, w),
        player: block("player", &baseline.player, file.player, w),
        van: block("van", &baseline.van, file.van, w),
        body_lifted: file.body_lifted,
    };
    names(baseline, &mut out, w);
    wires(baseline, &mut out, w);
    ranges(&mut out, w);
    places(baseline, &mut out, w);
    (out, std::mem::take(&mut w.out))
}

fn report(w: &mut Walk, block: &str, name: &str, what: impl AsRef<str>) {
    w.at(block, |w| w.at(name, |w| w.say(what)));
}

/// Takes out what cannot be mended number by number, so that the world's own is used instead.
fn scrub(file: &mut SaveV1, w: &mut Walk) {
    let lost = |place: &Option<Place>| place.as_ref().and_then(Place::pose).is_some_and(|at| !at.pos.iter().all(|&v| sane(v)));
    let place = |w: &mut Walk, block: &str, name: &str, place: &mut Option<Place>| {
        if lost(place) {
            report(w, block, name, "a place with no usable position");
            *place = None;
        }
    };
    let condition = |w: &mut Walk, block: &str, name: &str, value: &mut Option<f32>, instead: Option<f32>| {
        if value.is_some_and(|v| !sane(v)) {
            report(w, block, name, "condition is not a usable number");
            *value = instead;
        }
    };
    for (name, part) in &mut file.parts {
        place(w, "parts", name, &mut part.place);
        condition(w, "parts", name, &mut part.condition, None);
    }
    for (name, item) in &mut file.items {
        place(w, "items", name, &mut item.place);
        // A bought thing has no other condition to go back to than new.
        condition(w, "items", name, &mut item.condition, name.starts_with(SPAWNED).then_some(1.0));
        if item.fluid.as_ref().is_some_and(|f| !sane(f.litres)) {
            report(w, "items", name, "litres are not a usable number");
            item.fluid = None;
        }
        // A loose tyre may have no tyre in the world's capture to mend its numbers from.
        if let Some(tyre) = &mut item.tyre {
            w.at("items", |w| w.at(name, |w| tyre.walk(&TyreDto::default(), w)));
        }
    }
    for (name, bolts) in &mut file.loose_fasteners {
        place(w, "loose_fasteners", name, &mut bolts.place);
    }
    file.puddles.retain(|name, puddle| {
        let there = puddle.pos.iter().all(|&v| sane(v));
        if !there {
            report(w, "puddles", name, "nowhere: dropped");
        }
        there
    });
    // Without its saddle a raised jack would be measured from the raised van and lift it twice.
    for (name, jack) in &mut file.jacks {
        if jack.saddle.as_ref().is_some_and(|s| !s.at.iter().chain([&s.rest]).all(|&v| sane(v))) {
            report(w, "jacks", name, "the saddle is not usable: let down");
            *jack = JackDto::default();
        }
    }
}

/// Things the world is born with: the file's entry over the world's, and no others.
fn known<T: Fields + Clone>(
    block: &str,
    born: &BTreeMap<String, T>,
    file: BTreeMap<String, T>,
    w: &mut Walk,
    fill: impl Fn(&mut T, &T),
) -> BTreeMap<String, T> {
    let mut out = born.clone();
    for (name, mut entry) in file {
        let Some(born) = born.get(&name) else {
            report(w, block, &name, "not in this world: dropped");
            continue;
        };
        w.at(block, |w| w.at(&name, |w| entry.walk(born, w)));
        fill(&mut entry, born);
        out.insert(name, entry);
    }
    out
}

/// Things that come and go: the file's list is the list.
fn own<T: Fields + Clone>(block: &str, mut file: BTreeMap<String, T>, w: &mut Walk) -> BTreeMap<String, T> {
    for (name, entry) in &mut file {
        let same = entry.clone();
        w.at(block, |w| w.at(name, |w| entry.walk(&same, w)));
    }
    file
}

fn block<T: Fields + Clone>(name: &str, born: &Option<T>, file: Option<T>, w: &mut Walk) -> Option<T> {
    let Some(mut file) = file else { return born.clone() };
    let against = born.clone().unwrap_or_else(|| file.clone());
    w.at(name, |w| file.walk(&against, w));
    Some(file)
}

fn items(baseline: &SaveV1, file: BTreeMap<String, ItemDto>, w: &mut Walk) -> BTreeMap<String, ItemDto> {
    let mut out = baseline.items.clone();
    out.retain(|id, _| !id.starts_with(SPAWNED));
    for (id, mut item) in file {
        if id.starts_with(SPAWNED) {
            if shop_price(&item.node).is_none() {
                report(w, "items", &id, format!("{:?} is not sold here: dropped", item.node));
                continue;
            }
            (item.slots, item.fluid) = (0, None);
            let same = item.clone();
            w.at("items", |w| w.at(&id, |w| item.walk(&same, w)));
        } else if let Some(born) = baseline.items.get(&id) {
            w.at("items", |w| w.at(&id, |w| item.walk(born, w)));
            item.node.clone_from(&born.node);
            item.slots = born.slots;
            item.place = item.place.or_else(|| born.place.clone());
            item.condition = item.condition.or(born.condition);
            item.fluid = item.fluid.or_else(|| born.fluid.clone());
            item.tyre = item.tyre.or_else(|| born.tyre.clone());
        } else {
            report(w, "items", &id, "not in this world: dropped");
            continue;
        }
        out.insert(id, item);
    }
    out
}

/// The named switches inside the blocks follow the same rule as the named things.
fn names(baseline: &SaveV1, out: &mut SaveV1, w: &mut Walk) {
    if let Some(world) = &mut out.world {
        let born = baseline.world.clone().unwrap_or_default();
        let file = std::mem::take(&mut world.gates);
        world.gates = known("world.gates", &born.gates, file, w, |_, _| {});
        world.hooks = born.hooks;
    }
    if let Some(cab) = &mut out.cab {
        let born = baseline.cab.clone().unwrap_or_default();
        let file = std::mem::take(&mut cab.hinges);
        cab.hinges = known("cab.hinges", &born.hinges, file, w, |_, _| {});
    }
}

/// An end the file does not say, or says wrongly, stays as the van was built.
fn wires(baseline: &SaveV1, out: &mut SaveV1, w: &mut Walk) {
    let earth = WireEnd::On(GROUND.to_owned());
    for (name, wire) in &mut out.wires {
        let Some(born) = baseline.wires.get(name) else { continue };
        for (end, born, side) in [(&mut wire.a, &born.a, "a"), (&mut wire.b, &born.b, "b")] {
            let wrong = match end {
                WireEnd::Unsaid => {
                    *end = born.clone();
                    continue;
                }
                // The earth is bolted on: it neither comes off nor goes anywhere else.
                WireEnd::Hanging => *born == earth,
                WireEnd::On(terminal) => {
                    let gauge = |end: &WireEnd| match end {
                        WireEnd::On(terminal) => terminal_gauge(terminal),
                        _ => None,
                    };
                    terminal_name(terminal).is_none()
                        || gauge(born).is_some_and(|g| terminal_gauge(terminal) != Some(g))
                        || (*born == earth) != (terminal == GROUND)
                }
            };
            if wrong {
                report(w, "wires", name, format!("end {side} cannot be {end:?}"));
                *end = born.clone();
            }
        }
        // One end of every wire stays put.
        if wire.a == WireEnd::Hanging && wire.b == WireEnd::Hanging {
            report(w, "wires", name, "both ends hanging");
            wire.a = born.a.clone();
        }
        if wire.a == wire.b {
            report(w, "wires", name, "both ends on one terminal");
            wire.clone_from(born);
        }
    }
}

fn within(w: &mut Walk, name: &str, value: &mut f32, low: f32, high: f32) {
    let held = value.clamp(low, high);
    // A hair over is rounding, not damage.
    if (held - *value).abs() > 1e-3 {
        w.at(name, |w| w.say(format!("{value} is out of range")));
    }
    *value = held;
}

fn whole<T: Ord + Copy + std::fmt::Display>(w: &mut Walk, name: &str, value: &mut T, low: T, high: T) {
    let held = (*value).clamp(low, high);
    if held != *value {
        w.at(name, |w| w.say(format!("{value} is out of range")));
    }
    *value = held;
}

fn turned(w: &mut Walk, name: &str, pose: &mut Pose) {
    let length = pose.rot.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length < 1e-6 {
        w.at(name, |w| w.say("no rotation"));
        pose.rot = Pose::default().rot;
    } else if (length - 1.0).abs() > 1e-3 {
        pose.rot = pose.rot.map(|v| v / length);
    }
}

fn tyre_ranges(w: &mut Walk, name: &str, tyre: &mut TyreDto) {
    w.at(name, |w| {
        within(w, "pressure_bar", &mut tyre.pressure_bar, 0.0, 10.0);
        within(w, "leak_rate_bar_s", &mut tyre.leak_rate_bar_s, 0.0, 10.0);
        within(w, "tread_wear", &mut tyre.tread_wear, 0.0, 1.0);
    });
}

fn place_turned(w: &mut Walk, name: &str, place: &mut Option<Place>) {
    if let Some(Place::Loose { at, .. } | Place::Stood(at) | Place::Cargo(at)) = place {
        turned(w, name, at);
    }
}

/// What the game never goes beyond, so that nothing it reads can overflow or index too far.
fn ranges(out: &mut SaveV1, w: &mut Walk) {
    for (name, part) in &mut out.parts {
        place_turned(w, name, &mut part.place);
        if let Some(condition) = &mut part.condition {
            within(w, name, condition, 0.0, 1.0);
        }
    }
    for (name, bolt) in &mut out.bolts {
        within(w, name, &mut bolt.tightness, 0.0, 1.0);
    }
    out.loose_fasteners.retain(|name, bolts| {
        let real = prototype(bolts.size).is_some();
        if !real {
            report(w, "loose_fasteners", name, format!("there is no size {}", bolts.size));
        }
        real
    });
    for (name, bolts) in &mut out.loose_fasteners {
        place_turned(w, name, &mut bolts.place);
        whole(w, name, &mut bolts.count, 1, HANDFUL);
    }
    for (name, item) in &mut out.items {
        place_turned(w, name, &mut item.place);
        if let Some(condition) = &mut item.condition {
            within(w, name, condition, 0.0, 1.0);
        }
        if let Some(fluid) = &mut item.fluid {
            within(w, name, &mut fluid.litres, 0.0, 1000.0);
        }
        if let Some(tyre) = &mut item.tyre {
            tyre_ranges(w, name, tyre);
        }
    }
    for (name, tyre) in &mut out.tires {
        tyre_ranges(w, name, tyre);
    }
    while out.puddles.len() > PUDDLES_MAX {
        let Some((name, _)) = out.puddles.pop_last() else { break };
        report(w, "puddles", &name, "one too many: dropped");
    }
    for (name, puddle) in &mut out.puddles {
        within(w, name, &mut puddle.litres, 0.0, 1000.0);
        within(w, name, &mut puddle.aspect, 0.25, 4.0);
    }
    if let Some(fluids) = &mut out.fluids {
        let born = VehicleFluids::default();
        w.at("fluids", |w| {
            // The sump takes more than the upper mark: the filler's own limit.
            within(w, "oil_l", &mut fluids.oil_l, 0.0, OIL_BRIM_L);
            within(w, "coolant_l", &mut fluids.coolant_l, 0.0, born.coolant_max_liters);
            within(w, "fuel_left_l", &mut fluids.fuel_left_l, 0.0, born.fuel_tank_max);
            within(w, "fuel_right_l", &mut fluids.fuel_right_l, 0.0, born.fuel_tank_max);
            within(w, "boiled_off_l", &mut fluids.boiled_off_l, 0.0, 1000.0);
            within(w, "waste_drum", &mut fluids.waste_drum.litres, 0.0, 1000.0);
        });
    }
    if let Some(engine) = &mut out.engine {
        w.at("engine", |w| {
            within(w, "choke", &mut engine.choke, 0.0, 1.0);
            within(w, "coolant_temp_c", &mut engine.coolant_temp_c, -60.0, 200.0);
            within(w, "battery_volts", &mut engine.battery_volts, 0.0, 20.0);
            within(w, "gasket_heat_s", &mut engine.gasket_heat_s, 0.0, 1000.0);
            within(w, "cabin_temp_c", &mut engine.cabin_temp_c, -60.0, 100.0);
            within(w, "windshield_frost", &mut engine.windshield_frost, 0.0, 1.0);
            whole(w, "gear", &mut engine.gear, -1, 4);
            whole(w, "lever_gap", &mut engine.lever_gap.0, -1, 4);
            whole(w, "lever_gap", &mut engine.lever_gap.1, -1, 4);
        });
    }
    if let Some(cab) = &mut out.cab {
        w.at("cab", |w| {
            within(w, "window_crank_l_turns", &mut cab.window_crank_l_turns, 0.0, 5.0);
            within(w, "window_crank_r_turns", &mut cab.window_crank_r_turns, 0.0, 5.0);
        });
    }
    for (name, jack) in &mut out.jacks {
        within(w, name, &mut jack.height, 0.0, 1.0);
        within(w, name, &mut jack.target, 0.0, 1.0);
    }
    if let Some(world) = &mut out.world {
        // An hour past midnight is an hour of the next day.
        if !(0.0..24.0).contains(&world.hour) && sane(world.hour) {
            world.hour = world.hour.rem_euclid(24.0);
        }
        w.at("world", |w| {
            within(w, "wetness", &mut world.wetness, 0.0, 1.0);
            within(w, "snow_depth", &mut world.snow_depth, 0.0, 10.0);
            within(w, "van_wetness", &mut world.van_wetness, 0.0, 1.0);
            within(w, "van_mud", &mut world.van_mud, 0.0, 1.0);
        });
    }
    if let Some(orders) = &mut out.orders {
        w.at("orders", |w| {
            whole(w, "money_uah", &mut orders.money_uah, 0, 1_000_000_000);
            whole(w, "completed", &mut orders.completed, 0, 1_000_000);
            whole(w, "failed", &mut orders.failed, 0, 1_000_000);
            whole(w, "bought", &mut orders.bought, 0, 1_000_000_000);
            within(w, "next_job_in", &mut orders.next_job_in, 0.0, 3600.0);
            if let Some(left) = &mut orders.time_left_s {
                within(w, "time_left_s", left, 0.0, 100_000.0);
            }
        });
    }
    if let Some(van) = &mut out.van {
        turned(w, "van", van);
    }
}

/// The node an id is made from: its own name, unless it was bought.
fn node<'a>(items: &'a BTreeMap<String, ItemDto>, id: &'a str) -> Option<&'a str> {
    items.get(id).map(|item| if item.node.is_empty() { id } else { item.node.as_str() })
}

/// Why `id` cannot be where `place` says. Claims the spot, so that the next one there is told.
fn refused(out: &SaveV1, id: &str, place: &Place, taken: &mut BTreeSet<String>) -> Option<String> {
    let item = node(&out.items, id);
    let spot = match place {
        Place::Loose { .. } | Place::Cargo(_) | Place::Held => return None,
        Place::Stood(_) => return (!out.jacks.contains_key(id)).then(|| "only a jack stands".to_owned()),
        Place::Stowed { container, slot, .. } => {
            let slots = out.items.get(container).map_or(0, |c| c.slots);
            if slots == 0 {
                return Some(format!("{container:?} is no container"));
            }
            if out.items.get(id).is_some_and(|i| i.slots > 0) {
                return Some("a container does not go in a container".to_owned());
            }
            if *slot >= slots {
                return Some(format!("{container} has no slot {slot}"));
            }
            format!("slot {slot} of {container}")
        }
        Place::Hung(hook) => {
            if item != Some(WORK_LAMP) || !out.world.as_ref().is_some_and(|w| w.hooks.contains(hook)) {
                return Some(format!("cannot hang on {hook:?}"));
            }
            format!("hook {hook}")
        }
        Place::Ratchet(ratchet) => {
            if !item.is_some_and(|n| n.starts_with(SOCKET)) || node(&out.items, ratchet) != Some(RATCHET) {
                return Some(format!("cannot be fitted to {ratchet:?}"));
            }
            format!("the ratchet {ratchet}")
        }
        Place::Chains(rim) => {
            if item != Some(CHAINS) || !out.tires.contains_key(rim) {
                return Some(format!("cannot be chains on {rim:?}"));
            }
            format!("the chains of {rim}")
        }
        Place::Filler(point) => {
            if item != Some(FUNNEL) {
                return Some("only the funnel stands in a filler".to_owned());
            }
            format!("the filler {point:?}")
        }
    };
    (!taken.insert(spot.clone())).then(|| format!("{spot} is taken"))
}

#[derive(Clone, Copy)]
enum Kind {
    Part,
    Item,
    Bolts,
}

impl Kind {
    fn block(self) -> &'static str {
        match self {
            Self::Part => "parts",
            Self::Item => "items",
            Self::Bolts => "loose_fasteners",
        }
    }
}

/// Where a thing goes that cannot be where the file says: a part back on the van, an item to
/// where it was born, anything else to the ground where the player starts.
fn put_back(baseline: &SaveV1, out: &mut SaveV1, kind: Kind, id: &str) {
    let start = baseline.player.as_ref().map(|p| p.pos).filter(|pos| pos.iter().all(|&v| sane(v)));
    let pos = start.map_or([0.0, 1.0, 0.0], |[x, y, z]| [x, y + 0.5, z]);
    let ground = Place::Loose { at: Pose { pos, ..Pose::default() }, clear: false };
    match kind {
        Kind::Part => {
            if let Some(part) = out.parts.get_mut(id) {
                (part.installed, part.place) = (true, None);
            }
        }
        Kind::Item => {
            let born = baseline.items.get(id).and_then(|item| item.place.clone());
            let born = born.filter(|p| matches!(p, Place::Loose { .. } | Place::Stood(_)));
            if let Some(item) = out.items.get_mut(id) {
                item.place = Some(born.unwrap_or(ground));
            }
        }
        Kind::Bolts => {
            if let Some(bolts) = out.loose_fasteners.get_mut(id) {
                bolts.place = Some(ground);
            }
        }
    }
}

/// Every thing that is somewhere other than on the van.
fn things(out: &SaveV1) -> Vec<(Kind, String, Option<Place>)> {
    let parts = out.parts.iter().filter(|(_, p)| !p.installed).map(|(id, p)| (Kind::Part, id, &p.place));
    let items = out.items.iter().map(|(id, i)| (Kind::Item, id, &i.place));
    let bolts = out.loose_fasteners.iter().map(|(id, b)| (Kind::Bolts, id, &b.place));
    parts.chain(items).chain(bolts).map(|(kind, id, place)| (kind, id.clone(), place.clone())).collect()
}

/// One place for each thing, and one thing for each place.
fn places(baseline: &SaveV1, out: &mut SaveV1, w: &mut Walk) {
    for (name, part) in &mut out.parts {
        if part.installed
            && let Some(place) = part.place.take()
        {
            report(w, "parts", name, format!("installed, and also {place:?}: left installed"));
        }
    }
    let mut taken = BTreeSet::new();
    for (kind, id, place) in things(out) {
        let problem = match &place {
            Some(place) => refused(out, &id, place, &mut taken),
            None => Some("nowhere".to_owned()),
        };
        if let Some(problem) = problem {
            report(w, kind.block(), &id, problem);
            put_back(baseline, out, kind, &id);
        }
    }

    let held = hands(out, w);
    for (kind, id, place) in things(out) {
        if place == Some(Place::Held) && !held.contains(&id) {
            report(w, kind.block(), &id, "held by no hand");
            put_back(baseline, out, kind, &id);
        }
    }

    // A jack that is not standing lifts nothing.
    for (name, jack) in &mut out.jacks {
        let stands = out.items.get(name).is_some_and(|i| matches!(i.place, Some(Place::Stood(_))));
        let raised = jack.height > 1e-3;
        if (!stands && *jack != JackDto::default()) || (raised && jack.saddle.is_none()) {
            report(w, "jacks", name, "lifting nothing it could: let down");
            *jack = JackDto::default();
        }
    }

    // The next thing bought must not get the id of one there is.
    let numbered = out.items.keys().filter(|id| id.starts_with(SPAWNED));
    let last = numbered.filter_map(|id| id.rsplit(':').next()?.parse::<u32>().ok()).max();
    if let (Some(last), Some(orders)) = (last, &mut out.orders)
        && orders.bought < last
    {
        report(w, "orders", "bought", format!("{} is less than the things there are", orders.bought));
        orders.bought = last.min(1_000_000_000);
    }
}

/// Empties each hand that holds what it cannot, and returns the things that are held.
fn hands(out: &mut SaveV1, w: &mut Walk) -> BTreeSet<String> {
    let mut held = BTreeSet::new();
    let Some(mut hands) = out.hands.take() else { return held };
    for (side, hand) in [("main", &mut hands.main), ("off", &mut hands.off), ("worn", &mut hands.worn)] {
        let Some(id) = hand else { continue };
        let place = match (out.parts.get(id), out.items.get(id), out.loose_fasteners.get(id)) {
            (Some(part), ..) if part.installed => None,
            (Some(part), ..) => part.place.as_ref(),
            (_, Some(item), _) => item.place.as_ref(),
            (_, _, Some(bolts)) => bolts.place.as_ref(),
            _ => None,
        };
        let problem = if place != Some(&Place::Held) {
            Some("is not there to be held")
        } else if side == "off" && !out.loose_fasteners.contains_key(id) {
            Some("only bolts go in the second hand")
        } else if side == "worn" && node(&out.items, id) != Some(BACKPACK) {
            Some("only the backpack is worn")
        } else if !held.insert(id.clone()) {
            Some("is in the other hand already")
        } else {
            None
        };
        if let Some(problem) = problem {
            report(w, "hands", side, format!("{id:?} {problem}"));
            *hand = None;
        }
    }
    // As the game does when the first hand is emptied.
    if hands.main.is_none() {
        hands.main = hands.off.take();
    }
    out.hands = Some(hands);
    held
}
