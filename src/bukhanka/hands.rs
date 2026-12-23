//! What the hands can do with a given weight, and dragging what they cannot lift.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::engine_sim::EngineSimState;
use super::i18n::LocKey;
use super::inventory::{HandsState, WorkshopKind};
use super::player::PlayerCamera;

/// The most one hand carries.
pub const ONE_HAND_KG: f32 = 8.0;
/// The most two hands lift: past it a thing is only dragged.
pub const TWO_HANDS_KG: f32 = 60.0;
pub const WALK_SPEED: f32 = 4.3;
pub const DRAG_SPEED: f32 = 0.8;
/// A dragged thing further from the player than this has slipped out of the hands.
const LET_GO_M: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarryClass {
    OneHand,
    TwoHands,
    Drag,
}

pub fn carry(kg: f32) -> CarryClass {
    if kg <= ONE_HAND_KG {
        CarryClass::OneHand
    } else if kg <= TWO_HANDS_KG {
        CarryClass::TwoHands
    } else {
        CarryClass::Drag
    }
}

/// The share of walking speed left with `held_kg` in the hands and `total_kg` carried in all.
pub fn move_factor(held_kg: f32, total_kg: f32, dragging: bool, sprint: bool, crouching: bool) -> f32 {
    if dragging {
        return DRAG_SPEED / WALK_SPEED;
    }
    let load = 1.0 - 0.55 * total_kg.min(TWO_HANDS_KG) / TWO_HANDS_KG;
    if crouching {
        load * 0.54
    } else if sprint && carry(held_kg) == CarryClass::OneHand {
        load * 1.5
    } else {
        load
    }
}

pub fn can_jump(held_kg: f32, dragging: bool) -> bool {
    !dragging && carry(held_kg) == CarryClass::OneHand
}

/// The share of the usual look speed: a load in both hands turns slowly.
pub fn look_factor(held_kg: f32, dragging: bool) -> f32 {
    if dragging || carry(held_kg) != CarryClass::OneHand { 0.6 } else { 1.0 }
}

/// A thing being pulled along: it stays a body on the ground.
#[derive(Component)]
pub struct Dragged;

/// Takes hold of a thing too heavy to lift. It slides without friction while the hands pull it.
pub fn start_drag(commands: &mut Commands, hands: &mut HandsState, thing: Entity, distance: f32) {
    commands.entity(thing).insert((
        Dragged,
        SleepingDisabled,
        Friction::new(0.0).with_combine_rule(CoefficientCombine::Min),
    ));
    hands.dragging = Some(thing);
    hands.drag_distance = distance.clamp(1.0, 2.0);
    // Taken by its far end it starts further off than the hands let go at: it gets room to come in.
    hands.drag_limit = (distance + 0.5).max(LET_GO_M);
}

/// A tool that one hand holds and works with, so that the other may hold bolts.
pub fn leaves_a_hand_free(kind: WorkshopKind) -> bool {
    use WorkshopKind as K;
    matches!(
        kind,
        K::Wrench(_)
            | K::Ratchet(_)
            | K::Socket(_)
            | K::Screwdriver
            | K::SparkPlugWrench
            | K::LugWrench
            | K::Hammer
            | K::Pliers
            | K::OilFilterWrench
    )
}

/// With the right hand empty what the left holds moves over: Q, F and the sockets work on the right.
pub fn promote_off_hand(mut hands: ResMut<HandsState>) {
    if hands.main_hand.is_none() && hands.off_hand.is_some() {
        hands.main_hand = hands.off_hand.take();
    }
}

pub fn let_go_of_drag(commands: &mut Commands, hands: &mut HandsState) {
    let Some(thing) = hands.dragging.take() else { return };
    commands
        .entity(thing)
        .try_remove::<(Dragged, SleepingDisabled)>()
        .try_insert((Friction::new(0.85), LinearVelocity::ZERO));
}

/// Pulls the dragged thing toward a spot ahead of the player, no faster than it can be dragged.
pub fn drag_heavy(
    mut commands: Commands,
    mut hands: ResMut<HandsState>,
    engine: Res<EngineSimState>,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    mut things: Query<(&Position, &Rotation, &ComputedCenterOfMass, &mut LinearVelocity, &mut AngularVelocity), With<Dragged>>,
) {
    let Some(thing) = hands.dragging else { return };
    let (Ok(cam), Ok((at, turn, com, mut linear, mut angular))) = (cam_q.single(), things.get_mut(thing)) else {
        hands.dragging = None;
        return;
    };
    let eye = cam.translation().xz();
    let middle = (at.0 + turn.0 * com.0).xz();
    let far = eye.distance(middle);
    // Once it has come in, the usual reach holds again.
    hands.drag_limit = hands.drag_limit.min(far + 0.5).max(LET_GO_M);
    if engine.driving_mode || far > hands.drag_limit {
        let_go_of_drag(&mut commands, &mut hands);
        hands.notify(LocKey::EngSlippedFromHands);
        return;
    }
    let ahead = cam.forward().xz().normalize_or_zero();
    let pull = ((eye + ahead * hands.drag_distance - middle) * 4.0).clamp_length_max(DRAG_SPEED);
    (linear.0.x, linear.0.z) = (pull.x, pull.y);
    angular.0 *= 0.8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_weight_class_ends_where_it_should() {
        assert_eq!(carry(0.0), CarryClass::OneHand);
        assert_eq!(carry(8.0), CarryClass::OneHand);
        assert_eq!(carry(8.01), CarryClass::TwoHands);
        assert_eq!(carry(60.0), CarryClass::TwoHands);
        assert_eq!(carry(60.01), CarryClass::Drag);
    }

    #[test]
    fn a_load_slows_and_two_hands_neither_sprint_nor_jump() {
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} {b}");
        // The engine block.
        close(move_factor(56.0, 56.0, false, false, false), 1.0 - 0.55 * 56.0 / 60.0);
        close(move_factor(56.0, 56.0, false, true, false), 1.0 - 0.55 * 56.0 / 60.0);
        close(move_factor(8.0, 8.0, false, true, false), (1.0 - 0.55 * 8.0 / 60.0) * 1.5);
        close(move_factor(0.0, 0.0, false, false, true), 0.54);
        // A full backpack behind an empty hand still slows, and still sprints.
        close(move_factor(0.0, 12.0, false, true, false), (1.0 - 0.55 * 12.0 / 60.0) * 1.5);
        close(move_factor(0.0, 0.0, true, true, false) * WALK_SPEED, DRAG_SPEED);
        close(move_factor(90.0, 90.0, false, false, false), 0.45);
        assert!(can_jump(8.0, false) && !can_jump(8.01, false) && !can_jump(0.0, true));
        assert_eq!((look_factor(8.0, false), look_factor(8.01, false), look_factor(0.0, true)), (1.0, 0.6, 0.6));
    }
}
