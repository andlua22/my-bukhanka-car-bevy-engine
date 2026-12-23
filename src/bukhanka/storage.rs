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

/// The room inside, longest side first, with a little to spare.
fn room(container: WorkshopKind) -> [f32; 3] {
    if container == WorkshopKind::Toolbox { [0.47, 0.23, 0.18] } else { [0.45, 0.33, 0.20] }
}

/// The middle and the size of a thing in its own frame: what decides whether it goes in, and how.
pub fn bounds(collider: Option<&Collider>) -> (Vec3, Vec3) {
    collider.map_or((Vec3::ZERO, Vec3::ZERO), |c| {
        let aabb = c.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        (aabb.center(), aabb.max - aabb.min)
    })
}

/// Whether `thing`, of this `size`, may go into the container, and into which slot. `used` is what
/// the things in it weigh and fill, `taken` their slots.
pub fn pack_check(
    kind: WorkshopKind,
    container: &StorageContainer,
    used: (f32, f32),
    taken: &[usize],
    thing: &PhysicalItem,
    size: Vec3,
) -> Result<usize, Refusal> {
    if matches!(thing.kind, WorkshopKind::Toolbox | WorkshopKind::Backpack) {
        return Err(Refusal::Container);
    }
    let sized = match thing.size {
        ItemSizeClass::Small => true,
        ItemSizeClass::Medium => container.allow_medium,
        ItemSizeClass::Heavy => false,
    };
    // Whatever it weighs, it has to go in: a grille is light and most of a metre wide.
    let mut sides = size.to_array();
    sides.sort_by(|a, b| b.total_cmp(a));
    let fits = sides.iter().zip(room(kind)).all(|(side, room)| *side <= room);
    if !sized || !fits || too_bulky(kind, thing.kind) {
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

/// Where a thing lies in the slot at `slot`, relative to the container. Tools are modelled to lie in
/// it as they are: long along Z, thin along Y. Parts and spares are turned so that they do, and put
/// by their middle, which their origins may be far from.
pub fn slot_pose(slot: Transform, thing: WorkshopKind, (middle, size): (Vec3, Vec3)) -> Transform {
    if !matches!(thing, WorkshopKind::VehiclePart | WorkshopKind::Spare | WorkshopKind::SparkPlugWrench) {
        return slot;
    }
    let sides = size.to_array();
    let long = (0..3).max_by(|&a, &b| sides[a].total_cmp(&sides[b])).unwrap_or(2);
    let thin = (0..3).filter(|&a| a != long).min_by(|&a, &b| sides[a].total_cmp(&sides[b])).unwrap_or(1);
    let mut to = [Vec3::X; 3];
    (to[long], to[thin]) = (Vec3::Z, Vec3::Y);
    if Mat3::from_cols(to[0], to[1], to[2]).determinant() < 0.0 {
        to[3 - long - thin] = Vec3::NEG_X;
    }
    let turn = slot.rotation * Quat::from_mat3(&Mat3::from_cols(to[0], to[1], to[2]));
    // Where the slot's floor is below it, a thick thing rests on it rather than through it.
    let up = slot.rotation * Vec3::Y;
    let lift = if up.y > 0.7 { up * (sides[thin] / 2.0 - 0.02).max(0.0) } else { Vec3::ZERO };
    Transform::from_translation(slot.translation + lift - turn * middle).with_rotation(turn)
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
