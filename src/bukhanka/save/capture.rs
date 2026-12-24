//! The running world read into a `SaveV1`. It changes nothing. A block whose resource or entity is
//! not there is left out, which a load takes from the world as it was born.

use std::collections::HashMap;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_atmos::time::TimeOfDay;
use bevy_atmos::weather::Weather;

use super::super::assets::{BoltSocket, BukhankaRoot, DetachablePart, HingePart};
use super::super::atmos_weather::{AtmosControlState, VanWetness};
use super::super::bolts::LooseFastener;
use super::super::cab_controls::CabControlsState;
use super::super::cargo::CargoLocked;
use super::super::detach::ClearOfVehicle;
use super::super::engine_sim::EngineSimState;
use super::super::environment::{GarageGate, GarageLightsState, WorkLampHook};
use super::super::flexible_wiring::{CABLE_COUNT, CableEnd, Harness, cable_id};
use super::super::fluids::{FluidContainer, SpillDecal, VehicleFluids};
use super::super::gearbox_sim::PartCondition;
use super::super::inventory::{HandsState, JackState, PhysicalItem, StorageContainer};
use super::super::mud::VanMud;
use super::super::orders::OrdersState;
use super::super::player::FirstPersonPlayer;
use super::super::shelf_items::{ShopState, SpawnedId};
use super::super::storage::Stowed;
use super::super::surface::SurfaceState;
use super::super::tire_physics::{TireState, Tyre};
use super::super::ui::tabs::map::SeenHazards;
use super::super::wrench::FittedSocket;
use super::dto::*;
use super::io::unix_now;

/// The one fluid container that is not a thing to pick up.
pub(super) const WASTE_DRUM: &str = "Garage_WasteDrum";

fn all<C: Component>(world: &mut World) -> Vec<Entity> {
    world.query_filtered::<Entity, With<C>>().iter(world).collect()
}

fn name_of(world: &World, entity: Entity) -> Option<String> {
    world.get::<Name>(entity).map(|name| name.to_string())
}

/// Where a loose thing, which is nobody's child, is.
fn pose_of(world: &World, entity: Entity) -> Pose {
    let at = world.get::<Transform>(entity).copied().unwrap_or_default();
    Pose::new(at.translation, at.rotation)
}

/// Where a body is by the physics, which what is drawn may lag behind; its `Transform` where the
/// physics has not placed it yet.
fn body_pose(world: &World, entity: Entity) -> Pose {
    let drawn = world.get::<Transform>(entity).copied().unwrap_or_default();
    let at = world.get::<Position>(entity).filter(|&&p| p != Position::PLACEHOLDER).map_or(drawn.translation, |p| p.0);
    let turn = world.get::<Rotation>(entity).filter(|&&r| r != Rotation::PLACEHOLDER).map_or(drawn.rotation, |r| r.0);
    Pose::new(at, turn)
}

/// What holds things other than a hand or a slot.
#[derive(Default)]
struct Holders {
    held: Vec<Entity>,
    /// Chains to the rim they are on.
    chains: HashMap<Entity, String>,
    funnel: Option<(Entity, Place)>,
    /// A socket to the ratchet it is on.
    ratchets: HashMap<Entity, String>,
}

/// The one place a thing is in. `ids` are the things' names in the save.
fn place_of(world: &World, thing: Entity, holders: &Holders, ids: &HashMap<Entity, String>) -> Place {
    if holders.held.contains(&thing) {
        return Place::Held;
    }
    if let Some(rim) = holders.chains.get(&thing) {
        return Place::Chains(rim.clone());
    }
    if let Some((_, filler)) = holders.funnel.as_ref().filter(|(funnel, _)| *funnel == thing) {
        return filler.clone();
    }
    if let Some(ratchet) = holders.ratchets.get(&thing) {
        return Place::Ratchet(ratchet.clone());
    }
    let item = world.get::<PhysicalItem>(thing);
    if let Some(container) = item.and_then(|i| i.stowed_in)
        && let Some(held) = world.get::<StorageContainer>(container)
        && let Some(slot) = world.get::<Stowed>(thing)
        && let Some(id) = ids.get(&container)
    {
        let order = held.stored_items.iter().position(|&e| e == thing).unwrap_or(held.stored_items.len());
        return Place::Stowed { container: id.clone(), slot: slot.slot as u32, order: order as u32 };
    }
    if let Some(hook) = item.and_then(|i| i.hung_on).and_then(|hook| name_of(world, hook)) {
        return Place::Hung(hook);
    }
    if let Some(locked) = world.get::<CargoLocked>(thing) {
        return Place::Cargo(Pose::new(locked.local.translation, locked.local.rotation));
    }
    // Only a jack stands: nothing else that is picked up is ever fixed to the world.
    if item.is_some_and(|i| i.kind.jack_kind().is_some()) && world.get::<RigidBody>(thing) == Some(&RigidBody::Static) {
        return Place::Stood(pose_of(world, thing));
    }
    Place::Loose { at: pose_of(world, thing), clear: world.get::<ClearOfVehicle>(thing).is_some() }
}

/// The whole game as it is now.
pub fn capture(world: &mut World) -> SaveV1 {
    let mut save = SaveV1 { version: VERSION, saved_at: unix_now(), ..default() };
    save.body_lifted = world.get_resource::<crate::bukhanka::body_lift::BodyLift>().is_some_and(|l| l.raised);
    let parts = all::<DetachablePart>(world);
    let things = all::<PhysicalItem>(world);

    // The names things go by, first: places refer to one another.
    let mut ids: HashMap<Entity, String> = HashMap::new();
    for &e in &things {
        let id = if let Some(part) = world.get::<DetachablePart>(e) {
            Some(part.name.clone())
        } else if world.get::<LooseFastener>(e).is_some() {
            // Numbered properly at the end.
            Some(format!("new:{e:?}"))
        } else {
            world.get::<SpawnedId>(e).map(|id| id.0.clone()).or_else(|| name_of(world, e))
        };
        match id {
            Some(id) => _ = ids.insert(e, id),
            None => warn!("save: a thing with no name is not saved"),
        }
    }

    let mut holders = Holders::default();
    let hands = world.get_resource::<HandsState>().map(|hands| {
        holders.held = [hands.main_hand, hands.off_hand, hands.worn_backpack].into_iter().flatten().collect();
        let id = |thing: Option<Entity>| thing.and_then(|e| ids.get(&e).cloned());
        HandsDto { main: id(hands.main_hand), off: id(hands.off_hand), worn: id(hands.worn_backpack) }
    });
    save.hands = hands;
    for &rim in &parts {
        if let Some(chains) = world.get::<TireState>(rim).and_then(|t| t.chains)
            && let Some(part) = world.get::<DetachablePart>(rim)
        {
            holders.chains.insert(chains, part.name.clone());
        }
    }
    holders.funnel = world
        .get_resource::<VehicleFluids>()
        .and_then(|f| f.funnel_at)
        .map(|(filler, funnel)| (funnel, Place::Filler(filler)));
    for &e in &things {
        if let (Some(fitted), Some(id)) = (world.get::<FittedSocket>(e), ids.get(&e)) {
            holders.ratchets.insert(fitted.socket, id.clone());
        }
    }

    for &e in &parts {
        let Some(part) = world.get::<DetachablePart>(e) else { continue };
        let dto = PartDto {
            installed: part.installed,
            condition: world.get::<PartCondition>(e).map(|c| c.condition),
            place: (!part.installed && ids.contains_key(&e)).then(|| place_of(world, e, &holders, &ids)),
        };
        save.parts.insert(part.name.clone(), dto);
    }

    for &e in &things {
        let Some(id) = ids.get(&e) else { continue };
        if world.get::<DetachablePart>(e).is_some() {
            continue;
        }
        let place = Some(place_of(world, e, &holders, &ids));
        if let Some(bolts) = world.get::<LooseFastener>(e) {
            save.loose_fasteners.insert(id.clone(), FastenerDto { size: bolts.size, count: bolts.count, place });
            continue;
        }
        let dto = ItemDto {
            node: name_of(world, e).unwrap_or_default(),
            place,
            condition: world.get::<PartCondition>(e).map(|c| c.condition),
            fluid: world.get::<FluidContainer>(e).map(|f| FluidDto { kind: f.kind, litres: f.liters }),
            tyre: world.get::<Tyre>(e).map(|&t| tyre_dto(t)),
            slots: world.get::<StorageContainer>(e).map_or(0, |c| c.slots.len() as u32),
        };
        if save.items.insert(id.clone(), dto).is_some() {
            warn!("save: two things are both {id}");
        }
    }

    for e in all::<BoltSocket>(world) {
        let Some(bolt) = world.get::<BoltSocket>(e) else { continue };
        save.bolts.insert(bolt.name.clone(), BoltDto { tightness: bolt.tightness, occupied: bolt.occupied });
    }

    if let Some(harness) = world.get_resource::<Harness>() {
        let end = |cable, end| harness.at(cable, end).map_or(WireEnd::Hanging, |t| WireEnd::On(t.to_owned()));
        for cable in 0..CABLE_COUNT {
            let dto = WireDto { a: end(cable, CableEnd::A), b: end(cable, CableEnd::B) };
            save.wires.insert(cable_id(cable).to_owned(), dto);
        }
    }

    for &e in &parts {
        if let (Some(tyre), Some(part)) = (world.get::<TireState>(e), world.get::<DetachablePart>(e)) {
            save.tires.insert(part.name.clone(), tyre_dto(tyre.tyre()));
        }
    }

    let puddles: Vec<PuddleDto> = world
        .query::<(&SpillDecal, &Transform)>()
        .iter(world)
        .map(|(spill, at)| PuddleDto {
            kind: spill.kind,
            litres: spill.litres,
            aspect: spill.aspect,
            pos: at.translation.to_array(),
            yaw: at.rotation.to_euler(EulerRot::YXZ).0,
        })
        .collect();
    save.puddles = puddles.into_iter().enumerate().map(|(n, p)| (format!("new:{n}"), p)).collect();

    if let Some(jacks) = world.get_resource::<JackState>() {
        for jack in &jacks.jacks {
            let Some(id) = ids.get(&jack.entity) else { continue };
            let dto = JackDto {
                corner: jack.placed_corner,
                axle: jack.lift_axle_pair,
                height: jack.lift_height,
                target: jack.lift_target,
                saddle: jack.saddle.map(|(at, rest)| SaddleDto { at: at.to_array(), rest }),
            };
            save.jacks.insert(id.clone(), dto);
        }
    }

    save.fluids = fluids(world);
    save.engine = world.get_resource::<EngineSimState>().map(engine);
    save.cab = cab(world);
    save.world = surroundings(world);
    save.orders = orders(world);
    save.player = player(world);
    let van = all::<BukhankaRoot>(world).first().copied();
    save.van = van.map(|van| body_pose(world, van));

    save.renumber();
    save
}

fn tyre_dto(tyre: Tyre) -> TyreDto {
    let Tyre { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear } = tyre;
    TyreDto { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear }
}

fn fluids(world: &mut World) -> Option<FluidsDto> {
    let drum = world
        .query::<(&Name, &FluidContainer)>()
        .iter(world)
        .find(|(name, _)| name.as_str() == WASTE_DRUM)
        .map_or(FluidDto { litres: 0.0, ..default() }, |(_, f)| FluidDto { kind: f.kind, litres: f.liters });
    let f = world.get_resource::<VehicleFluids>()?;
    Some(FluidsDto {
        oil_l: f.oil_liters,
        coolant_l: f.coolant_liters,
        fuel_left_l: f.fuel_left_liters,
        fuel_right_l: f.fuel_right_liters,
        valve: f.fuel_valve,
        boiled_off_l: f.boiled_off_l,
        waste_drum: drum,
    })
}

fn engine(sim: &EngineSimState) -> EngineDto {
    EngineDto {
        ignition_on: sim.ignition_on,
        running: sim.running,
        seized: sim.seized,
        choke: sim.choke,
        coolant_temp_c: sim.coolant_temp_c,
        battery_volts: sim.battery_volts,
        headlights_on: sim.headlights_on,
        gasket_heat_s: sim.gasket_heat_s,
        gear: sim.gear,
        lever_gap: sim.lever_gap,
        drive_mode: sim.drive_mode,
        handbrake: sim.handbrake,
        cabin_temp_c: sim.cabin_temp_c,
        windshield_frost: sim.windshield_frost,
    }
}

fn cab(world: &mut World) -> Option<CabDto> {
    let hinges = world.query::<(&Name, &HingePart)>().iter(world).map(|(n, h)| (n.to_string(), h.is_open)).collect();
    let cab = world.get_resource::<CabControlsState>()?;
    Some(CabDto {
        wiper_mode: cab.wiper_mode,
        heater_fan_on: cab.heater_fan_on,
        cabin_light_on: cab.cabin_light_on,
        doghouse_latched: cab.doghouse_latched,
        window_crank_l_turns: cab.window_crank_l_turns,
        window_crank_r_turns: cab.window_crank_r_turns,
        hinges,
    })
}

fn surroundings(world: &mut World) -> Option<WorldDto> {
    let gates = world.query::<(&Name, &GarageGate)>().iter(world).map(|(n, g)| (n.to_string(), g.is_open)).collect();
    let hooks = world.query_filtered::<&Name, With<WorkLampHook>>().iter(world).map(Name::to_string).collect();
    Some(WorldDto {
        hour: world.get_resource::<TimeOfDay>()?.hours,
        // The look's own sky is not a choice of the player's.
        weather: world.get_resource::<AtmosControlState>().filter(|a| a.weather_chosen).map(|a| a.preset),
        wetness: world.get_resource::<Weather>().map_or(0.0, |w| w.wetness),
        snow_depth: world.get_resource::<SurfaceState>().map_or(0.0, |s| s.snow_depth),
        van_wetness: world.get_resource::<VanWetness>().map_or(0.0, |w| w.0),
        van_mud: world.get_resource::<VanMud>().map_or(0.0, |m| m.0),
        garage_lights: world.get_resource::<GarageLightsState>().is_none_or(|l| l.on),
        gates,
        hooks,
        hazards_seen: world.get_resource::<SeenHazards>().map_or_else(Vec::new, |s| s.0.clone()),
    })
}

fn orders(world: &World) -> Option<OrdersDto> {
    let orders = world.get_resource::<OrdersState>()?;
    Some(OrdersDto {
        money_uah: orders.money_uah,
        completed: orders.completed,
        failed: orders.failed,
        next_job_in: orders.next_job_in,
        time_left_s: orders.active.as_ref().map(|job| job.time_left_s),
        bought: world.get_resource::<ShopState>().map_or(0, |shop| shop.bought),
    })
}

fn player(world: &mut World) -> Option<PlayerDto> {
    let entity = *all::<FirstPersonPlayer>(world).first()?;
    let pos = body_pose(world, entity).pos;
    let player = world.get::<FirstPersonPlayer>(entity)?;
    Some(PlayerDto {
        pos,
        yaw: player.yaw,
        pitch: player.pitch,
        in_cab: world.get_resource::<EngineSimState>().is_some_and(|sim| sim.driving_mode),
        crouching: player.crouching,
    })
}
