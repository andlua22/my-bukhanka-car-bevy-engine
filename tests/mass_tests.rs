//! The van's mass: one spec table, weighed where the exported parts are.

mod van;

use my_golf_4_car::bukhanka::part_spec::{MassGroup, PART_SPECS, part_spec};
use my_golf_4_car::bukhanka::vehicle_mass::mass_properties;
use van::{exported_parts, points};

#[test]
fn every_exported_part_has_one_spec() {
    let parts = exported_parts();
    let missing: Vec<&str> = parts.iter().filter(|p| part_spec(&p.name).is_none()).map(|p| p.name.as_str()).collect();
    assert!(missing.is_empty(), "no spec for {missing:?}");
    for spec in PART_SPECS {
        assert_eq!(parts.iter().filter(|p| p.name == spec.name).count(), 1, "{} in the GLBs", spec.name);
        assert_eq!(PART_SPECS.iter().filter(|s| s.name == spec.name).count(), 1, "{} listed twice", spec.name);
    }
}

#[test]
fn the_full_van_weighs_1900_kg_and_the_engine_160() {
    let van = mass_properties(&points(&[]));
    println!("van {:.1} kg, centre of mass {}, inertia {}", van.total_kg, van.com, van.inertia);
    assert!((van.total_kg - 1900.0).abs() <= 10.0, "{:.1} kg", van.total_kg);
    let engine: f32 = PART_SPECS.iter().filter(|s| s.group == MassGroup::Engine).map(|s| s.mass_kg).sum();
    assert!((engine - 160.0).abs() <= 3.0, "engine {engine:.2} kg");
    let shell = part_spec("Part_Body_MainShell").unwrap().mass_kg;
    assert!((390.0..=467.0).contains(&shell), "shell {shell} kg");
}

#[test]
fn taking_a_door_off_shifts_the_centre_of_mass_to_the_other_side() {
    let full = mass_properties(&points(&[]));
    // The driver's door is at +X.
    let without = mass_properties(&points(&["Part_Body_Door_FR"]));
    assert!(without.com.x < full.com.x - 0.005, "{} -> {}", full.com.x, without.com.x);
    // Its pane and window crank leave with it.
    assert!(full.total_kg - without.total_kg > 24.0 + 3.0);
}

#[test]
fn a_stripped_engine_bay_moves_the_weight_back() {
    let engine: Vec<&str> = PART_SPECS.iter().filter(|s| s.group == MassGroup::Engine).map(|s| s.name).collect();
    let (full, stripped) = (mass_properties(&points(&[])), mass_properties(&points(&engine)));
    assert!(stripped.com.z < full.com.z - 0.05, "{} -> {}", full.com.z, stripped.com.z);
}
