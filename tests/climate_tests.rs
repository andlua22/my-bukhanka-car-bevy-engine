//! Cabin climate: windshield icing and cabin warming have to behave like a real cold van.

use my_golf_4_car::bukhanka::climate::{CabinClimate, ClimateInput, FROST_WARNING};

fn input(in_garage: bool, heater_on: bool, running: bool, coolant_c: f32, wipers_on: bool) -> ClimateInput {
    ClimateInput {
        in_garage,
        heater_on,
        engine_running: running,
        coolant_c,
        wipers_on,
        dt: 1.0 / 60.0,
    }
}

fn run(climate: &mut CabinClimate, i: ClimateInput, seconds: f32) {
    let steps = (seconds * 60.0) as usize;
    for _ in 0..steps {
        climate.step(i);
    }
}

#[test]
fn parked_in_the_heated_garage_the_screen_never_ices() {
    let mut c = CabinClimate::new(-6.0, -4.0, 0.25);
    run(&mut c, input(true, false, false, -6.0, false), 120.0);
    assert!(c.windshield_frost < 0.01, "frost in garage: {}", c.windshield_frost);
    assert!(c.cabin_c > 5.0, "garage should warm the cabin, got {}", c.cabin_c);
}

#[test]
fn out_in_the_cold_with_no_heat_the_screen_ices_over() {
    let mut c = CabinClimate::new(-6.0, -4.0, 0.25);
    run(&mut c, input(false, false, false, -6.0, false), 60.0);
    assert!(c.windshield_frost > 0.8, "frost too slow: {}", c.windshield_frost);
    assert!(c.cabin_c < -2.0, "cabin should fall to ambient, got {}", c.cabin_c);
}

#[test]
fn wipers_clear_the_screen_faster_than_it_ices() {
    let mut c = CabinClimate::new(-6.0, -4.0, 1.0);
    run(&mut c, input(false, false, false, -6.0, true), 30.0);
    assert!(c.windshield_frost < 1.0);
    let after_wipe = c.windshield_frost;
    let mut clean = CabinClimate::new(-6.0, -4.0, 1.0);
    run(&mut clean, input(false, false, false, -6.0, false), 30.0);
    assert!(after_wipe < clean.windshield_frost, "wipers did nothing");
}

#[test]
fn the_heater_only_blows_warm_once_the_coolant_is_warm() {
    let mut cold_engine = CabinClimate::new(-6.0, -6.0, 0.3);
    run(&mut cold_engine, input(false, true, false, -6.0, false), 40.0);
    assert!(cold_engine.cabin_c < -3.0, "heater blew cold air heat with engine off");

    let mut warm_engine = CabinClimate::new(-6.0, -6.0, 0.3);
    run(&mut warm_engine, input(false, true, true, 85.0, false), 40.0);
    assert!(warm_engine.cabin_c > 10.0, "warm coolant did not heat cabin: {}", warm_engine.cabin_c);
}

#[test]
fn a_frosted_screen_crosses_the_warning_level_and_a_defrosted_one_does_not() {
    let mut c = CabinClimate::new(-6.0, -4.0, 0.25);
    run(&mut c, input(false, false, false, -6.0, false), 45.0);
    assert!(c.windshield_frost > FROST_WARNING, "no warning after 45 s: {}", c.windshield_frost);

    let mut warm = CabinClimate::new(-6.0, -4.0, 0.5);
    run(&mut warm, input(false, true, true, 85.0, false), 20.0);
    assert!(warm.windshield_frost < FROST_WARNING, "defrost did not clear: {}", warm.windshield_frost);
}
