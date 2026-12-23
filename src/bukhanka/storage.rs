//! The toolbox and the backpack: real things lying in their slots, never a list.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::detach::{ClearOfVehicle, Released};
use super::inventory::{HandsState, ItemSizeClass, PhysicalItem, SimLayer, StorageContainer, WorkshopKind};

/// A container's lid or flap, as the crosshair finds it; holds the container.
#[derive(Component)]
pub struct LidPick(pub Entity);

/// The slot a packed thing lies in.
#[derive(Component, Debug, Clone, Copy)]
pub struct Stowed {
    pub slot: usize,
}

/// The colliders switched off while a thing is put away, so that what was off before stays off.
#[derive(Component, Debug)]
pub struct Tucked(Vec<Entity>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A toolbox or a backpack does not go into another.
    Container,
    TooBig,
    Weight,
    Volume,
    /// No slot this thing fits is free.
    Full,
}

impl Refusal {
    pub fn why(self, thing: &str) -> String {
        match self {
            Self::Container => "One container does not go into another.".to_owned(),
            Self::TooBig => format!("{thing} does not fit in there: carry it, or put it in the cargo bay."),
            Self::Weight => format!("Too heavy with {thing} in it."),
            Self::Volume => format!("No room left for {thing}."),
            Self::Full => format!("Every place {thing} fits is taken."),
        }
    }
}

/// The slots a thing may lie in, best first; `slots` of them in all.
fn places(container: WorkshopKind, thing: WorkshopKind, slots: usize) -> Vec<usize> {
    use WorkshopKind as K;
    let listed: &[usize] = match (container, thing) {
        // Long tools lie in the four lanes, sockets and bolts in the tray first.
        (K::Toolbox, K::Wrench(_) | K::Ratchet(_) | K::Screwdriver) => &[0, 1, 2, 3],
        (K::Toolbox, K::Hammer | K::Pliers | K::OilFilterWrench) => &[1, 2],
        (K::Toolbox, K::Socket(_) | K::Fastener) => &[4, 5, 6, 7, 0, 1, 2, 3],
        (K::Backpack, K::Hammer | K::OilFilterWrench) => &[1, 2, 3, 6, 7, 8],
        _ => return (0..slots).collect(),
    };
    listed.iter().copied().filter(|&s| s < slots).collect()
}

/// What no box of this size takes, whatever it weighs.
fn too_bulky(container: WorkshopKind, thing: WorkshopKind) -> bool {
    use WorkshopKind as K;
    matches!(thing, K::BottleJack(_) | K::Jerrycan20L | K::MotorOil5L | K::Coolant5L | K::OilDrainPan | K::LugWrench)
        || container == K::Toolbox && matches!(thing, K::WorkLamp | K::FootPump)
}

/// Whether `thing` may go into the container, and into which slot. `used` is what the things in it
/// weigh and fill, `taken` their slots.
pub fn pack_check(
    kind: WorkshopKind,
    container: &StorageContainer,
    used: (f32, f32),
    taken: &[usize],
    thing: &PhysicalItem,
) -> Result<usize, Refusal> {
    if matches!(thing.kind, WorkshopKind::Toolbox | WorkshopKind::Backpack) {
        return Err(Refusal::Container);
    }
    let sized = match thing.size {
        ItemSizeClass::Small => true,
        ItemSizeClass::Medium => container.allow_medium,
        ItemSizeClass::Heavy => false,
    };
    if !sized || too_bulky(kind, thing.kind) {
        return Err(Refusal::TooBig);
    }
    // A hair over the limit is rounding, not load.
    if used.0 + thing.weight_kg > container.max_kg + 1e-3 {
        return Err(Refusal::Weight);
    }
    if used.1 + thing.volume_l > container.max_volume_l + 1e-3 {
        return Err(Refusal::Volume);
    }
    places(kind, thing.kind, container.slots.len()).into_iter().find(|s| !taken.contains(s)).ok_or(Refusal::Full)
}

/// Where a thing lies in the slot at `slot`, relative to the container.
pub fn slot_pose(slot: Transform, thing: WorkshopKind, com: Vec3) -> Transform {
    match thing {
        // Long along its own Y: laid flat.
        WorkshopKind::SparkPlugWrench => slot.with_rotation(slot.rotation * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        // A part's origin may lie well outside it: its middle goes in the slot.
        WorkshopKind::VehiclePart | WorkshopKind::Spare => {
            slot.with_translation(slot.translation - slot.rotation * com)
        }
        _ => slot,
    }
}

/// Puts a held or lying thing into a slot: a child of the container with no body of its own.
pub fn stow(commands: &mut Commands, thing: Entity, container: Entity, slot: usize, pose: Transform) {
    // The body goes first and only then does the collider join the container's: the other way round
    // Avian loses which body it belongs to.
    commands
        .entity(thing)
        .remove::<(RigidBody, Position, Rotation, LinearVelocity, AngularVelocity)>()
        .remove::<(Sensor, SleepingDisabled, SweptCcd, Released, ClearOfVehicle)>()
        .insert((pose, ChildOf(container), Stowed { slot }, Visibility::Inherited));
}

/// Takes a packed thing out into the hand, from where it lies.
pub fn unstow(commands: &mut Commands, thing: Entity, at: Transform) {
    commands.entity(thing).remove::<(ChildOf, Stowed)>().insert((
        at,
        Position(at.translation),
        Rotation(at.rotation),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
        RigidBody::Kinematic,
        Sensor,
        SleepingDisabled,
        CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
        Visibility::Visible,
    ));
}

/// What is packed, worn or hung up is not there for the crosshair or for anything else.
pub fn tuck_away(
    mut commands: Commands,
    hands: Res<HandsState>,
    // A part fitted again is no longer an item, and still has to get its colliders back.
    items: Query<(Entity, Option<&PhysicalItem>, Option<&Tucked>), Or<(With<PhysicalItem>, With<Tucked>)>>,
    children_q: Query<&Children>,
    solid_q: Query<(), (With<Collider>, Without<ColliderDisabled>)>,
) {
    for (entity, item, tucked) in &items {
        let away = item.is_some_and(|i| i.stowed_in.is_some() || i.hung_on.is_some()) || hands.worn_backpack == Some(entity);
        match (away, tucked) {
            (true, None) => {
                let mut off = Vec::new();
                let mut stack = vec![entity];
                while let Some(e) = stack.pop() {
                    if solid_q.contains(e) {
                        off.push(e);
                        commands.entity(e).insert(ColliderDisabled);
                    }
                    stack.extend(children_q.get(e).into_iter().flat_map(|c| c.iter()));
                }
                commands.entity(entity).insert(Tucked(off));
            }
            (false, Some(tucked)) => {
                for &collider in &tucked.0 {
                    if let Ok(mut c) = commands.get_entity(collider) {
                        c.try_remove::<ColliderDisabled>();
                    }
                }
                commands.entity(entity).remove::<Tucked>();
            }
            _ => {}
        }
    }
}
