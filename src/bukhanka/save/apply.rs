//! A save put into the running world. `strip` takes apart whatever holds one thing to another and
//! removes what only this game made; `order` asks for what the save brings with it; `apply`, once
//! that is there, sets everything the save says, whatever the world looked like before. The save is
//! one `merge` made: every name the world knows is in it, and its places agree with one another.
//!
//! Each step needs the one before it to have reached the world, so they run one at a time with the
//! whole world in hand (`load`).

use std::collections::HashMap;

use avian3d::prelude::*;
use bevy::ecs::system::{RunSystemError, SystemInput, SystemParam};
use bevy::prelude::*;
use bevy_atmos::weather::Weather;
use bevy_atmos::{AtmosLevel, AtmosSettings, knobs};

use super::super::assets::{
    BoltSocket, BukhankaRegistry, DetachablePart, FastenerLibrary, HingeKind, HingePart, ParsedColliderProxy,
    WorkshopSpawnQueue,
};
use super::super::atmos_weather::{
    AtmosControlState, VanWetness, WeatherPreset, apply_weather_preset, restore_look, set_hour,
};
use super::super::bolts::{LooseFastener, spawn_fastener};
use super::super::cab_controls::CabControlsState;
use super::super::cargo::{CargoLocked, lock_cargo, unlock_cargo};
use super::super::detach::{
    ClearOfVehicle, DetachWorld, HullSources, Released, detach_part, let_go, loose_layers,
};
use super::super::drivetrain::DrivetrainState;
use super::super::engine_sim::EngineSimState;
use super::super::environment::{GarageGate, GarageLightsState, WorkLampHook};
use super::super::flexible_wiring::{CABLE_COUNT, CableEnd, Harness, HeldCable, cable_id, terminal_name};
use super::super::fluids::{
    DipstickFilm, FUNNEL_STEM_M, FluidAssets, FluidContainer, FluidDroplet, FluidServicePoint, Slick, SpillDecal,
    VehicleFluids, spawn_puddle,
};
use super::super::gearbox_sim::{PartAssemblySocket, PartCondition, spawn_assembly_socket};
use super::super::hands::{Dragged, let_go_of_drag};
use super::super::impact_audio::{LastMotion, QuietFor};
use super::super::inventory::{
    ENGINE_DOGHOUSE_LIFT_M, HandsState, InteractionTarget, JackState, PhysicalItem, SimLayer, StorageContainer,
    hang_point, held_body, hung_body, mount_part, show_socket, stood_body, wrap_chains,
};
use super::super::messages::{PartDetached, PartInstalled};
use super::super::mud::VanMud;
use super::super::orders::{OrdersState, make_order};
use super::super::player::put_player;
use super::super::settings::GameSettings;
use super::super::shelf_items::{ShopDisplay, ShopState, SpawnedId, deliver};
use super::super::socket_behaviour::RemainingBoltsHighlight;
use super::super::storage::{Stowed, bounds, slot_pose, stow};
use super::super::surface::SurfaceState;
use super::super::suspension_physics::SuspensionState;
use super::super::tire_physics::{TireState, Tyre};
use super::super::ui::tabs::map::SeenHazards;
use super::super::vehicle_mass::VehicleMassReadout;
use super::super::wrench::{FittedSocket, ToolAnchors, bolt_mesh_pose, drop_socket, fit_socket};
use super::capture::WASTE_DRUM;
use super::dto::*;

/// What the save brings with it that the world is not born with: bought things and loose bolts, by
/// their names in the save.
#[derive(Debug, Default)]
pub struct Made(HashMap<String, Entity>);

/// Runs one step of the work. A step that cannot run is said, not passed over: what it was to set
/// is missing from the world.
fn run<I, O, M>(
    world: &mut World,
    system: impl IntoSystem<I, O, M> + 'static,
    input: I::Inner<'_>,
    warnings: &mut Vec<String>,
) -> Option<O>
where
    I: SystemInput + 'static,
    O: 'static,
{
    match world.run_system_cached_with(system, input) {
        Ok(out) => Some(out),
        Err(error) => {
            warnings.push(format!("not restored: {}", RunSystemError::from(error)));
            None
        }
    }
}

fn all<C: Component>(world: &mut World) -> Vec<Entity> {
    world.query_filtered::<Entity, With<C>>().iter(world).collect()
}

/// Empties the hands, the bag, the hooks and everything else that holds a thing, and removes what
/// was made in play: what is left can be put anywhere.
pub fn strip(world: &mut World) -> Vec<String> {
    let mut warnings = Vec::new();
    run(world, empty_hands, (), &mut warnings);
    run(world, take_sockets_off, (), &mut warnings);
    run(world, unpack, (), &mut warnings);
    let made: Vec<Entity> = [
        all::<LooseFastener>(world),
        all::<SpawnedId>(world),
        all::<PartAssemblySocket>(world),
        all::<SpillDecal>(world),
        all::<FluidDroplet>(world),
    ]
    .concat();
    for entity in made {
        if let Some(mut jacks) = world.get_resource_mut::<JackState>() {
            jacks.jacks.retain(|jack| jack.entity != entity);
        }
        world.despawn(entity);
    }
    warnings
}

fn empty_hands(
    mut commands: Commands,
    hands: Option<ResMut<HandsState>>,
    cable: Option<ResMut<HeldCable>>,
    target: Option<ResMut<InteractionTarget>>,
    highlight: Option<ResMut<RemainingBoltsHighlight>>,
) {
    if let Some(mut hands) = hands {
        let_go_of_drag(&mut commands, &mut hands);
        *hands = HandsState::default();
    }
    if let Some(mut cable) = cable {
        *cable = HeldCable::default();
    }
    if let Some(mut target) = target {
        *target = InteractionTarget::default();
    }
    if let Some(mut highlight) = highlight {
        *highlight = RemainingBoltsHighlight::default();
    }
}

fn take_sockets_off(
    mut commands: Commands,
    mut ratchets: Query<(Entity, &FittedSocket, &mut ToolAnchors, &Transform)>,
    mut items: Query<&mut PhysicalItem>,
) {
    for (ratchet, &fitted, mut anchors, &at) in &mut ratchets {
        if let Ok([mut tool, mut part]) = items.get_many_mut([ratchet, fitted.socket]) {
            drop_socket(&mut commands, (ratchet, &mut tool, &mut anchors, fitted), &mut part, at);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn unpack(
    mut commands: Commands,
    mut items: Query<(Entity, &mut PhysicalItem, Has<Stowed>)>,
    mut containers: Query<&mut StorageContainer>,
    mut hooks: Query<&mut WorkLampHook>,
    mut rims: Query<&mut TireState>,
    cargo: Query<(Entity, &CargoLocked, &GlobalTransform)>,
    fluids: Option<ResMut<VehicleFluids>>,
    jacks: Option<ResMut<JackState>>,
) {
    for (entity, mut item, stowed) in &mut items {
        if stowed || item.stowed_in.is_some() || item.hung_on.is_some() {
            (item.stowed_in, item.hung_on) = (None, None);
            commands.entity(entity).remove::<(ChildOf, Stowed)>();
        }
    }
    for mut container in &mut containers {
        container.stored_items.clear();
    }
    for mut hook in &mut hooks {
        hook.occupied = None;
    }
    for mut rim in &mut rims {
        if let Some(chains) = rim.chains.take() {
            commands.entity(chains).insert(Visibility::Inherited);
            commands.entity(chains).remove_recursive::<Children, ColliderDisabled>();
        }
    }
    for (entity, locked, at) in &cargo {
        unlock_cargo(&mut commands, entity, locked, at, Vec3::ZERO);
    }
    if let Some(mut fluids) = fluids {
        fluids.funnel_at = None;
    }
    if let Some(mut jacks) = jacks {
        jacks.jacks.iter_mut().for_each(|jack| jack.release());
    }
}

/// What a save brings that has to be made before it can be put anywhere.
struct Order {
    bolts: Vec<(String, u8, u8)>,
    /// Bought things: id and the shelf's node.
    bought: Vec<(String, String)>,
}

/// Asks for the bought things and the loose bolts of the save. The bought ones go through the
/// workshop's queue and are real a frame or more later (`ready`).
pub fn order(world: &mut World, save: &SaveV1) -> (Made, Vec<String>) {
    let mut warnings = Vec::new();
    let order = Order {
        bolts: save.loose_fasteners.iter().map(|(id, f)| (id.clone(), f.size, f.count)).collect(),
        bought: save
            .items
            .iter()
            .filter(|(id, _)| id.starts_with(SPAWNED))
            .map(|(id, item)| (id.clone(), item.node.clone()))
            .collect(),
    };
    let mut made = Made::default();
    if !order.bolts.is_empty() {
        made.0.extend(run(world, make_bolts, order.bolts, &mut warnings).unwrap_or_default());
    }
    if !order.bought.is_empty() {
        let (bought, missing) = run(world, buy, order.bought, &mut warnings).unwrap_or_default();
        made.0.extend(bought);
        warnings.extend(missing.into_iter().map(|id| format!("{id}: the shelf has nothing to make it from")));
    }
    (made, warnings)
}

fn make_bolts(
    In(bolts): In<Vec<(String, u8, u8)>>,
    mut commands: Commands,
    library: Res<FastenerLibrary>,
    meshes: Res<Assets<Mesh>>,
) -> Vec<(String, Entity)> {
    bolts
        .into_iter()
        .map(|(id, size, count)| {
            let entity = spawn_fastener(&mut commands, &library, &meshes, size, Transform::default(), Vec3::ZERO);
            let stack = LooseFastener { size, count };
            commands.entity(entity).insert((stack.item(), Mass(stack.mass_kg()), stack));
            (id, entity)
        })
        .collect()
}

type Bought = (Vec<(String, Entity)>, Vec<String>);

fn buy(
    In(bought): In<Vec<(String, String)>>,
    mut commands: Commands,
    mut queue: ResMut<WorkshopSpawnQueue>,
    mut shop: ResMut<ShopState>,
    displays: Query<(&ShopDisplay, &Children)>,
) -> Bought {
    let (mut made, mut missing) = (Vec::new(), Vec::new());
    for (id, node) in bought {
        let Some((display, models)) = displays.iter().find(|(display, _)| display.node == node) else {
            missing.push(id);
            continue;
        };
        deliver(&mut commands, &mut queue, &mut shop, display, models.iter(), Vec3::Y);
        let Some(&(_, entity)) = queue.entities.last() else { continue };
        // The name it had, not the next number.
        commands.entity(entity).insert(SpawnedId(id.clone()));
        made.push((id, entity));
    }
    (made, missing)
}

/// Whether everything `order` asked for is in the world.
pub fn ready(world: &World, made: &Made) -> bool {
    world.get_resource::<WorkshopSpawnQueue>().is_none_or(|q| q.entities.is_empty())
        && made.0.values().all(|&e| world.get::<PhysicalItem>(e).is_some())
}

/// Sets the world to the save. Returns what could not be.
pub fn apply(world: &mut World, save: &SaveV1, made: &Made) -> Vec<String> {
    let mut warnings = Vec::new();
    // What never became a thing is taken out again, not left half made.
    let mut things: HashMap<String, Entity> = HashMap::new();
    for (id, &entity) in &made.0 {
        if world.get::<PhysicalItem>(entity).is_some() {
            things.insert(id.clone(), entity);
        } else {
            warnings.push(format!("{id}: was not made in time"));
            if let Ok(half) = world.get_entity_mut(entity) {
                half.despawn();
            }
        }
    }

    // A stick that is out was wetted from the old world's sump while the load waited: wiped, so
    // that it is drawn anew from the saved one. First, so that the hull it is given has no film.
    for film in all::<DipstickFilm>(world) {
        world.despawn(film);
    }

    // The van first: what rides in it and the point over each jack are given in its frame.
    let root = world.get_resource::<BukhankaRegistry>().and_then(|r| r.root);
    if let (Some(pose), Some(root)) = (save.van, root) {
        place_van(world, root, pose);
    }

    let parts = restore_parts(world, save, &mut warnings);
    let others: Vec<(String, Entity)> = world
        .query_filtered::<(&Name, Entity), (With<PhysicalItem>, Without<DetachablePart>, Without<LooseFastener>, Without<SpawnedId>)>()
        .iter(world)
        .map(|(name, entity)| (name.to_string(), entity))
        .collect();
    things.extend(others);
    things.extend(parts.iter().map(|(name, &entity)| (name.clone(), entity)));

    for (name, dto) in &save.parts {
        set_condition(world, parts.get(name), dto.condition);
    }
    for (id, dto) in &save.items {
        let Some(&entity) = things.get(id) else {
            warnings.push(format!("{id}: not in the world"));
            continue;
        };
        set_condition(world, Some(&entity), dto.condition);
        if let Some(fluid) = &dto.fluid
            && let Some(mut held) = world.get_mut::<FluidContainer>(entity)
        {
            (held.kind, held.liters) = (fluid.kind, fluid.litres);
        }
        if let Some(tyre) = &dto.tyre {
            world.entity_mut(entity).insert(tyre_of(tyre));
        }
    }
    for (name, dto) in &save.tires {
        if let Some(mut rim) = parts.get(name).and_then(|&e| world.get_mut::<TireState>(e)) {
            rim.set_tyre(tyre_of(dto));
        }
    }
    run(world, set_bolts, save.bolts.iter().map(|(n, b)| (n.clone(), b.clone())).collect(), &mut warnings);
    set_wires(world, save, &mut warnings);
    set_fluids(world, save, &mut warnings);
    set_cab(world, save, &mut warnings);
    if let Some(mut lift) = world.get_resource_mut::<crate::bukhanka::body_lift::BodyLift>() {
        lift.raised = save.body_lifted;
    }

    place_things(world, save, root, &things, &mut warnings);
    set_jacks(world, save, &things, &mut warnings);
    set_hands(world, save, &things);
    set_engine(world, save);
    set_surroundings(world, save, &mut warnings);
    set_orders(world, save);
    if let Some(player) = &save.player {
        let veh_yaw = save.van.map_or(0.0, |van| van.rotation().to_euler(EulerRot::YXZ).0);
        put_player(world, player, veh_yaw);
    }

    // Nothing of the springs, the clutch or the load on them is carried over.
    if let Some(mut suspension) = world.get_resource_mut::<SuspensionState>() {
        *suspension = default();
    }
    if let Some(mut drivetrain) = world.get_resource_mut::<DrivetrainState>() {
        *drivetrain = default();
    }
    if let Some(mut mass) = world.get_resource_mut::<VehicleMassReadout>() {
        mass.dirty_timer = 0.0;
    }
    warnings
}

fn place_van(world: &mut World, root: Entity, pose: Pose) {
    let Ok(mut van) = world.get_entity_mut(root) else { return };
    let (at, turn) = (pose.translation(), pose.rotation());
    if let Some(mut drawn) = van.get_mut::<Transform>() {
        (drawn.translation, drawn.rotation) = (at, turn);
    }
    van.insert((Position(at), Rotation(turn), LinearVelocity::ZERO, AngularVelocity::ZERO));
}

/// Mounts the parts that are on the van in the save and takes off the others. Returns every part
/// by name.
fn restore_parts(world: &mut World, save: &SaveV1, warnings: &mut Vec<String>) -> HashMap<String, Entity> {
    let mut parts = HashMap::new();
    let mut mount = Vec::new();
    let mut off = Vec::new();
    let found: Vec<(Entity, String, bool)> = world
        .query::<(Entity, &DetachablePart)>()
        .iter(world)
        .map(|(e, p)| (e, p.name.clone(), p.installed))
        .collect();
    for (entity, name, installed) in found {
        parts.insert(name.clone(), entity);
        let Some(dto) = save.parts.get(&name) else { continue };
        if !dto.installed {
            // How many parts it sits on: what sits on another comes off first.
            let mut depth = 0;
            let mut on = world.get::<DetachablePart>(entity).and_then(|p| p.mount_parent);
            while let Some(part) = on.and_then(|e| world.get::<DetachablePart>(e)) {
                depth += 1;
                on = part.mount_parent;
            }
            let at = dto.place.as_ref().and_then(Place::pose).map(Pose::transform);
            let at = at.or_else(|| world.get::<Transform>(entity).copied()).unwrap_or_default();
            off.push((depth, entity, at, name));
        } else if !installed {
            mount.push(entity);
        }
    }
    if !mount.is_empty() {
        run(world, mount_parts, mount, warnings);
    }
    off.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.3.cmp(&b.3)));
    for (_, entity, at, name) in off {
        // The covers of a dropped axle stay in sight on it.
        let hide = !name.starts_with("Part_Axle_");
        if run(world, take_off, (entity, at, hide), warnings) != Some(true) {
            warnings.push(format!("{name}: could not be taken off"));
        }
    }
    parts
}

fn mount_parts(
    In(mounted): In<Vec<Entity>>,
    mut commands: Commands,
    mut parts: Query<&mut DetachablePart>,
    mut installed: MessageWriter<PartInstalled>,
    proxies: Query<&ChildOf, With<ParsedColliderProxy>>,
) {
    for entity in mounted {
        let Ok(mut part) = parts.get_mut(entity) else { continue };
        part.installed = true;
        installed.write(PartInstalled { part: entity, name: part.name.clone() });
        let proxied = proxies.iter().any(|c| c.parent() == entity);
        mount_part(&mut commands, entity, part.mount_parent, part.mount_local_tf, proxied);
        for &socket in &part.required_bolts {
            show_socket(&mut commands, socket);
        }
    }
}

/// What `detach_part` writes to; the two share the world's lifetime.
#[derive(SystemParam)]
struct Detaching<'w, 's> {
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
}

fn take_off(
    In((entity, at, hide)): In<(Entity, Transform, bool)>,
    mut commands: Commands,
    mut off: Detaching,
    hulls: HullSources,
) -> bool {
    let Ok((name, parent, mount)) = off.parts.get(entity).map(|p| (p.name.clone(), p.mount_parent, p.mount_local_tf))
    else {
        return false;
    };
    let world = DetachWorld { parts: &mut off.parts, detached: &mut off.detached };
    if detach_part(&mut commands, world, &hulls, entity, at, hide).is_none() {
        return false;
    }
    spawn_assembly_socket(&mut commands, entity, name, parent, mount);
    true
}

fn set_condition(world: &mut World, entity: Option<&Entity>, condition: Option<f32>) {
    if let (Some(&entity), Some(condition)) = (entity, condition)
        && let Some(mut wear) = world.get_mut::<PartCondition>(entity)
    {
        wear.condition = condition;
    }
}

fn tyre_of(dto: &TyreDto) -> Tyre {
    let TyreDto { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear } = *dto;
    Tyre { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear }
}

fn set_bolts(
    In(saved): In<HashMap<String, BoltDto>>,
    mut sockets: Query<&mut BoltSocket>,
    mut meshes: Query<(&mut Transform, &mut Visibility)>,
) {
    for mut bolt in &mut sockets {
        let Some(dto) = saved.get(&bolt.name) else { continue };
        (bolt.tightness, bolt.occupied) = (dto.tightness, dto.occupied);
        if let Some(mesh) = bolt.bolt_entity
            && let Ok((mut at, mut visibility)) = meshes.get_mut(mesh)
        {
            let pose = bolt_mesh_pose(&bolt, bolt.tightness);
            (at.translation, at.rotation) = (pose.translation, pose.rotation);
            *visibility = if bolt.occupied { Visibility::Inherited } else { Visibility::Hidden };
        }
    }
}

fn set_wires(world: &mut World, save: &SaveV1, warnings: &mut Vec<String>) {
    let Some(mut harness) = world.get_resource_mut::<Harness>() else { return };
    for cable in 0..CABLE_COUNT {
        let Some(wire) = save.wires.get(cable_id(cable)) else { continue };
        let was = [harness.at(cable, CableEnd::A), harness.at(cable, CableEnd::B)];
        let mut end = |saved: &WireEnd, was: Option<&'static str>| match saved {
            WireEnd::Hanging => None,
            WireEnd::Unsaid => was,
            WireEnd::On(terminal) => terminal_name(terminal).or_else(|| {
                warnings.push(format!("{}: no terminal {terminal}", cable_id(cable)));
                was
            }),
        };
        harness.set(cable, [end(&wire.a, was[0]), end(&wire.b, was[1])]);
    }
}

fn set_fluids(world: &mut World, save: &SaveV1, warnings: &mut Vec<String>) {
    if let Some(saved) = &save.fluids {
        if let Some(mut f) = world.get_resource_mut::<VehicleFluids>() {
            (f.oil_liters, f.coolant_liters) = (saved.oil_l, saved.coolant_l);
            (f.fuel_left_liters, f.fuel_right_liters) = (saved.fuel_left_l, saved.fuel_right_l);
            (f.fuel_valve, f.boiled_off_l) = (saved.valve, saved.boiled_off_l);
            (f.pouring_active, f.dripping) = (false, [0.0; 4]);
        }
        let mut drums = world.query::<(&Name, &mut FluidContainer)>();
        for (name, mut drum) in drums.iter_mut(world) {
            if name.as_str() == WASTE_DRUM {
                (drum.kind, drum.liters) = (saved.waste_drum.kind, saved.waste_drum.litres);
            }
        }
    }
    if !save.puddles.is_empty() {
        let slicks = save.puddles.values().cloned().collect();
        run(world, spill, slicks, warnings);
    }
}

fn spill(In(puddles): In<Vec<PuddleDto>>, mut commands: Commands, assets: Res<FluidAssets>, time: Res<Time>) {
    for (id, p) in puddles.into_iter().enumerate() {
        let slick = Slick { kind: p.kind, litres: p.litres, aspect: p.aspect, at: Vec3::from_array(p.pos), yaw: p.yaw };
        spawn_puddle(&mut commands, &assets, slick, id as u32, time.elapsed_secs());
    }
}

fn set_cab(world: &mut World, save: &SaveV1, warnings: &mut Vec<String>) {
    let Some(saved) = &save.cab else { return };
    if let Some(mut cab) = world.get_resource_mut::<CabControlsState>() {
        cab.wiper_mode = saved.wiper_mode;
        (cab.wiper_phase, cab.wiper_wait_s, cab.key_hold_start) = (0.0, 0.0, false);
        (cab.heater_fan_on, cab.cabin_light_on) = (saved.heater_fan_on, saved.cabin_light_on);
        cab.doghouse_latched = saved.doghouse_latched;
        cab.window_crank_l_turns = saved.window_crank_l_turns;
        cab.window_crank_r_turns = saved.window_crank_r_turns;
    }
    run(world, set_hinges, saved.hinges.iter().map(|(n, &open)| (n.clone(), open)).collect(), warnings);
}

/// Doors and lids, at once where the save has them.
fn set_hinges(
    In(saved): In<HashMap<String, bool>>,
    mut hinges: Query<(&Name, &mut HingePart, &mut Transform, Option<&DetachablePart>)>,
) {
    for (name, mut hinge, mut at, part) in &mut hinges {
        let Some(&open) = saved.get(name.as_str()) else { continue };
        let progress = f32::from(u8::from(open));
        (hinge.is_open, hinge.progress) = (open, progress);
        // A part off the van lies as it lies.
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        if hinge.kind == HingeKind::EngineDoghouse {
            // It lifts straight up from where it is mounted.
            if let Some(part) = part {
                at.translation.y = part.mount_local_tf.translation.y + progress * ENGINE_DOGHOUSE_LIFT_M;
            }
        } else {
            at.rotation = hinge.closed_rotation * Quat::from_axis_angle(hinge.axis, hinge.open_angle_rad * progress);
        }
    }
}

/// Puts every part off the van, item and handful of bolts where the save has it. What lies or
/// stands comes first, then what goes into or onto it.
fn place_things(
    world: &mut World,
    save: &SaveV1,
    root: Option<Entity>,
    things: &HashMap<String, Entity>,
    warnings: &mut Vec<String>,
) {
    let parts = save.parts.iter().filter(|(_, p)| !p.installed).map(|(id, p)| (id, &p.place));
    let items = save.items.iter().map(|(id, i)| (id, &i.place));
    let bolts = save.loose_fasteners.iter().map(|(id, f)| (id, &f.place));
    let mut places: Vec<(&String, Entity, &Place)> = parts
        .chain(items)
        .chain(bolts)
        .filter_map(|(id, place)| Some((id, *things.get(id)?, place.as_ref()?)))
        .collect();
    // In the order they lie in their container.
    places.sort_by_key(|(id, _, place)| match place {
        Place::Stowed { container, order, .. } => (1, container.clone(), *order, (*id).clone()),
        Place::Chains(_) | Place::Ratchet(_) | Place::Filler(_) => (2, String::new(), 0, (*id).clone()),
        _ => (0, String::new(), 0, (*id).clone()),
    });

    let hooks: HashMap<String, (Entity, Vec3)> = world
        .query_filtered::<(&Name, Entity, &GlobalTransform), With<WorkLampHook>>()
        .iter(world)
        .map(|(name, hook, at)| (name.to_string(), (hook, at.translation())))
        .collect();
    let worn = save.hands.as_ref().and_then(|h| h.worn.as_ref());
    for (id, entity, place) in places {
        let done = match place {
            Place::Loose { at, clear } => run(world, lay, (entity, at.transform(), *clear), warnings).is_some(),
            Place::Stood(at) => run(world, stand, (entity, at.transform()), warnings).is_some(),
            Place::Cargo(local) => match root {
                Some(root) => run(world, load_cargo, (entity, root, local.transform()), warnings) == Some(true),
                None => false,
            },
            Place::Held => {
                let eye = save.player.as_ref().map_or(Vec3::Y, |p| Vec3::from_array(p.pos) + Vec3::Y * 0.4);
                run(world, take_up, (entity, eye, worn == Some(id)), warnings).is_some()
            }
            Place::Hung(hook) => match hooks.get(hook) {
                Some(&(hook, at)) => run(world, hang, (entity, hook, hang_point(at)), warnings).is_some(),
                None => false,
            },
            Place::Stowed { container, slot, .. } => match things.get(container) {
                Some(&held) => run(world, pack, (entity, held, *slot as usize), warnings) == Some(true),
                None => false,
            },
            Place::Chains(rim) => match things.get(rim).and_then(|&e| world.get_mut::<TireState>(e)) {
                Some(mut rim) => {
                    rim.chains = Some(entity);
                    run(world, wrap, entity, warnings).is_some()
                }
                None => false,
            },
            Place::Ratchet(ratchet) => match things.get(ratchet) {
                Some(&ratchet) => run(world, fit, (ratchet, entity), warnings) == Some(true),
                None => false,
            },
            Place::Filler(kind) => {
                let point = world.query::<(Entity, &FluidServicePoint)>().iter(world).find(|(_, p)| p.kind == *kind);
                match (point, root) {
                    (Some((point, _)), Some(root)) => {
                        let turn = save.van.map_or(Quat::IDENTITY, |van| van.rotation());
                        let at = in_van(world, point, root).translation - turn.inverse() * Vec3::Y * FUNNEL_STEM_M;
                        if let Some(mut fluids) = world.get_resource_mut::<VehicleFluids>() {
                            fluids.funnel_at = Some((*kind, entity));
                        }
                        run(world, stand_funnel, (entity, root, at), warnings).is_some()
                    }
                    _ => false,
                }
            }
        };
        if !done {
            // Left where the strip left it, which is better than gone.
            warnings.push(format!("{id}: could not be put where it was"));
            let at = save.player.as_ref().map_or(Vec3::Y, |p| Vec3::from_array(p.pos) + Vec3::Y * 0.3);
            run(world, lay, (entity, Transform::from_translation(at), false), warnings);
        }
    }
}

/// Where a thing fixed to the van is in the van's frame, by the `Transform`s: the drawn poses are
/// of the frame before.
fn in_van(world: &World, entity: Entity, root: Entity) -> Transform {
    let mut at = world.get::<Transform>(entity).copied().unwrap_or_default();
    let mut above = world.get::<ChildOf>(entity).map(ChildOf::parent);
    while let Some(parent) = above.filter(|&p| p != root) {
        at = world.get::<Transform>(parent).copied().unwrap_or_default() * at;
        above = world.get::<ChildOf>(parent).map(ChildOf::parent);
    }
    at
}

fn lay(
    In((entity, at, clear)): In<(Entity, Transform, bool)>,
    mut commands: Commands,
    masses: Query<&Mass>,
) {
    let_go(&mut commands, entity, at);
    let mut thing = commands.entity(entity);
    thing.remove::<(Dragged, ColliderDisabled)>().insert((
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        Visibility::Inherited,
        // Coming to rest where it was is not a fall to be heard.
        QuietFor(1.0),
        LastMotion::default(),
    ));
    if masses.get(entity).is_ok_and(|m| m.0 < 1.0) {
        thing.insert(SweptCcd::default());
    }
    // One that had got clear of the van goes on colliding with it.
    if clear {
        let mut layers = loose_layers();
        layers.filters.add(SimLayer::Vehicle);
        thing.insert((ClearOfVehicle, layers));
    }
}

fn stand(In((entity, at)): In<(Entity, Transform)>, mut commands: Commands) {
    commands.entity(entity).remove::<(Sensor, Released, ClearOfVehicle)>().insert((
        at,
        stood_body(at.translation, at.rotation),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        Visibility::Inherited,
    ));
}

fn load_cargo(
    In((entity, root, local)): In<(Entity, Entity, Transform)>,
    mut commands: Commands,
    bodies: Query<(&Mass, &CenterOfMass, &AngularInertia)>,
) -> bool {
    let Ok((mass, com, inertia)) = bodies.get(entity) else { return false };
    let locked = CargoLocked { local, mass_kg: mass.0, com: com.0, inertia: inertia.principal };
    commands.entity(entity).remove::<(Sensor, SleepingDisabled, Dragged)>().insert(Visibility::Inherited);
    lock_cargo(&mut commands, entity, root, local, locked);
    true
}

/// Into a hand, or onto the back with the flap shut.
fn take_up(
    In((entity, at, worn)): In<(Entity, Vec3, bool)>,
    mut commands: Commands,
    children: Query<&Children>,
    mut lids: Query<(&mut HingePart, &mut Transform)>,
) {
    commands.entity(entity).remove::<(Released, ClearOfVehicle, Dragged)>().insert((
        held_body(),
        Transform::from_translation(at),
        Position(at),
        Rotation(Quat::IDENTITY),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        if worn { Visibility::Hidden } else { Visibility::Inherited },
    ));
    if !worn {
        return;
    }
    for lid in children.get(entity).into_iter().flat_map(|c| c.iter()) {
        if let Ok((mut hinge, mut at)) = lids.get_mut(lid) {
            (hinge.is_open, hinge.progress) = (false, 0.0);
            at.rotation = hinge.closed_rotation;
        }
    }
}

fn hang(
    In((lamp, hook, at)): In<(Entity, Entity, Vec3)>,
    mut commands: Commands,
    mut hooks: Query<&mut WorkLampHook>,
    mut items: Query<&mut PhysicalItem>,
) {
    let (Ok(mut ring), Ok(mut item)) = (hooks.get_mut(hook), items.get_mut(lamp)) else { return };
    (ring.occupied, item.hung_on) = (Some(lamp), Some(hook));
    commands.entity(lamp).remove::<(SleepingDisabled, Released, ClearOfVehicle)>().insert((
        hung_body(at),
        Transform::from_translation(at),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        Visibility::Inherited,
    ));
}

fn pack(
    In((entity, held, slot)): In<(Entity, Entity, usize)>,
    mut commands: Commands,
    mut containers: Query<&mut StorageContainer>,
    mut items: Query<&mut PhysicalItem>,
    colliders: Query<&Collider>,
) -> bool {
    let (Ok(mut container), Ok(mut item)) = (containers.get_mut(held), items.get_mut(entity)) else { return false };
    let Some(&at) = container.slots.get(slot) else { return false };
    let pose = slot_pose(at, item.kind, bounds(colliders.get(entity).ok()));
    stow(&mut commands, entity, held, slot, pose);
    item.stowed_in = Some(held);
    container.stored_items.push(entity);
    true
}

fn wrap(In(chains): In<Entity>, mut commands: Commands) {
    commands.entity(chains).remove::<(Released, ClearOfVehicle)>().insert((
        held_body(),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
    ));
    wrap_chains(&mut commands, chains);
}

fn fit(
    In((ratchet, socket)): In<(Entity, Entity)>,
    mut commands: Commands,
    mut items: Query<&mut PhysicalItem>,
    mut anchors: Query<&mut ToolAnchors>,
) -> bool {
    let own = anchors.get(socket).copied().unwrap_or_default();
    let (Ok([mut tool, mut part]), Ok(mut head)) = (items.get_many_mut([ratchet, socket]), anchors.get_mut(ratchet))
    else {
        return false;
    };
    fit_socket(&mut commands, (ratchet, &mut tool, &mut head), (socket, &mut part, own));
    part.stowed_in == Some(ratchet)
}

fn stand_funnel(
    In((funnel, root, at)): In<(Entity, Entity, Vec3)>,
    mut commands: Commands,
    mut items: Query<&mut PhysicalItem>,
) {
    stow(&mut commands, funnel, root, 0, Transform::from_translation(at));
    if let Ok(mut item) = items.get_mut(funnel) {
        item.stowed_in = Some(root);
    }
}

fn set_jacks(world: &mut World, save: &SaveV1, things: &HashMap<String, Entity>, warnings: &mut Vec<String>) {
    let Some(mut state) = world.get_resource_mut::<JackState>() else { return };
    for (name, dto) in &save.jacks {
        let entity = things.get(name);
        let Some(jack) = state.jacks.iter_mut().find(|j| Some(&j.entity) == entity) else {
            warnings.push(format!("{name}: no such jack"));
            continue;
        };
        (jack.placed_corner, jack.lift_axle_pair) = (dto.corner, dto.axle);
        (jack.lift_height, jack.lift_target) = (dto.height, dto.target);
        // Kept: taken anew from the lifted van, the lift would be added twice.
        jack.saddle = dto.saddle.as_ref().map(|s| (Vec3::from_array(s.at), s.rest));
    }
}

fn set_hands(world: &mut World, save: &SaveV1, things: &HashMap<String, Entity>) {
    let Some(saved) = &save.hands else { return };
    let Some(mut hands) = world.get_resource_mut::<HandsState>() else { return };
    let thing = |id: &Option<String>| id.as_ref().and_then(|id| things.get(id).copied());
    (hands.main_hand, hands.off_hand, hands.worn_backpack) =
        (thing(&saved.main), thing(&saved.off), thing(&saved.worn));
}

fn set_engine(world: &mut World, save: &SaveV1) {
    let in_cab = save.player.as_ref().is_some_and(|p| p.in_cab);
    let Some(mut sim) = world.get_resource_mut::<EngineSimState>() else { return };
    if let Some(van) = save.van {
        let (yaw, pitch, roll) = van.rotation().to_euler(EulerRot::YXZ);
        (sim.veh_pos, sim.veh_yaw, sim.veh_pitch, sim.veh_roll) = (van.translation(), yaw, pitch, roll);
        sim.veh_speed = 0.0;
    }
    (sim.driving_mode, sim.cab_toggle_cooldown) = (in_cab, 0.4);
    // The feet are off the pedals and the key is not held.
    (sim.throttle, sim.clutch, sim.rpm, sim.catch_s, sim.starter_cranking) = (0.0, 0.0, 0.0, 0.0, false);
    let Some(e) = &save.engine else { return };
    (sim.ignition_on, sim.seized, sim.choke) = (e.ignition_on, e.seized, e.choke);
    // In gear and with the clutch up it would stall or lurch away.
    sim.running = e.running && e.gear == 0;
    (sim.coolant_temp_c, sim.battery_volts, sim.headlights_on) = (e.coolant_temp_c, e.battery_volts, e.headlights_on);
    (sim.gasket_heat_s, sim.gear, sim.lever_gap) = (e.gasket_heat_s, e.gear, e.lever_gap);
    (sim.drive_mode, sim.handbrake) = (e.drive_mode, e.handbrake);
    (sim.cabin_temp_c, sim.windshield_frost) = (e.cabin_temp_c, e.windshield_frost);
}

fn set_surroundings(world: &mut World, save: &SaveV1, warnings: &mut Vec<String>) {
    let Some(saved) = &save.world else { return };
    run(world, set_sky, (saved.weather, saved.hour), warnings);
    if let Some(mut weather) = world.get_resource_mut::<Weather>() {
        weather.wetness = saved.wetness;
    }
    if let Some(mut surface) = world.get_resource_mut::<SurfaceState>() {
        surface.snow_depth = saved.snow_depth;
    }
    if let Some(mut wet) = world.get_resource_mut::<VanWetness>() {
        wet.0 = saved.van_wetness;
    }
    if let Some(mut mud) = world.get_resource_mut::<VanMud>() {
        mud.0 = saved.van_mud;
    }
    if let Some(mut lamps) = world.get_resource_mut::<GarageLightsState>() {
        lamps.on = saved.garage_lights;
    }
    if let Some(mut seen) = world.get_resource_mut::<SeenHazards>() {
        seen.0.clone_from(&saved.hazards_seen);
    }
    let mut gates = world.query::<(&Name, &mut GarageGate, &mut Transform)>();
    for (name, mut gate, mut at) in gates.iter_mut(world) {
        let Some(&open) = saved.gates.get(name.as_str()) else { continue };
        let progress = f32::from(u8::from(open));
        (gate.is_open, gate.progress) = (open, progress);
        at.rotation = gate.closed_rot * Quat::from_rotation_y(gate.open_angle * progress);
    }
}

/// The weather and the hour go to the sky, never to the settings file: that is the player's own.
fn set_sky(
    In((weather, hour)): In<(Option<WeatherPreset>, f32)>,
    sky: Option<ResMut<AtmosControlState>>,
    settings: Option<Res<GameSettings>>,
    looks: Option<Res<AtmosSettings>>,
    level: Option<Res<AtmosLevel>>,
) {
    let Some(mut sky) = sky else { return };
    match weather {
        Some(preset) => apply_weather_preset(&mut sky, preset),
        // None was chosen: the look's own sky comes back over whatever this game had on.
        None if sky.weather_chosen => {
            let saved = looks.zip(level).and_then(|(looks, level)| knobs::read(&looks, &level.0));
            restore_look(&mut sky, &saved.unwrap_or_default(), settings.and_then(|s| s.fog));
        }
        None => {}
    }
    set_hour(&mut sky, hour);
}

fn set_orders(world: &mut World, save: &SaveV1) {
    let Some(saved) = &save.orders else { return };
    if let Some(mut shop) = world.get_resource_mut::<ShopState>() {
        shop.bought = saved.bought;
    }
    let Some(mut orders) = world.get_resource_mut::<OrdersState>() else { return };
    (orders.money_uah, orders.completed, orders.failed) = (saved.money_uah, saved.completed, saved.failed);
    orders.next_job_in = saved.next_job_in;
    let job = make_order(saved.completed + saved.failed);
    orders.active = saved.time_left_s.map(|time_left_s| {
        let mut job = job;
        job.time_left_s = time_left_s;
        job
    });
}
