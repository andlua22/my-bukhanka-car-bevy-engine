//! Phase 7: what the van throws into the air.

use bevy::math::Vec3;
use my_golf_4_car::bukhanka::mud::{exposed, mud_step};
use my_golf_4_car::bukhanka::particles::{OIL_OVERFULL_L, Puff, alpha_step, burns_oil, exhaust_smoke, spray};
use my_golf_4_car::bukhanka::surface::Surface;

#[test]
fn smoke_says_what_is_wrong() {
    assert_eq!(exhaust_smoke(false, 0.0, 0.0, -6.0, -6.0), Some(Puff::White));
    assert_eq!(exhaust_smoke(false, 0.8, 0.8, -6.0, -6.0), Some(Puff::Black));
    assert_eq!(exhaust_smoke(false, 0.0, 0.7, 85.0, 12.0), Some(Puff::Black));
    assert_eq!(exhaust_smoke(false, 0.0, 0.0, 85.0, 12.0), None);
    assert_eq!(exhaust_smoke(true, 1.0, 1.0, 20.0, -6.0), Some(Puff::Blue));
}

#[test]
fn oil_burns_when_worn_or_overfilled_and_never_for_being_low() {
    assert!(!burns_oil(0.5, 0.2));
    assert!(!burns_oil(1.0, 1.0));
    assert!(!burns_oil(5.5, 1.0));
    assert!(burns_oil(4.8, 0.5));
    assert!(burns_oil(OIL_OVERFULL_L + 0.1, 1.0));
}

#[test]
fn a_puff_fades_through_every_step_in_order() {
    let steps: Vec<usize> = (0..=100).map(|i| alpha_step(i as f32 * 0.014, 1.4)).collect();
    assert_eq!((steps[0], steps[100]), (0, 7));
    assert!(steps.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1), "{steps:?}");
}

#[test]
fn each_ground_throws_its_own_spray() {
    let kind = |s, wet, ground, tread| spray(s, wet, ground, tread, 0.0).map(|(k, _)| k);
    assert_eq!(kind(Surface::Asphalt, 0.0, 15.0, 15.0), None);
    assert_eq!(kind(Surface::Ice, 0.0, 10.0, 14.0), None);
    assert_eq!(kind(Surface::Asphalt, 0.8, 6.0, 6.0), Some(Puff::Water));
    assert_eq!(kind(Surface::WetAsphalt, 0.0, 6.0, 6.0), Some(Puff::Water));
    assert_eq!(kind(Surface::Mud, 0.0, 2.0, 2.0), Some(Puff::Mud));
    assert_eq!(kind(Surface::Dirt, 0.9, 2.0, 2.0), Some(Puff::Mud));
    assert_eq!(kind(Surface::Dirt, 0.0, 6.0, 6.0), Some(Puff::Dust));
    assert_eq!(kind(Surface::Grass, 0.0, 1.0, 1.0), None);
    assert_eq!(kind(Surface::DeepSnow, 0.0, 3.0, 3.0), Some(Puff::Snow));
    // Spinning on the spot in mud throws twice as much.
    assert_eq!(spray(Surface::Mud, 0.0, 0.0, 5.0, 0.0), Some((Puff::Mud, 2)));
    assert_eq!(spray(Surface::Mud, 0.0, 0.0, 0.2, 0.0), None);
}

#[test]
fn mud_cakes_on_in_sixty_metres_and_rain_takes_it_off() {
    let mut level = 0.0;
    for _ in 0..600 {
        level = mud_step(level, 0.1, false, 0.05);
    }
    assert!((level - 1.0).abs() < 1e-4, "{level}");
    assert_eq!(mud_step(0.4, 0.0, false, 60.0), 0.4);
    assert!((mud_step(0.4, 0.0, true, 60.0) - 0.2).abs() < 1e-4);
}

#[test]
fn only_the_outside_of_the_body_is_splashed() {
    assert!(exposed(Vec3::new(0.96, 0.8, 0.5), Vec3::X));
    assert!(exposed(Vec3::new(-0.96, 0.8, 0.5), Vec3::NEG_X));
    assert!(exposed(Vec3::new(0.0, 0.8, 2.1), Vec3::Z));
    assert!(exposed(Vec3::new(0.2, 0.55, 0.0), Vec3::NEG_Y));
    // The floor of the cab, and the inner face of a side.
    assert!(!exposed(Vec3::new(0.3, 0.73, 0.5), Vec3::Y));
    assert!(!exposed(Vec3::new(0.93, 0.9, 0.5), Vec3::NEG_X));
}
