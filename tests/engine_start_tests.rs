//! Cold starting: below freezing the UMZ-4178 should not catch on the starter alone.

use my_golf_4_car::bukhanka::engine_sim::{COLD_START_CATCH_CHANCE, cold_start_chance};

#[test]
fn frosty_cold_engine_needs_the_choke() {
    let no_choke = cold_start_chance(0.0, -6.0, -6.0);
    let full_choke = cold_start_chance(1.0, -6.0, -6.0);
    assert!(no_choke < COLD_START_CATCH_CHANCE, "started without choke: {no_choke}");
    assert!(full_choke > COLD_START_CATCH_CHANCE, "choke did not help: {full_choke}");
}

#[test]
fn a_warm_summer_engine_starts_on_the_button() {
    let warm = cold_start_chance(0.0, 22.0, 20.0);
    assert!(warm > COLD_START_CATCH_CHANCE, "summer start failed: {warm}");
}

#[test]
fn a_hot_engine_restarts_without_choke_in_winter() {
    let hot = cold_start_chance(0.0, 85.0, -10.0);
    assert!(hot > COLD_START_CATCH_CHANCE, "hot restart failed: {hot}");
}

#[test]
fn the_colder_it_is_the_harder_it_starts() {
    let mild = cold_start_chance(0.5, -3.0, -3.0);
    let bitter = cold_start_chance(0.5, -3.0, -25.0);
    assert!(mild > bitter, "cold penalty missing: {mild} vs {bitter}");
    assert!(bitter < COLD_START_CATCH_CHANCE, "should need more choke at -25: {bitter}");
}
