use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::HashMap;

use super::assets::{BoltSocket, BukhankaRegistry, DetachablePart};
use super::engine_sim::EngineSimState;
use super::inventory::{HandsState, MechanicSfx};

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

/// Live mechanical health and gear-shift grind diagnostics of the 4-speed gearbox.
#[derive(Resource, Default, Debug, Clone)]
pub struct GearboxState {
    pub last_grind_msg: String,
    pub grind_flash_timer: f32,
    pub grind_sfx_cooldown: f32,
    /// Cached snapshot of installed + condition for every gearbox & consumable part.
    pub installed_cache: HashMap<String, (bool, f32)>,
}

impl GearboxState {
    pub fn part_ok(&self, name: &str, min_cond: f32) -> bool {
        self.installed_cache
            .get(name)
            .is_some_and(|&(inst, cond)| inst && cond >= min_cond)
    }

    pub fn part_installed(&self, name: &str) -> bool {
        self.installed_cache
            .get(name)
            .is_some_and(|&(inst, _)| inst)
    }

    /// Returns `Ok(())` if the requested gear (`-1`, `0`, `1..=4`) can physically engage,
    /// otherwise returns an exact mechanical failure message describing the missing/broken part.
    pub fn check_gear_engage(&self, gear: i8) -> Result<(), String> {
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
            if !self.part_ok(core, 0.12) {
                return Err(format!("Gearbox GRINDS — missing/broken {core}!"));
            }
        }
        match gear {
            -1 => {
                if !self.part_ok("Part_Drive_Gear_Reverse", 0.15) {
                    return Err("Reverse GRINDS — Gear_Reverse missing or stripped!".to_owned());
                }
            }
            1 => {
                if !self.part_ok("Part_Drive_Gear_1st", 0.15) {
                    return Err("1st gear GRINDS — Gear_1st missing or stripped!".to_owned());
                }
                if !self.part_ok("Part_Drive_Synchro_1_2", 0.15) {
                    return Err("1st gear POPS OUT — Synchro_1_2 missing or worn!".to_owned());
                }
            }
            2 => {
                if !self.part_ok("Part_Drive_Gear_2nd", 0.15) {
                    return Err("2nd gear GRINDS — Gear_2nd missing or stripped!".to_owned());
                }
                if !self.part_ok("Part_Drive_Synchro_1_2", 0.15) {
                    return Err("2nd gear POPS OUT — Synchro_1_2 missing or worn!".to_owned());
                }
            }
            3 => {
                if !self.part_ok("Part_Drive_Gear_3rd", 0.15) {
                    return Err("3rd gear GRINDS — Gear_3rd missing or stripped!".to_owned());
                }
                if !self.part_ok("Part_Drive_Synchro_3_4", 0.15) {
                    return Err("3rd gear POPS OUT — Synchro_3_4 missing or worn!".to_owned());
                }
            }
            4 => {
                if !self.part_ok("Part_Drive_Gear_4th", 0.15) {
                    return Err("4th gear GRINDS — Gear_4th missing or stripped!".to_owned());
                }
                if !self.part_ok("Part_Drive_Synchro_3_4", 0.15) {
                    return Err("4th gear POPS OUT — Synchro_3_4 missing or worn!".to_owned());
                }
            }
            _ => {}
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
) -> Result<(), String> {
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

    // A tyre is levered off a wheel that lies on the ground.
    if super::wheels::is_tyre(part_name) && installed(&super::wheels::rim_of(part_name)) {
        return Err("Take the wheel off first: the tyre comes off its rim on the ground.".to_owned());
    }

    // Air Filter assembly order: Wingnut -> Lid -> Element -> Base.
    if part_name == "Part_UMZ417_AirFilter_Lid" && installed("Part_UMZ417_AirFilter_Wingnut") {
        return Err("Unscrew & remove Air Filter Wingnut first!".to_owned());
    }
    if part_name == "Part_UMZ417_AirFilter_Element" && installed("Part_UMZ417_AirFilter_Lid") {
        return Err("Remove Air Filter Lid first!".to_owned());
    }
    if part_name == "Part_UMZ417_AirFilter_Base" && installed("Part_UMZ417_AirFilter_Element") {
        return Err("Pull out pleated Air Filter Element first!".to_owned());
    }

    // Distributor order: Cap -> Rotor.
    if part_name == "Part_UMZ417_DistributorRotor" && installed("Part_UMZ417_DistributorCap") {
        return Err("Remove Distributor Cap first!".to_owned());
    }

    // Oil filter order: spin-on Cartridge -> Housing (4x M8 flange bolts).
    if part_name == "Part_UMZ417_OilFilterHousing" && installed("Part_UMZ417_OilFilter_Cartridge") {
        return Err("Unscrew Oil Filter Cartridge first (use Oil Filter Wrench)!".to_owned());
    }

    // Gearbox order: GBTop bolts -> TopCover -> internal shafts/gears/synchros/bearings;
    // GBRet bolts -> FrontRetainer -> ThrowoutBearing.
    if part_name == "Part_Drive_Gearbox_TopCover" {
        let tight = bolts_tight("GBTop");
        if tight > 0 {
            return Err(format!("Unbolt {tight} gearbox top-cover M8 bolts first (13mm)!"));
        }
    }
    if part_name == "Part_Drive_Gearbox_FrontRetainer" {
        let tight = bolts_tight("GBRet");
        if tight > 0 {
            return Err(format!("Unbolt {tight} front retainer M8 bolts first (13mm)!"));
        }
    }
    if GEARBOX_INTERNAL_PARTS.contains(&part_name) && installed("Part_Drive_Gearbox_TopCover") {
        return Err("Unbolt & lift Gearbox Top Cover first to access internals!".to_owned());
    }
    if part_name == "Part_Drive_Gearbox_4Spd" && installed("Part_Drive_Gearbox_TopCover") {
        return Err("Unbolt Gearbox Top Cover & internal shafts before pulling case!".to_owned());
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
    let mut out: Vec<Entity> = req_bolts
        .iter()
        .copied()
        .filter(|e| bolts_q.get(*e).is_ok_and(|(b, _)| b.tightness >= 0.05))
        .collect();
    let prefix = match part_name {
        "Part_Drive_Gearbox_TopCover" => Some("GBTop"),
        "Part_Drive_Gearbox_FrontRetainer" => Some("GBRet"),
        _ => None,
    };
    if let Some(pref) = prefix {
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
            Collider::sphere(r),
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
            gb.last_grind_msg = reason;
            gb.grind_flash_timer = 2.5;
            // Pop cleanly back out to neutral!
            sim.gear = 0;
        } else {
            gb.last_grind_msg = reason;
        }
    }

    // Gradual realistic wear on engaged gear/synchro while driving (and extra wear if shifting without clutch!).
    if sim.running && sim.veh_speed.abs() > 0.3 && sim.gear != 0 {
        let load = (0.2 + sim.throttle * 0.8) * (1.0 + sim.mud_factor * 1.2);
        let active_gear_name = match sim.gear {
            -1 => "Part_Drive_Gear_Reverse",
            1 => "Part_Drive_Gear_1st",
            2 => "Part_Drive_Gear_2nd",
            3 => "Part_Drive_Gear_3rd",
            4 => "Part_Drive_Gear_4th",
            _ => "",
        };
        let active_synchro = match sim.gear {
            1 | 2 => "Part_Drive_Synchro_1_2",
            3 | 4 => "Part_Drive_Synchro_3_4",
            _ => "",
        };
        for (p, mut pc) in &mut cond_q {
            if !p.installed {
                continue;
            }
            if p.name == active_gear_name {
                pc.condition = (pc.condition - dt * 0.00055 * load).max(0.0);
            } else if p.name == active_synchro {
                let clutch_penalty = if sim.clutch < 0.2 { 1.8 } else { 0.4 };
                pc.condition = (pc.condition - dt * 0.00065 * load * clutch_penalty).max(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourth_gear_needs_its_own_gear() {
        assert!(GEARBOX_PARTS.contains(&"Part_Drive_Gear_4th"));
        assert!(GEARBOX_INTERNAL_PARTS.contains(&"Part_Drive_Gear_4th"));
        let mut gb = GearboxState::default();
        gb.installed_cache = GEARBOX_PARTS.iter().map(|&n| (n.to_owned(), (true, 1.0))).collect();
        assert_eq!(gb.check_gear_engage(4), Ok(()));
        for broken in [(false, 1.0), (true, 0.1)] {
            gb.installed_cache.insert("Part_Drive_Gear_4th".to_owned(), broken);
            assert!(gb.check_gear_engage(4).is_err_and(|e| e.contains("Gear_4th")));
            assert_eq!(gb.check_gear_engage(3), Ok(()), "the other gears do not need it");
        }
    }
}
