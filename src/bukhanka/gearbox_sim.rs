use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::HashMap;

use super::assets::{BoltSocket, BukhankaRegistry, DetachablePart, ENCLOSED_ENGINE_PARTS};
use super::engine_sim::EngineSimState;
use super::i18n::{Arg, LocKey, Msg};
use super::inventory::{HandsState, MechanicSfx};
use super::suspension_physics::SuspensionState;

/// Consumable / wearable part marker tracking `condition: 0.0..=1.0` (dirt, glazing, tooth wear).
#[derive(Component, Debug, Clone)]
pub struct PartCondition {
    pub label: &'static str,
    pub condition: f32,
}

impl PartCondition {
    pub fn pct(&self) -> u32 {
        (self.condition.clamp(0.0, 1.0) * 100.0).round() as u32
    }
}

/// Invisible re-installation socket spawned cleanly at a vehicle part's original mount point
/// when the player physically removes that part into their hands or drops it on the workbench.
#[derive(Component, Debug, Clone)]
pub struct PartAssemblySocket {
    pub part_name: String,
    pub part_entity: Entity,
    pub mount_parent: Option<Entity>,
    pub mount_local_tf: Transform,
}

/// All 16 rebuildable UAZ-452 4-speed gearbox parts tracked by `GearboxSimPlugin`.
pub const GEARBOX_PARTS: &[&str] = &[
    "Part_Drive_Gearbox_4Spd",
    "Part_Drive_Gearbox_TopCover",
    "Part_Drive_Gearbox_FrontRetainer",
    "Part_Drive_ThrowoutBearing",
    "Part_Drive_InputShaft",
    "Part_Drive_CounterShaft",
    "Part_Drive_OutputShaft",
    "Part_Drive_Bearing_Front",
    "Part_Drive_Bearing_Rear",
    "Part_Drive_Gear_1st",
    "Part_Drive_Gear_2nd",
    "Part_Drive_Gear_3rd",
    "Part_Drive_Gear_4th",
    "Part_Drive_Gear_Reverse",
    "Part_Drive_Synchro_1_2",
    "Part_Drive_Synchro_3_4",
];

pub const GEARBOX_INTERNAL_PARTS: &[&str] = &[
    "Part_Drive_InputShaft",
    "Part_Drive_CounterShaft",
    "Part_Drive_OutputShaft",
    "Part_Drive_Bearing_Front",
    "Part_Drive_Bearing_Rear",
    "Part_Drive_Gear_1st",
    "Part_Drive_Gear_2nd",
    "Part_Drive_Gear_3rd",
    "Part_Drive_Gear_4th",
    "Part_Drive_Gear_Reverse",
    "Part_Drive_Synchro_1_2",
    "Part_Drive_Synchro_3_4",
];

const TOP_COVER: &str = "Part_Drive_Gearbox_TopCover";
const RETAINER: &str = "Part_Drive_Gearbox_FrontRetainer";
const CASE: &str = "Part_Drive_Gearbox_4Spd";
const THROWOUT: &str = "Part_Drive_ThrowoutBearing";

/// The order the gearbox comes apart in, outermost first; it goes together the other way. The
/// parts are flat siblings in the model, so one taken out of turn would leave others hanging.
pub(crate) const STRIP_ORDER: [&[&str]; 9] = [
    &[TOP_COVER],
    &[RETAINER],
    &["Part_Drive_InputShaft"],
    &["Part_Drive_Synchro_1_2", "Part_Drive_Synchro_3_4"],
    &[
        "Part_Drive_Gear_1st",
        "Part_Drive_Gear_2nd",
        "Part_Drive_Gear_3rd",
        "Part_Drive_Gear_4th",
        "Part_Drive_Gear_Reverse",
    ],
    &["Part_Drive_OutputShaft"],
    &["Part_Drive_CounterShaft"],
    &["Part_Drive_Bearing_Front", "Part_Drive_Bearing_Rear"],
    &[CASE],
];

/// The parts further out than `part` that are still on, so that it cannot be taken out or put back.
/// `state` says whether a part is on the van, or nothing for one that does not exist.
fn in_the_way(part: &str, state: impl Fn(&str) -> Option<bool>) -> Vec<&'static str> {
    let Some(depth) = STRIP_ORDER.iter().position(|rank| rank.contains(&part)) else {
        return Vec::new();
    };
    STRIP_ORDER[..depth].iter().flat_map(|rank| rank.iter().copied()).filter(|&n| state(n) == Some(true)).collect()
}

pub(crate) fn listed(parts: &[&str]) -> Arg {
    Arg::List(parts.iter().map(|&n| Arg::name(n)).collect())
}

/// Whether a part of the gearbox is what a bare hand reaching for it means. The bolts behind it
/// and the housings around it give way: an internal shows only once the cover is off, a cover or
/// retainer once its bolts are slack, the case once it is all that is left.
pub fn meant_by_a_bare_hand(part: &str, state: impl Fn(&str) -> Option<bool>, slack: impl Fn(&str) -> bool) -> bool {
    match part {
        TOP_COVER => slack("GBTop"),
        RETAINER => slack("GBRet"),
        CASE => in_the_way(CASE, state).is_empty(),
        // Behind the bellhousing until that comes off.
        THROWOUT => state("Part_Drive_Bellhousing") != Some(true),
        _ => GEARBOX_INTERNAL_PARTS.contains(&part),
    }
}

pub const ENGINE_BLOCK: &str = "Part_UMZ417_Block";
/// What the block sits on: its two mounts and the joint with the bellhousing, from either side.
pub const BLOCK_BOLTS: [&str; 3] = ["EngMount", "_Bellhousing_", "_Bell_"];

/// Whether a part is carried by the engine block. The radiator, its hoses, the headlight bulbs and
/// the fuel filter carry the engine's prefix but are held by the van.
pub fn rides_on_block(part: &str) -> bool {
    part.strip_prefix("Part_UMZ417_").is_some_and(|short| {
        part != ENGINE_BLOCK && !["Radiator", "HeadlightBulb", "FuelFilter"].iter().any(|k| short.starts_with(k))
    })
}

/// Engine parts for a message: the four of a kind are counted, and a long list is cut short.
pub(crate) fn engine_list(parts: &[&str]) -> Arg {
    const SHOWN: usize = 6;
    // Each kind with the first part of it and how many there are.
    let mut kinds: Vec<(&str, &str, usize)> = Vec::new();
    for &part in parts {
        let kind = part.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_');
        match kinds.iter_mut().find(|(k, _, _)| *k == kind) {
            Some((_, _, n)) => *n += 1,
            None => kinds.push((kind, part, 1)),
        }
    }
    let shown = Arg::List(kinds.iter().take(SHOWN).map(|&(kind, first, n)| counted(kind, first, n)).collect());
    let more: usize = kinds.iter().skip(SHOWN).map(|(_, _, n)| n).sum();
    match more {
        0 => shown,
        _ => LocKey::GearAndMore.with(shown).with(more).into(),
    }
}

/// `n` parts of one `kind`, of which `first` is one.
fn counted(kind: &str, first: &str, n: usize) -> Arg {
    if n == 1 {
        return Arg::name(first);
    }
    let msg = match kind {
        "Part_UMZ417_Piston" => LocKey::GearPistons.with(n),
        "Part_UMZ417_ConRod" => LocKey::GearConRods.with(n),
        "Part_UMZ417_SparkPlug" => LocKey::GearSparkPlugs.with(n),
        _ => LocKey::GearTimes.with(Arg::name(first)).with(n),
    };
    msg.into()
}

/// What is still on the frame: the running gear, the drivetrain, and the engine as its block and
/// radiator. What sits inside or on one of these goes unsaid. `shown` names are spelt out.
pub(crate) fn frame_carries<'a>(parts: impl IntoIterator<Item = &'a DetachablePart>, shown: usize) -> Msg {
    let mut left: Vec<&str> = parts
        .into_iter()
        .filter(|p| p.installed)
        .map(|p| p.name.as_str())
        .filter(|&n| {
            let running_gear = ["Part_Axle_", "Part_Frame_", "Part_Fuel_Tank_", "Part_Susp_", "Part_Wheel_", "Part_Drive_"];
            (running_gear.iter().any(|p| n.starts_with(p)) || n == ENGINE_BLOCK || n == "Part_UMZ417_Radiator")
                && n != "Part_Frame_Ladder"
                && !super::wheels::is_tyre(n)
                && !GEARBOX_INTERNAL_PARTS.contains(&n)
        })
        .collect();
    if left.is_empty() {
        return LocKey::FrameBare.into();
    }
    left.sort_unstable();
    let named = listed(&left[..left.len().min(shown)]);
    let list: Arg = match left.len().saturating_sub(shown) {
        0 => named,
        more => LocKey::GearAndMore.with(named).with(more).into(),
    };
    LocKey::FrameStillOn.with(left.len()).with(list)
}

/// Why a removed part cannot go back yet.
pub fn install_blocker(part: &str, state: impl Fn(&str) -> Option<bool>) -> Option<Msg> {
    let on = |n: &str| state(n) == Some(true);
    if rides_on_block(part) && state(ENGINE_BLOCK) == Some(false) {
        return Some(LocKey::GearFitBlockFirst.into());
    }
    if part == "Part_UMZ417_AirFilter_Element" && on("Part_UMZ417_AirFilter_Lid") {
        return Some(LocKey::GearTakeOffFirst.with(Arg::name("Part_UMZ417_AirFilter_Lid")));
    }
    if part == "Part_UMZ417_DistributorRotor" && on("Part_UMZ417_DistributorCap") {
        return Some(LocKey::GearTakeOffFirst.with(Arg::name("Part_UMZ417_DistributorCap")));
    }
    // Behind all of its covers its bolts could not be reached.
    if let Some((_, covers)) = ENCLOSED_ENGINE_PARTS.iter().find(|(n, _)| *n == part)
        && covers.iter().all(|&c| on(c))
    {
        // Any one of them off lets the part in.
        let key = if covers.len() > 1 { LocKey::GearTakeOffOneOf } else { LocKey::GearTakeOffFirst };
        return Some(key.with(listed(covers)));
    }
    if part != CASE && STRIP_ORDER.iter().any(|rank| rank.contains(&part)) && state(CASE) == Some(false) {
        return Some(LocKey::GearFitCaseFirst.into());
    }
    let outer = in_the_way(part, &state);
    if !outer.is_empty() {
        return Some(LocKey::GearTakeOffFirst.with(listed(&outer)));
    }
    // What carries the rest goes back before it: innermost first.
    let depth = STRIP_ORDER.iter().position(|rank| rank.contains(&part))?;
    let inner: Vec<&str> = STRIP_ORDER[depth + 1..]
        .iter()
        .rev()
        .flat_map(|rank| rank.iter().copied())
        .filter(|&n| CARRIERS.contains(&n) && state(n) == Some(false))
        .collect();
    (part != CASE && !inner.is_empty()).then(|| LocKey::GearFitFirst.with(listed(&inner)))
}

/// The shafts and bearings everything else in the box sits on. A gear or a synchroniser may be
/// left out and the box closed; these may not.
const CARRIERS: [&str; 4] = [
    "Part_Drive_OutputShaft",
    "Part_Drive_CounterShaft",
    "Part_Drive_Bearing_Front",
    "Part_Drive_Bearing_Rear",
];

/// Where the lever rests in the neutral just above gear `n`: what `Q` and `E` reach from there.
pub fn gap_above(n: i8) -> (i8, i8) {
    match n {
        1..=3 => (n, n + 1),
        4.. => (3, 4),
        _ => (-1, 1),
    }
}

/// The name shared by the case's sockets that hold `part` on: they are not the part's own.
pub fn case_bolt_prefix(part: &str) -> Option<&'static str> {
    match part {
        TOP_COVER => Some("GBTop"),
        RETAINER => Some("GBRet"),
        _ => None,
    }
}

/// The gear wheel and the synchroniser behind a gear. Reverse has no synchroniser.
pub fn gear_parts(gear: i8) -> (Option<&'static str>, Option<&'static str>) {
    let wheel = match gear {
        -1 => Some("Part_Drive_Gear_Reverse"),
        1 => Some("Part_Drive_Gear_1st"),
        2 => Some("Part_Drive_Gear_2nd"),
        3 => Some("Part_Drive_Gear_3rd"),
        4 => Some("Part_Drive_Gear_4th"),
        _ => None,
    };
    let synchro = match gear {
        1 | 2 => Some("Part_Drive_Synchro_1_2"),
        3 | 4 => Some("Part_Drive_Synchro_3_4"),
        _ => None,
    };
    (wheel, synchro)
}

/// How far apart the two sides of a gear may turn and still mesh, rad/s. With the clutch up
/// nothing lets the input shaft give, so only matched revs go in.
pub fn grind_limit(synchro: f32, clutch_down: bool) -> f32 {
    if clutch_down { 40.0 + 160.0 * synchro.clamp(0.0, 1.0) } else { 15.0 }
}

/// Whether a gear of `ratio` refuses to go in, with the input shaft at `omega_in` and the
/// gearbox output at `omega_out`, rad/s.
pub fn grinds(omega_in: f32, omega_out: f32, ratio: f32, synchro: f32, clutch_down: bool) -> bool {
    (omega_in - omega_out * ratio).abs() > grind_limit(synchro, clutch_down)
}

/// Below this a synchroniser no longer holds its gear.
const POPS_OUT_BELOW: f32 = 0.40;

/// Chance per second that the gear jumps out.
pub fn popout_per_second(synchro: f32, liftoff: bool, bump: bool) -> f32 {
    let worn = ((POPS_OUT_BELOW - synchro) / POPS_OUT_BELOW).clamp(0.0, 1.0);
    0.25 * worn * (1.0 + 2.0 * f32::from(u8::from(liftoff)) + 2.0 * f32::from(u8::from(bump)))
}

/// Spring travel in one physics step that counts as a bump: 0.6 m/s.
const BUMP_PER_STEP: f32 = 0.01;

/// Live mechanical health and gear-shift grind diagnostics of the 4-speed gearbox.
#[derive(Resource, Default, Debug, Clone)]
pub struct GearboxState {
    pub last_grind_msg: Option<Msg>,
    pub grind_flash_timer: f32,
    pub grind_sfx_cooldown: f32,
    /// Cached snapshot of installed + condition for every gearbox & consumable part.
    pub installed_cache: HashMap<String, (bool, f32)>,
    /// State of the generator behind the pop-outs.
    rng: u32,
}

impl GearboxState {
    pub fn part_ok(&self, name: &str, min_cond: f32) -> bool {
        self.installed_cache
            .get(name)
            .is_some_and(|&(inst, cond)| inst && cond >= min_cond)
    }

    /// A part the van has and that is off it. Nothing is missing before the model has loaded.
    pub fn missing(&self, name: &str) -> bool {
        self.installed_cache.get(name).is_some_and(|&(on, _)| !on)
    }

    pub fn condition(&self, name: &str) -> f32 {
        self.installed_cache.get(name).map_or(0.0, |&(on, c)| if on { c } else { 0.0 })
    }

    /// What the clutch pedal does: nothing without the bearing it pushes on.
    pub fn pedal(&self, pedal: f32) -> f32 {
        if self.missing(THROWOUT) { 0.0 } else { pedal }
    }

    /// An open top throws its oil out, and the gears run dry.
    pub fn open_top(&self) -> bool {
        self.missing(TOP_COVER) && !self.missing(CASE)
    }

    /// Evenly spread in 0..1.
    fn roll(&mut self) -> f32 {
        let mut x = if self.rng == 0 { 0x9E37_79B9 } else { self.rng };
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1_u32 << 24) as f32
    }

    pub fn part_installed(&self, name: &str) -> bool {
        self.installed_cache
            .get(name)
            .is_some_and(|&(inst, _)| inst)
    }

    /// Returns `Ok(())` if the requested gear (`-1`, `0`, `1..=4`) can physically engage,
    /// otherwise returns an exact mechanical failure message describing the missing/broken part.
    pub fn check_gear_engage(&self, gear: i8) -> Result<(), Msg> {
        if gear == 0 {
            return Ok(());
        }
        for core in [
            "Part_Drive_Gearbox_4Spd",
            "Part_Drive_InputShaft",
            "Part_Drive_CounterShaft",
            "Part_Drive_OutputShaft",
            "Part_Drive_Bearing_Front",
            "Part_Drive_Bearing_Rear",
        ] {
            if !self.part_ok(core, 0.15) {
                return Err(LocKey::GearCoreGrinds.with(Arg::name(core)));
            }
        }
        let (wheel, synchro) = gear_parts(gear);
        if let Some(wheel) = wheel
            && !self.part_ok(wheel, 0.15)
        {
            let msg = match gear {
                -1 => Msg::from(LocKey::GearReverseGrinds),
                _ => LocKey::GearGrinds.with(gear),
            };
            return Err(msg.with(Arg::name(wheel)));
        }
        if let Some(synchro) = synchro
            && !self.part_ok(synchro, 0.15)
        {
            return Err(LocKey::GearPopsOut.with(gear).with(Arg::name(synchro)));
        }
        Ok(())
    }
}

/// Checks disassembly interlocks before removing a consumable filter, distributor piece,
/// or internal 4-speed gearbox part. Returns `Ok(())` or a clear player-facing blocker string.
pub fn check_removal_interlock(
    part_name: &str,
    parts_q: &Query<&DetachablePart>,
    bolts_q: &Query<(&BoltSocket, Option<&Children>)>,
    registry: &BukhankaRegistry,
) -> Result<(), Msg> {
    let installed = |n: &str| {
        registry
            .parts_by_name
            .get(n)
            .and_then(|e| parts_q.get(*e).ok())
            .is_some_and(|p| p.installed)
    };
    let bolts_tight = |prefix: &str| {
        registry
            .sockets_by_name
            .iter()
            .filter(|(k, _)| k.contains(prefix))
            .filter_map(|(_, e)| bolts_q.get(*e).ok())
            .filter(|(b, _)| b.tightness >= 0.05)
            .count()
    };

    // The block is lifted out bare: every engine part is a sibling of it and would be left in mid-air.
    if part_name == ENGINE_BLOCK {
        let mut left: Vec<&str> = registry
            .parts_by_name
            .keys()
            .map(String::as_str)
            .filter(|n| rides_on_block(n) && installed(n))
            .collect();
        left.sort_unstable();
        if !left.is_empty() {
            // Nothing of the flywheel shows to say so while the housing is over it.
            let hidden = left.contains(&"Part_UMZ417_Flywheel") && installed("Part_Drive_Bellhousing");
            let key = if hidden { LocKey::GearStillOnEngineFlywheel } else { LocKey::GearStillOnEngine };
            return Err(key.with(left.len()).with(engine_list(&left)));
        }
        let tight: usize = BLOCK_BOLTS.iter().map(|&b| bolts_tight(b)).sum();
        if tight > 0 {
            return Err(LocKey::GearUndoBlockBolts.with(tight));
        }
    }

    // A tyre is levered off a wheel that lies on the ground.
    if super::wheels::is_tyre(part_name) && installed(&super::wheels::rim_of(part_name)) {
        return Err(LocKey::GearWheelOffFirst.into());
    }

    // Air Filter assembly order: Wingnut -> Lid -> Element -> Base.
    if part_name == "Part_UMZ417_AirFilter_Lid" && installed("Part_UMZ417_AirFilter_Wingnut") {
        return Err(LocKey::GearUnscrewFirst.with(Arg::name("Part_UMZ417_AirFilter_Wingnut")));
    }
    if part_name == "Part_UMZ417_AirFilter_Element" && installed("Part_UMZ417_AirFilter_Lid") {
        return Err(LocKey::GearTakeOffFirst.with(Arg::name("Part_UMZ417_AirFilter_Lid")));
    }
    if part_name == "Part_UMZ417_AirFilter_Base" && installed("Part_UMZ417_AirFilter_Element") {
        return Err(LocKey::GearPullOutFirst.with(Arg::name("Part_UMZ417_AirFilter_Element")));
    }

    // Distributor order: Cap -> Rotor.
    if part_name == "Part_UMZ417_DistributorRotor" && installed("Part_UMZ417_DistributorCap") {
        return Err(LocKey::GearTakeOffFirst.with(Arg::name("Part_UMZ417_DistributorCap")));
    }

    // Oil filter order: spin-on Cartridge -> Housing (4x M8 flange bolts).
    if part_name == "Part_UMZ417_OilFilterHousing" && installed("Part_UMZ417_OilFilter_Cartridge") {
        return Err(LocKey::GearOilFilterFirst.with(Arg::name("Part_UMZ417_OilFilter_Cartridge")));
    }

    // Gearbox order: the cover and retainer bolts, then `STRIP_ORDER`.
    if part_name == "Part_Drive_Gearbox_TopCover" {
        let tight = bolts_tight("GBTop");
        if tight > 0 {
            return Err(LocKey::GearUnboltTopCover.with(tight));
        }
    }
    if part_name == "Part_Drive_Gearbox_FrontRetainer" {
        let tight = bolts_tight("GBRet");
        if tight > 0 {
            return Err(LocKey::GearUnboltRetainer.with(tight));
        }
    }
    let state = |n: &str| registry.parts_by_name.get(n).and_then(|e| parts_q.get(*e).ok()).map(|p| p.installed);
    let outer = in_the_way(part_name, state);
    if !outer.is_empty() {
        return Err(LocKey::GearTakeOffFirst.with(listed(&outer)));
    }

    Ok(())
}

/// Returns all still-tight (`tightness >= 0.05`) bolt entities currently blocking removal of `part_name`.
pub fn blocking_bolts_for_part(
    part_name: &str,
    req_bolts: &[Entity],
    bolts_q: &Query<(&BoltSocket, Option<&Children>)>,
    registry: &BukhankaRegistry,
) -> Vec<Entity> {
    // Of the block's own bolts only the mounts and the bellhousing hold it: the pushrod cover's do not.
    if part_name == ENGINE_BLOCK {
        return registry
            .sockets_by_name
            .iter()
            .filter(|(k, _)| BLOCK_BOLTS.iter().any(|b| k.contains(b)))
            .map(|(_, &e)| e)
            .filter(|&e| bolts_q.get(e).is_ok_and(|(b, _)| b.tightness >= 0.05))
            .collect();
    }
    let mut out: Vec<Entity> = req_bolts
        .iter()
        .copied()
        .filter(|e| bolts_q.get(*e).is_ok_and(|(b, _)| b.tightness >= 0.05))
        .collect();
    if let Some(pref) = case_bolt_prefix(part_name) {
        for (k, &e) in &registry.sockets_by_name {
            if k.contains(pref)
                && !out.contains(&e)
                && bolts_q.get(e).is_ok_and(|(b, _)| b.tightness >= 0.05)
            {
                out.push(e);
            }
        }
    }
    out
}

/// Spawns an invisible snap-back sensor right at the removed part's mount position so the player
/// can carry a filter/gear/cover to the workbench and later snap it back in with `E` / Click.
pub fn spawn_assembly_socket(
    commands: &mut Commands,
    part_entity: Entity,
    part_name: String,
    mount_parent: Option<Entity>,
    mount_local_tf: Transform,
) {
    let (_cat, half, _snap_r) = super::socket_behaviour::part_socket_spec(&part_name);
    let r = (half.max_element() * 0.85).clamp(0.11, 0.42);
    const BELT_MESH_Y: f32 = 0.81;
    let part_name_is_belt = part_name == "Part_UMZ417_V_Belt";
    let sock = commands
        .spawn((
            Name::new(format!("AsmSocket_{part_name}")),
            PartAssemblySocket {
                part_name,
                part_entity,
                mount_parent,
                mount_local_tf,
            },
            mount_local_tf,
            Sensor,
            CollisionLayers::new(
                super::inventory::SimLayer::Vehicle,
                [super::inventory::SimLayer::Player],
            ),
            // The belt's origin lies on the floor under the pulleys it runs on.
            if part_name_is_belt {
                Collider::compound(vec![(Vec3::Y * BELT_MESH_Y, Quat::IDENTITY, Collider::sphere(r))])
            } else {
                Collider::sphere(r)
            },
        ))
        .id();
    if let Some(parent) = mount_parent {
        commands.entity(parent).add_child(sock);
    }
}

/// Rebuildable 4-speed gearbox simulation, gear/synchro engagement verification,
/// grinding/pop-out physics, and gradual drivetrain/consumable wear.
pub struct GearboxSimPlugin;

impl Plugin for GearboxSimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GearboxState>().add_systems(
            Update,
            (
                refresh_part_health_cache,
                step_gearbox_engagement_and_wear,
            )
                .chain(),
        );
    }
}

fn refresh_part_health_cache(
    mut gb: ResMut<GearboxState>,
    parts_q: Query<(&DetachablePart, Option<&PartCondition>)>,
) {
    gb.installed_cache.clear();
    for (p, cond_opt) in &parts_q {
        let c = cond_opt.map(|pc| pc.condition).unwrap_or(1.0);
        gb.installed_cache.insert(p.name.clone(), (p.installed, c));
    }
}

fn step_gearbox_engagement_and_wear(
    time: Res<Time>,
    mut gb: ResMut<GearboxState>,
    mut sim: ResMut<EngineSimState>,
    mut hands: ResMut<HandsState>,
    mut cond_q: Query<(&DetachablePart, &mut PartCondition)>,
    susp: Option<Res<SuspensionState>>,
) {
    let dt = time.delta_secs();
    if gb.grind_flash_timer > 0.0 {
        gb.grind_flash_timer = (gb.grind_flash_timer - dt).max(0.0);
    }
    if gb.grind_sfx_cooldown > 0.0 {
        gb.grind_sfx_cooldown = (gb.grind_sfx_cooldown - dt).max(0.0);
    }

    // Verify currently selected gear against real installed internal gears & synchros!
    if sim.gear != 0
        && let Err(reason) = gb.check_gear_engage(sim.gear)
    {
        if sim.running || sim.veh_speed.abs() > 0.25 {
            if gb.grind_sfx_cooldown <= 0.0 {
                hands.push_sfx(MechanicSfx::GearGrind);
                gb.grind_sfx_cooldown = 0.65;
            }
            hands.notify(reason.clone());
            gb.last_grind_msg = Some(reason);
            gb.grind_flash_timer = 2.5;
            // Pop cleanly back out to neutral!
            sim.lever_gap = gap_above(sim.gear - 1);
            sim.gear = 0;
        } else {
            gb.last_grind_msg = Some(reason);
        }
    }

    if !(sim.running && sim.veh_speed.abs() > 0.3 && sim.gear != 0 && gb.pedal(sim.clutch) < 0.5) {
        return;
    }
    let (wheel, synchro) = gear_parts(sim.gear);

    // A worn synchroniser lets go of its gear, most readily off the throttle and over bumps.
    if let Some(synchro) = synchro {
        let bump = susp.as_ref().is_some_and(|s| {
            s.wheels.iter().any(|w| w.grounded && (w.compression - w.prev_compression).abs() > BUMP_PER_STEP)
        });
        let p = popout_per_second(gb.condition(synchro), sim.throttle < 0.1, bump);
        if p > 0.0 && gb.roll() < p * dt {
            sim.lever_gap = gap_above(sim.gear - 1);
            sim.gear = 0;
            hands.notify(LocKey::GearJumpsOut);
            hands.push_sfx(MechanicSfx::GearGrind);
            return;
        }
    }

    let load = (0.2 + sim.throttle * 0.8) * (1.0 + sim.mud_factor * 1.2);
    let dry = if gb.open_top() { 6.0 } else { 1.0 };
    // Without its retainer the input shaft's bearing takes the shaft's wobble.
    let loose_input = if gb.missing(RETAINER) { 4.0 } else { 1.0 };
    for (p, mut pc) in &mut cond_q {
        if !p.installed {
            continue;
        }
        let name = p.name.as_str();
        let rate = if Some(name) == wheel {
            0.00055
        } else if Some(name) == synchro {
            0.00065
        } else if name == "Part_Drive_Bearing_Front" {
            0.0002 * loose_input
        } else {
            continue;
        };
        pc.condition = (pc.condition - dt * rate * load * dry).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_does_not_go_in_behind_its_covers() {
        let with = |off: &'static [&str]| move |n: &str| Some(!off.contains(&n));
        let refused = install_blocker("Part_UMZ417_Flywheel", with(&["Part_UMZ417_Flywheel"]));
        let named = |names: &[&str]| Arg::List(names.iter().map(|&n| Arg::name(n)).collect());
        assert_eq!(refused, Some(LocKey::GearTakeOffFirst.with(named(&["Part_Drive_Bellhousing"]))));
        let piston = install_blocker("Part_UMZ417_Piston_1", with(&["Part_UMZ417_Piston_1"]));
        let either = named(&["Part_UMZ417_CylinderHead", "Part_UMZ417_OilPan"]);
        assert_eq!(piston, Some(LocKey::GearTakeOffOneOf.with(either)));
        let off = &["Part_UMZ417_Flywheel", "Part_Drive_Bellhousing"];
        assert_eq!(install_blocker("Part_UMZ417_Flywheel", with(off)), None);
        assert!(install_blocker("Part_UMZ417_RockerShaft", with(&["Part_UMZ417_RockerShaft"])).is_some());
        // A piston can still go in from below with the head on.
        let below = &["Part_UMZ417_Piston_1", "Part_UMZ417_OilPan"];
        assert_eq!(install_blocker("Part_UMZ417_Piston_1", with(below)), None);
    }

    #[test]
    fn fourth_gear_needs_its_own_gear() {
        assert!(GEARBOX_PARTS.contains(&"Part_Drive_Gear_4th"));
        assert!(GEARBOX_INTERNAL_PARTS.contains(&"Part_Drive_Gear_4th"));
        let mut gb = GearboxState::default();
        gb.installed_cache = GEARBOX_PARTS.iter().map(|&n| (n.to_owned(), (true, 1.0))).collect();
        assert_eq!(gb.check_gear_engage(4), Ok(()));
        for broken in [(false, 1.0), (true, 0.1)] {
            gb.installed_cache.insert("Part_Drive_Gear_4th".to_owned(), broken);
            let grinds = LocKey::GearGrinds.with(4_i8).with(Arg::name("Part_Drive_Gear_4th"));
            assert_eq!(gb.check_gear_engage(4), Err(grinds));
            assert_eq!(gb.check_gear_engage(3), Ok(()), "the other gears do not need it");
        }
    }

    fn whole() -> GearboxState {
        GearboxState { installed_cache: GEARBOX_PARTS.iter().map(|&n| (n.to_owned(), (true, 1.0))).collect(), ..default() }
    }

    #[test]
    fn each_gear_needs_its_shafts_bearings_wheel_and_synchro() {
        let core = [
            "Part_Drive_Gearbox_4Spd",
            "Part_Drive_InputShaft",
            "Part_Drive_CounterShaft",
            "Part_Drive_OutputShaft",
            "Part_Drive_Bearing_Front",
            "Part_Drive_Bearing_Rear",
        ];
        for gear in [-1_i8, 1, 2, 3, 4] {
            let (wheel, synchro) = gear_parts(gear);
            let needed: Vec<&str> = core.iter().copied().chain(wheel).chain(synchro).collect();
            for &part in GEARBOX_PARTS {
                for broken in [(false, 1.0), (true, 0.14)] {
                    let mut gb = whole();
                    gb.installed_cache.insert(part.to_owned(), broken);
                    assert_eq!(gb.check_gear_engage(gear).is_err(), needed.contains(&part), "gear {gear}, {part} {broken:?}");
                }
            }
            assert_eq!(whole().check_gear_engage(gear), Ok(()));
        }
    }

    #[test]
    fn it_comes_apart_from_the_outside_in_and_goes_back_the_other_way() {
        let mut off: Vec<&str> = Vec::new();
        let order: Vec<&str> = STRIP_ORDER.iter().flat_map(|rank| rank.iter().copied()).collect();
        for &part in &order {
            let state = |n: &str| Some(!off.contains(&n));
            assert_eq!(in_the_way(part, state), Vec::<&str>::new(), "{part} after {off:?}");
            off.push(part);
        }
        for &part in order.iter().rev() {
            assert_eq!(install_blocker(part, |n| Some(!off.contains(&n))), None, "{part} into {off:?}");
            off.retain(|&n| n != part);
        }
        // Out of turn, the message says what is still in front.
        let cover_off = |n: &str| Some(n != TOP_COVER);
        assert_eq!(
            in_the_way("Part_Drive_Gear_1st", cover_off),
            ["Part_Drive_Gearbox_FrontRetainer", "Part_Drive_InputShaft", "Part_Drive_Synchro_1_2", "Part_Drive_Synchro_3_4"],
        );
        assert_eq!(in_the_way(CASE, cover_off).len(), GEARBOX_PARTS.len() - 3, "all but the case, cover and bearing");
        let behind = install_blocker("Part_Drive_Gear_1st", |_| Some(true)).unwrap();
        assert_eq!(behind.key, LocKey::GearTakeOffFirst);
        assert!(matches!(&behind.args[..], [Arg::List(parts)] if parts.contains(&Arg::name(TOP_COVER))), "{behind:?}");
        // The box can be closed with a gear left out.
        assert_eq!(install_blocker(TOP_COVER, |n| Some(n != TOP_COVER && n != "Part_Drive_Gear_1st")), None);
    }

    #[test]
    fn a_gear_grinds_past_what_its_synchro_can_match() {
        assert_eq!(grind_limit(1.0, true), 200.0);
        assert_eq!(grind_limit(0.0, true), 40.0);
        assert_eq!(grind_limit(1.0, false), 15.0);
        assert!(!grinds(200.0, 0.0, 3.78, 1.0, true) && grinds(201.0, 0.0, 3.78, 1.0, true));
        // Matched revs go in without the clutch, mismatched ones do not.
        assert!(!grinds(100.0 * 2.52 + 14.0, 100.0, 2.52, 1.0, false));
        assert!(grinds(100.0 * 2.52 + 16.0, 100.0, 2.52, 1.0, false));
        // Reverse turns the other way: rolling forward it will not have it.
        assert!(grinds(0.0, 20.0, -3.60, 0.0, true));
    }

    #[test]
    fn a_worn_synchro_lets_go_more_often_off_the_throttle_and_over_bumps() {
        assert_eq!(popout_per_second(0.40, true, true), 0.0);
        assert_eq!(popout_per_second(1.0, true, true), 0.0);
        assert!((popout_per_second(0.20, false, false) - 0.125).abs() < 1e-6);
        assert!((popout_per_second(0.20, true, false) - 0.375).abs() < 1e-6);
        assert!((popout_per_second(0.0, true, true) - 1.25).abs() < 1e-6);
        let mut gb = whole();
        let mean = (0..10_000).map(|_| gb.roll()).sum::<f32>() / 10_000.0;
        assert!((mean - 0.5).abs() < 0.02, "{mean}");
    }

    #[test]
    fn without_the_throwout_bearing_the_pedal_does_nothing() {
        let mut gb = GearboxState::default();
        assert_eq!(gb.pedal(1.0), 1.0, "nothing is missing before the van has loaded");
        gb = whole();
        assert_eq!(gb.pedal(1.0), 1.0);
        gb.installed_cache.insert(THROWOUT.to_owned(), (false, 1.0));
        assert_eq!(gb.pedal(1.0), 0.0);
    }

    const CARRIERS_INNERMOST_FIRST: [&str; 4] = [
        "Part_Drive_Bearing_Front",
        "Part_Drive_Bearing_Rear",
        "Part_Drive_CounterShaft",
        "Part_Drive_OutputShaft",
    ];

    #[test]
    fn the_bearings_and_shafts_go_back_before_what_sits_on_them() {
        // The box stripped to its bare case.
        let bare = |n: &str| Some(n == CASE);
        let blocker = install_blocker("Part_Drive_InputShaft", bare).unwrap();
        let carriers = Arg::List(CARRIERS_INNERMOST_FIRST.map(Arg::name).to_vec());
        assert_eq!(blocker, LocKey::GearFitFirst.with(carriers));
        assert!(install_blocker(TOP_COVER, bare).is_some());
        assert!(install_blocker("Part_Drive_Bearing_Rear", bare).is_none());
        // A gear may be left out: the box closes without first.
        let no_first = |n: &str| Some(!matches!(n, "Part_Drive_Gear_1st" | TOP_COVER));
        assert!(install_blocker(TOP_COVER, no_first).is_none());
    }

    #[test]
    fn the_block_is_lifted_only_bare_and_unbolted() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let mut registry = BukhankaRegistry::default();
        let part = |world: &mut World, registry: &mut BukhankaRegistry, name: &str| {
            let fitted = DetachablePart {
                name: name.to_owned(),
                module: super::super::assets::VehicleModule::EngineUmz417,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg: 1.0,
                mount_parent: None,
                mount_local_tf: Transform::IDENTITY,
            };
            let e = world.spawn(fitted).id();
            registry.parts_by_name.insert(name.to_owned(), e);
            e
        };
        part(&mut world, &mut registry, ENGINE_BLOCK);
        let on_it: Vec<Entity> = ["Piston_1", "Piston_2", "OilPan"]
            .iter()
            .map(|n| part(&mut world, &mut registry, &format!("Part_UMZ417_{n}")))
            .collect();
        for stays in ["Radiator", "RadiatorHose_Lower", "HeadlightBulb_L", "FuelFilter"] {
            part(&mut world, &mut registry, &format!("Part_UMZ417_{stays}"));
        }
        let mut bolts = Vec::new();
        for name in [
            "Socket_Bolt_M10_EngMount_L",
            "Socket_Bolt_M10_Bellhousing_01",
            "Socket_Bolt_M10_Bell_01",
            "Socket_Bolt_M6_PushrodCover_01",
        ] {
            let socket = BoltSocket {
                name: name.to_owned(),
                wrench_mm: 17,
                tightness: 1.0,
                occupied: true,
                bolt_entity: None,
                rest_local_pos: Vec3::ZERO,
                rest_local_rot: Quat::IDENTITY,
                parent_part: None,
                is_wheel_lug: None,
                is_hose_clamp: false,
            };
            let e = world.spawn(socket).id();
            registry.sockets_by_name.insert(name.to_owned(), e);
            bolts.push(e);
        }
        world.insert_resource(registry);
        let lift = |world: &mut World| {
            world
                .run_system_once(
                    |parts: Query<&DetachablePart>,
                     bolts: Query<(&BoltSocket, Option<&Children>)>,
                     registry: Res<BukhankaRegistry>| {
                        check_removal_interlock(ENGINE_BLOCK, &parts, &bolts, &registry)
                    },
                )
                .unwrap()
        };
        let left = Arg::List(vec![Arg::name("Part_UMZ417_OilPan"), LocKey::GearPistons.with(2_usize).into()]);
        assert_eq!(lift(&mut world), Err(LocKey::GearStillOnEngine.with(3_usize).with(left)));
        for e in on_it {
            world.get_mut::<DetachablePart>(e).unwrap().installed = false;
        }
        assert_eq!(lift(&mut world), Err(LocKey::GearUndoBlockBolts.with(3_usize)));
        // The pushrod cover's screws may stay tight.
        for &e in &bolts[..3] {
            world.get_mut::<BoltSocket>(e).unwrap().tightness = 0.0;
        }
        assert_eq!(lift(&mut world), Ok(()));
    }

    #[test]
    fn a_long_list_of_engine_parts_is_cut_short() {
        let parts: Vec<String> =
            ["A", "B_1", "B_2", "C", "D", "E", "F", "G", "H"].iter().map(|n| format!("Part_UMZ417_{n}")).collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let one = |n: &str| Arg::name(format!("Part_UMZ417_{n}"));
        let two_b = LocKey::GearTimes.with(one("B_1")).with(2_usize).into();
        let shown = Arg::List(vec![one("A"), two_b, one("C"), one("D"), one("E"), one("F")]);
        let cut: Arg = LocKey::GearAndMore.with(shown).with(2_usize).into();
        assert_eq!(engine_list(&parts), cut);
    }

    #[test]
    fn nothing_of_the_engine_goes_back_in_mid_air() {
        let block_out = |n: &str| Some(n != ENGINE_BLOCK);
        assert_eq!(install_blocker("Part_UMZ417_Piston_1", block_out), Some(LocKey::GearFitBlockFirst.into()));
        assert_eq!(install_blocker("Part_UMZ417_RadiatorHose_Upper", block_out), None);
        assert_eq!(install_blocker(ENGINE_BLOCK, block_out), None);
    }

    #[test]
    fn the_belt_is_aimed_at_where_it_runs() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let spawn = |mut commands: Commands| {
            let me = Entity::PLACEHOLDER;
            spawn_assembly_socket(&mut commands, me, "Part_UMZ417_V_Belt".to_owned(), None, Transform::IDENTITY);
        };
        world.run_system_once(spawn).unwrap();
        let collider = world.query::<&Collider>().single(&world).unwrap().clone();
        let around = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        assert!((around.center().y - 0.81).abs() < 1e-3, "{}", around.center());
    }
}

