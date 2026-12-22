//! Surface and tire-compound behaviour: the winter half of the handling model.
//!
//! These checks pin the ordering that makes the game feel like a winter sim: dry asphalt grips,
//! packed snow does not, black ice is nearly frictionless, and winter rubber/chains claw grip back.

use my_golf_4_car::bukhanka::environment::MudPatchZones;
use my_golf_4_car::bukhanka::surface::{Surface, SurfaceState, sample};
use my_golf_4_car::bukhanka::tire_physics::TireCompound;

fn no_mud() -> MudPatchZones {
    MudPatchZones::default()
}

#[test]
fn friction_order_matches_reality() {
    let order = [
        Surface::Asphalt,
        Surface::WetAsphalt,
        Surface::Dirt,
        Surface::Grass,
        Surface::Mud,
        Surface::PackedSnow,
        Surface::DeepSnow,
        Surface::Ice,
    ];
    for pair in order.windows(2) {
        assert!(
            pair[0].mu() > pair[1].mu(),
            "{:?} ({:.2}) must grip better than {:?} ({:.2})",
            pair[0],
            pair[0].mu(),
            pair[1],
            pair[1].mu()
        );
    }
    assert!(
        Surface::Ice.mu() < Surface::Asphalt.mu() * 0.2,
        "black ice has to be an order of magnitude slipperier than asphalt"
    );
    assert!(
        Surface::DeepSnow.rolling_resistance() > Surface::Asphalt.rolling_resistance() * 2.0,
        "deep snow must drag the wheels down noticeably"
    );
}

#[test]
fn garage_floor_stays_dry_no_matter_the_weather() {
    let mut state = SurfaceState::default();
    state.snow_depth = 0.35;
    state.wetness = 1.0;
    assert_eq!(sample(0.0, 0.0, &state, &no_mud()), Surface::WetAsphalt);
    let mut dry = SurfaceState::default();
    dry.snow_depth = 0.35;
    assert_eq!(sample(0.0, 0.0, &dry, &no_mud()), Surface::Asphalt);
}

#[test]
fn snow_buries_the_track_and_ice_patches_stay_icy() {
    let mut state = SurfaceState::default();
    state.snow_depth = 0.0;
    state.wetness = 0.0;
    // The dirt track runs roughly along +Z from the apron.
    assert_eq!(sample(2.8, 20.0, &state, &no_mud()), Surface::Dirt);
    // Far away from the road it is the field.
    assert_eq!(sample(30.0, 20.0, &state, &no_mud()), Surface::Grass);

    state.snow_depth = 0.2;
    assert_eq!(sample(2.8, 20.0, &state, &no_mud()), Surface::DeepSnow);
    state.snow_depth = 0.06;
    assert_eq!(sample(2.8, 20.0, &state, &no_mud()), Surface::PackedSnow);

    // Black ice survives fresh snow.
    let icy = SurfaceState {
        wetness: 0.0,
        snow_depth: 0.25,
        air_temp_c: -10.0,
    };
    assert_eq!(sample(-9.0, 24.0, &icy, &no_mud()), Surface::Ice);
}

#[test]
fn winter_rubber_and_chains_beat_summer_tires_on_snow_and_ice() {
    for slippery in [Surface::PackedSnow, Surface::DeepSnow, Surface::Ice] {
        let summer = TireCompound::Summer.mu_mul(slippery);
        let winter = TireCompound::Winter.mu_mul(slippery);
        let studded = TireCompound::Studded.mu_mul(slippery);
        assert!(
            winter > summer,
            "winter tires must beat summer rubber on {:?} ({winter:.2} vs {summer:.2})",
            slippery
        );
        assert!(
            studded > summer,
            "studs must help on {:?} ({studded:.2} vs {summer:.2})",
            slippery
        );
    }

    // Chains help in snow and mud but hurt on dry tarmac.
    assert!(TireCompound::Chains.mu_mul(Surface::PackedSnow) > 1.2);
    assert!(TireCompound::Chains.mu_mul(Surface::Asphalt) < 0.85);
    assert!(TireCompound::Studded.mu_mul(Surface::Ice) > 1.5);
}

#[test]
fn effective_grip_on_ice_is_drivable_but_frightening() {
    let ice = Surface::Ice.mu() * TireCompound::Studded.mu_mul(Surface::Ice);
    let snow = Surface::PackedSnow.mu() * TireCompound::Winter.mu_mul(Surface::PackedSnow);
    let asphalt = Surface::Asphalt.mu() * TireCompound::Winter.mu_mul(Surface::Asphalt);
    assert!(ice > 0.12, "studded ice grip must not be zero ({ice:.3})");
    assert!(ice < snow * 0.6, "ice must stay far worse than packed snow");
    assert!(
        snow < asphalt * 0.55,
        "packed snow must halve the grip of dry asphalt ({snow:.2} vs {asphalt:.2})"
    );
}
