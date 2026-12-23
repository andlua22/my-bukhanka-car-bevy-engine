//! Surface and tire-compound behaviour: the winter half of the handling model.
//!
//! These checks pin the ordering that makes the game feel like a winter sim: dry asphalt grips,
//! packed snow does not, black ice is nearly frictionless, and winter rubber/chains claw grip back.

use bevy::prelude::*;
use my_golf_4_car::bukhanka::environment::{MudPatchZones, build_terrain_mesh, terrain_height_at};
use my_golf_4_car::bukhanka::atmos_weather::WeatherPreset;
use my_golf_4_car::bukhanka::surface::{Surface, SurfaceState, preset_air_temp, sample, snow_step};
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

/// The terrain mesh read back as a grid: its x lines, z lines and row-major heights.
struct Ground {
    xs: Vec<f32>,
    zs: Vec<f32>,
    heights: Vec<f32>,
    triangles: usize,
}

impl Ground {
    fn built() -> Self {
        let mesh = build_terrain_mesh(&MudPatchZones::default());
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let columns = positions.iter().take_while(|p| p[2] == positions[0][2]).count();
        let xs = positions[..columns].iter().map(|p| p[0]).collect();
        let zs = positions.chunks(columns).map(|row| row[0][2]).collect();
        let heights = positions.iter().map(|p| p[1]).collect();
        Self { xs, zs, heights, triangles: mesh.indices().unwrap().len() / 3 }
    }

    /// Height of the triangle under the point. Cells are split from (x0, z1) to (x1, z0).
    fn height(&self, x: f32, z: f32) -> f32 {
        let cell = |lines: &[f32], v: f32| lines.partition_point(|&l| l <= v).clamp(1, lines.len() - 1) - 1;
        let (i, j) = (cell(&self.xs, x), cell(&self.zs, z));
        let u = (x - self.xs[i]) / (self.xs[i + 1] - self.xs[i]);
        let v = (z - self.zs[j]) / (self.zs[j + 1] - self.zs[j]);
        let h = |di: usize, dj: usize| self.heights[(j + dj) * self.xs.len() + i + di];
        if u + v <= 1.0 {
            h(0, 0) + u * (h(1, 0) - h(0, 0)) + v * (h(0, 1) - h(0, 0))
        } else {
            h(1, 1) + (1.0 - u) * (h(0, 1) - h(1, 1)) + (1.0 - v) * (h(1, 0) - h(1, 1))
        }
    }
}

#[test]
fn the_terrain_mesh_follows_the_height_function_along_the_track() {
    let ground = Ground::built();
    assert!(ground.triangles <= 150_000, "{} triangles", ground.triangles);
    let mut worst = (0.0_f32, Vec2::ZERO);
    for n in 0..2000 {
        // An even but not grid-aligned spread over |x| <= 11, z 12.3..70.
        let x = -11.0 + 22.0 * (n as f32 * 0.618_034).fract();
        let z = 12.3 + 57.7 * (n as f32 + 0.5) / 2000.0;
        let error = (ground.height(x, z) - terrain_height_at(x, z)).abs();
        if error > worst.0 {
            worst = (error, Vec2::new(x, z));
        }
    }
    println!("worst terrain error {:.4} m at {}", worst.0, worst.1);
    assert!(worst.0 < 0.03, "{:.4} m at {}", worst.0, worst.1);
}

#[test]
fn no_trench_beside_the_garage_and_the_pit_stays_open() {
    let ground = Ground::built();
    for (x, z) in [(5.05, 0.0), (5.3, 0.0), (-5.3, 2.0), (0.0, -5.4), (0.0, -6.0), (5.8, 5.6), (-6.3, 11.0)] {
        assert!(ground.height(x, z).abs() < 0.001, "({x}, {z}) is {:.3}", ground.height(x, z));
    }
    for (x, z) in [(0.0, 0.0), (0.6, -3.9), (-4.8, 4.7), (4.8, -5.0)] {
        assert!(ground.height(x, z) < -2.0, "terrain seals the floor at ({x}, {z})");
    }
}

#[test]
fn the_wheel_ruts_and_mud_dips_are_in_the_mesh() {
    let ground = Ground::built();
    // The road centre line at z, as in `terrain_height_at`.
    let road = |z: f32| ((z - 12.0) * 0.055).sin() * 6.5;
    // Against the ground 0.4 m either side, which cancels the hill's cross slope.
    // Ruts fade in over the first 8 m past the concrete (z 12.2), so sample beyond that.
    for z in [28.0_f32, 30.0, 35.0, 55.0, 64.0] {
        for side in [-0.72, 0.72] {
            let at = |dx: f32| ground.height(road(z) + side + dx, z);
            let depth = (at(-0.4) + at(0.4)) * 0.5 - at(0.0);
            assert!(depth > 0.09, "rut at z {z}, {side:+}: {depth:.3} m deep");
        }
    }
    // Mud edges slope instead of stepping: no 0.1 m walk changes the height by a step.
    let mut x = -6.0;
    while x < 8.0 {
        let rise = (terrain_height_at(x + 0.1, 22.0) - terrain_height_at(x, 22.0)).abs();
        assert!(rise < 0.08, "step of {rise:.3} m at x {x:.1}");
        x += 0.1;
    }
}

#[test]
fn a_new_game_starts_on_bare_ground_and_the_preset_sets_the_temperature() {
    let start = SurfaceState::default();
    assert_eq!(start.snow_depth, 0.0);
    assert_eq!(start.air_temp_c, preset_air_temp(WeatherPreset::Clear));
    assert_eq!(preset_air_temp(WeatherPreset::Clear), 12.0);
    assert_eq!(preset_air_temp(WeatherPreset::Rain), 8.0);
    assert_eq!(preset_air_temp(WeatherPreset::Snowfall), -6.0);
}

#[test]
fn snow_builds_while_it_falls_melts_above_freezing_and_stays_below_it() {
    let run = |mut depth: f32, snow: f32, rain: f32, temp: f32, seconds: u32| {
        for _ in 0..seconds {
            depth = snow_step(depth, snow, rain, temp, 1.0);
        }
        depth
    };
    assert!(run(0.0, 0.85, 0.0, -6.0, 60) > 0.10, "a minute of snowfall covers the ground");
    assert_eq!(run(0.0, 0.85, 0.0, -6.0, 600), 0.40);
    assert_eq!(run(0.2, 0.0, 0.0, -2.0, 600), 0.2);
    let dry = run(0.2, 0.0, 0.0, 12.0, 60);
    let wet = run(0.2, 0.0, 0.88, 8.0, 60);
    assert!(wet < dry && dry < 0.2, "rain washes snow away faster: {wet} vs {dry}");
    assert_eq!(run(0.2, 0.0, 0.0, 12.0, 600), 0.0);
}

#[test]
fn mud_shows_through_snow_thinner_than_ten_centimetres() {
    let mud = MudPatchZones { zones: vec![(Vec2::new(30.0, 40.0), 3.0)] };
    let mut state = SurfaceState::default();
    for (depth, expected) in [(0.0, Surface::Mud), (0.06, Surface::Mud), (0.099, Surface::Mud), (0.12, Surface::DeepSnow)] {
        state.snow_depth = depth;
        assert_eq!(sample(30.0, 40.0, &state, &mud), expected, "{depth} m of snow");
    }
}

#[test]
fn grip_falls_smoothly_as_the_ground_gets_wet() {
    for surface in [Surface::Asphalt, Surface::Dirt, Surface::Grass] {
        assert_eq!(surface.mu_at(0.0), surface.mu());
        assert!(surface.mu_at(1.0) < surface.mu() * 0.8, "{surface:?} must lose grip when soaked");
        assert!(surface.rolling_resistance_at(1.0) > surface.rolling_resistance());
        for step in 0..50 {
            let (a, b) = (step as f32 / 50.0, (step + 1) as f32 / 50.0);
            let drop = surface.mu_at(a) - surface.mu_at(b);
            assert!((0.0..0.01).contains(&drop), "{surface:?} jumps by {drop} at wetness {a}");
        }
    }
    assert_eq!(Surface::Dirt.mu_at(1.0), Surface::Mud.mu(), "a soaked track is as greasy as mud");
    for surface in [Surface::Mud, Surface::PackedSnow, Surface::DeepSnow, Surface::Ice] {
        assert_eq!(surface.mu_at(1.0), surface.mu());
    }
    // The track stays a track: only its grip changes.
    let wet = SurfaceState { wetness: 1.0, ..default() };
    assert_eq!(sample(2.8, 20.0, &wet, &no_mud()), Surface::Dirt);
}
