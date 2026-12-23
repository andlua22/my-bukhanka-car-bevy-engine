//! Phase 5 limits: what each weight class is, and what a toolbox and a backpack take.

use bevy::prelude::{Quat, Transform, Vec3};
use my_golf_4_car::bukhanka::hands::{CarryClass, carry};
use my_golf_4_car::bukhanka::inventory::{ItemSizeClass, JackKind, PhysicalItem, StorageContainer, WorkshopKind};
use my_golf_4_car::bukhanka::storage::{Refusal, pack_check as check_sized, slot_pose};

#[test]
fn every_weight_class_has_its_bounds() {
    for (kg, class) in [
        (0.0, CarryClass::OneHand),
        (8.0, CarryClass::OneHand),
        (8.01, CarryClass::TwoHands),
        (60.0, CarryClass::TwoHands),
        (60.01, CarryClass::Drag),
    ] {
        assert_eq!(carry(kg), class, "{kg} kg");
    }
}

fn container(kind: WorkshopKind) -> StorageContainer {
    let (max_kg, max_volume_l, allow_medium, slots) =
        if kind == WorkshopKind::Toolbox { (18.0, 16.0, true, 8) } else { (12.0, 14.0, false, 10) };
    StorageContainer { max_kg, max_volume_l, allow_medium, stored_items: Vec::new(), slots: vec![Transform::IDENTITY; slots] }
}

fn thing(kind: WorkshopKind, weight_kg: f32, volume_l: f32, size: ItemSizeClass) -> PhysicalItem {
    PhysicalItem { label: "Thing".to_owned(), kind, weight_kg, volume_l, size, stowed_in: None, hung_on: None }
}

/// A check of something that is small to the tape measure.
fn pack_check(
    kind: WorkshopKind,
    container: &StorageContainer,
    used: (f32, f32),
    taken: &[usize],
    thing: &PhysicalItem,
) -> Result<usize, Refusal> {
    check_sized(kind, container, used, taken, thing, Vec3::splat(0.05))
}

fn small(kind: WorkshopKind) -> PhysicalItem {
    thing(kind, 0.2, 0.2, ItemSizeClass::Small)
}

#[test]
fn a_backpack_stops_at_twelve_kilos_and_fourteen_litres() {
    let (kind, bag) = (WorkshopKind::Backpack, container(WorkshopKind::Backpack));
    let check = |used, kg, l| pack_check(kind, &bag, used, &[], &thing(WorkshopKind::Rag, kg, l, ItemSizeClass::Small));
    assert_eq!(check((11.0, 0.0), 1.0, 0.1), Ok(0));
    assert_eq!(check((11.0, 0.0), 1.01, 0.1), Err(Refusal::Weight));
    assert_eq!(check((0.0, 13.0), 0.1, 1.0), Ok(0));
    assert_eq!(check((0.0, 13.0), 0.1, 1.01), Err(Refusal::Volume));
}

#[test]
fn a_toolbox_stops_at_eighteen_kilos_and_sixteen_litres() {
    let (kind, boxed) = (WorkshopKind::Toolbox, container(WorkshopKind::Toolbox));
    let check = |used, kg, l| pack_check(kind, &boxed, used, &[], &thing(WorkshopKind::Rag, kg, l, ItemSizeClass::Medium));
    assert_eq!(check((17.0, 0.0), 1.0, 0.1), Ok(0));
    assert_eq!(check((17.0, 0.0), 1.01, 0.1), Err(Refusal::Weight));
    assert_eq!(check((0.0, 15.0), 0.1, 1.01), Err(Refusal::Volume));
}

#[test]
fn size_shape_and_containers_are_refused() {
    let bag = container(WorkshopKind::Backpack);
    let boxed = container(WorkshopKind::Toolbox);
    let into = |kind, c: &StorageContainer, t: &PhysicalItem| pack_check(kind, c, (0.0, 0.0), &[], t);
    let medium = thing(WorkshopKind::VehiclePart, 3.0, 2.0, ItemSizeClass::Medium);
    assert_eq!(into(WorkshopKind::Backpack, &bag, &medium), Err(Refusal::TooBig));
    assert_eq!(into(WorkshopKind::Toolbox, &boxed, &medium), Ok(0));
    let heavy = thing(WorkshopKind::VehiclePart, 11.0, 5.0, ItemSizeClass::Heavy);
    assert_eq!(into(WorkshopKind::Toolbox, &boxed, &heavy), Err(Refusal::TooBig));
    assert_eq!(into(WorkshopKind::Toolbox, &boxed, &small(WorkshopKind::Backpack)), Err(Refusal::Container));
    for bulky in [
        WorkshopKind::LugWrench,
        WorkshopKind::Coolant5L,
        WorkshopKind::OilDrainPan,
        WorkshopKind::BottleJack(JackKind::Bottle2T),
    ] {
        let bulky = thing(bulky, 2.0, 2.0, ItemSizeClass::Small);
        assert_eq!(into(WorkshopKind::Toolbox, &boxed, &bulky), Err(Refusal::TooBig), "{:?}", bulky.kind);
    }
}

#[test]
fn each_thing_has_its_places_and_they_run_out() {
    let boxed = container(WorkshopKind::Toolbox);
    let into = |kind, taken: &[usize]| pack_check(WorkshopKind::Toolbox, &boxed, (0.0, 0.0), taken, &small(kind));
    assert_eq!(into(WorkshopKind::Wrench(13), &[]), Ok(0));
    assert_eq!(into(WorkshopKind::Socket(13), &[]), Ok(4));
    assert_eq!(into(WorkshopKind::Socket(13), &[4, 5, 6, 7]), Ok(0));
    assert_eq!(into(WorkshopKind::Hammer, &[]), Ok(1));
    // The lanes are full: a fifth wrench has nowhere to lie, a socket still has the tray.
    assert_eq!(into(WorkshopKind::Wrench(10), &[0, 1, 2, 3]), Err(Refusal::Full));
    assert_eq!(into(WorkshopKind::Socket(10), &[0, 1, 2, 3]), Ok(4));
    let bag = container(WorkshopKind::Backpack);
    let all: Vec<usize> = (0..10).collect();
    let rag = small(WorkshopKind::Rag);
    assert_eq!(pack_check(WorkshopKind::Backpack, &bag, (0.0, 0.0), &all[..9], &rag), Ok(9));
    assert_eq!(pack_check(WorkshopKind::Backpack, &bag, (0.0, 0.0), &all, &rag), Err(Refusal::Full));
}

#[test]
fn what_is_longer_than_the_inside_is_refused_however_light() {
    let into = |kind, size| check_sized(kind, &container(kind), (0.0, 0.0), &[], &small(WorkshopKind::VehiclePart), size);
    // Whichever way round its sides are named.
    assert_eq!(into(WorkshopKind::Toolbox, Vec3::new(0.02, 0.47, 0.2)), Ok(0));
    assert_eq!(into(WorkshopKind::Toolbox, Vec3::new(0.02, 0.48, 0.2)), Err(Refusal::TooBig));
    assert_eq!(into(WorkshopKind::Toolbox, Vec3::new(0.3, 0.24, 0.02)), Err(Refusal::TooBig));
    assert_eq!(into(WorkshopKind::Backpack, Vec3::new(0.3, 0.33, 0.02)), Ok(0));
    // The grille, and the fan belt.
    assert_eq!(into(WorkshopKind::Backpack, Vec3::new(0.83, 0.3, 0.05)), Err(Refusal::TooBig));
    assert_eq!(into(WorkshopKind::Toolbox, Vec3::new(0.35, 0.34, 0.013)), Err(Refusal::TooBig));
}

#[test]
fn a_part_or_spare_lies_along_its_slot_by_its_middle() {
    let slot = Transform::from_xyz(0.0, 0.03, 0.0).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    // A rod standing along Y, its origin well below it.
    let (middle, size) = (Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.04, 0.22, 0.02));
    let pose = slot_pose(slot, WorkshopKind::Spare, (middle, size));
    assert!((pose.rotation * Vec3::Y).abs_diff_eq(slot.rotation * Vec3::Z, 1e-4), "long along the lane");
    assert!((pose.rotation * Vec3::Z).abs_diff_eq(Vec3::Y, 1e-4), "thin side up");
    assert!(pose.transform_point(middle).abs_diff_eq(slot.translation, 1e-4));
    // A tool is modelled to lie as it is.
    assert_eq!(slot_pose(slot, WorkshopKind::Wrench(13), (middle, size)), slot);
}
