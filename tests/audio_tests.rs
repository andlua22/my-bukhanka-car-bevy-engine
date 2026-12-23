//! Phase 7: what is heard, and from where.

use std::path::Path;

use bevy::prelude::*;
use my_golf_4_car::bukhanka::assets::{DetachablePart, HingeKind, HingePart, VehicleModule};
use my_golf_4_car::bukhanka::audio::{
    Acoustics, CLIPS, CUTOFF_CAB_HZ, CUTOFF_CAB_OPEN_HZ, CUTOFF_OPEN_HZ, LAYER_RPM, acoustics, add_acoustics,
    engine_layers, misfire_gain, roll, spatial_mix, whine,
};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::impact_audio::ImpactClip;
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, PlayerCamera};
use my_golf_4_car::bukhanka::surface::Surface;

#[test]
fn the_three_engine_layers_cross_at_equal_power() {
    let mut last = engine_layers(300.0).map(|l| l.0);
    for step in 300..=4200 {
        let now = engine_layers(step as f32).map(|l| l.0);
        let power: f32 = now.iter().map(|a| a * a).sum();
        assert!((power - 1.0).abs() < 1e-5, "{step} rpm: {power}");
        assert!(now.iter().zip(last).all(|(a, b)| (a - b).abs() < 0.01), "a jump at {step} rpm");
        last = now;
    }
    for (i, rpm) in LAYER_RPM.into_iter().enumerate() {
        let (amp, rate) = engine_layers(rpm)[i];
        assert!((amp - 1.0).abs() < 1e-5 && (rate - 1.0).abs() < 1e-6, "{rpm}: {amp} {rate}");
    }
}

#[test]
fn gears_and_tyres_are_heard_only_under_way_and_faster_is_higher() {
    assert_eq!((whine(0.2).0, roll(0.2, Surface::Dirt).1), (-60.0, -60.0));
    assert!(whine(20.0).0 > whine(3.0).0 && whine(20.0).1 > whine(3.0).1);
    assert_eq!(whine(-7.0), whine(7.0));
    assert!(roll(20.0, Surface::Mud).1 > roll(3.0, Surface::Mud).1);
    let loops = [Surface::Asphalt, Surface::Dirt, Surface::Mud, Surface::DeepSnow].map(|s| roll(5.0, s).0);
    assert_eq!(loops, [0, 1, 2, 3]);
    assert!(roll(5.0, Surface::Ice).1 < roll(5.0, Surface::Asphalt).1);
}

#[test]
fn a_voice_fades_with_distance_and_sits_on_its_side() {
    let (near, right) = spatial_mix(Vec3::X * 2.0, Vec3::X, 2.0);
    let (far, left) = spatial_mix(Vec3::X * -4.0, Vec3::X, 2.0);
    assert!(near == 0.0 && (near - far - 6.02).abs() < 0.01 && right > 0.7 && left < -0.7);
    assert_eq!(misfire_gain(0, 0.2), 1.0);
    assert!((misfire_gain(4, 0.2) - 0.4).abs() < 1e-6 && misfire_gain(4, 0.7) == 1.0);
}

#[test]
fn the_cab_muffles_and_the_garage_and_pit_echo() {
    let outside = Vec3::new(2.0, 1.64, 14.0);
    assert_eq!(acoustics(false, true, outside), Acoustics { cutoff_hz: CUTOFF_OPEN_HZ, reverb_mix: 0.0 });
    assert_eq!(acoustics(true, false, outside).cutoff_hz, CUTOFF_CAB_HZ);
    assert_eq!(acoustics(true, true, outside).cutoff_hz, CUTOFF_CAB_OPEN_HZ);
    assert_eq!(acoustics(false, false, Vec3::new(2.0, 1.64, 0.0)).reverb_mix, 0.30);
    // Above the pit is still the garage; down in it is not.
    assert_eq!(acoustics(false, false, Vec3::new(0.0, 1.64, -2.0)).reverb_mix, 0.30);
    assert_eq!(acoustics(false, false, Vec3::new(0.0, 0.06, 0.0)).reverb_mix, 0.45);
    assert_eq!(acoustics(false, false, Vec3::new(0.0, 1.64, 8.0)).reverb_mix, 0.0);
}

#[test]
fn closing_the_last_door_muffles_the_cab_at_once() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).init_resource::<EngineSimState>();
    add_acoustics(&mut app);
    app.world_mut().resource_mut::<EngineSimState>().driving_mode = true;
    app.world_mut().spawn((FirstPersonPlayer { yaw: 0.0, pitch: 0.0, crouching: false, bob_phase: 0.0 }, Transform::default()));
    app.world_mut().spawn((PlayerCamera, GlobalTransform::from_xyz(2.0, 1.6, 14.0)));
    let part = DetachablePart {
        name: "Part_Body_Door_FR".to_owned(),
        module: VehicleModule::BodyBukhanka,
        installed: true,
        required_bolts: Vec::new(),
        mass_kg: 24.0,
        mount_parent: None,
        mount_local_tf: Transform::default(),
    };
    let hinge = HingePart {
        kind: HingeKind::DoorFR,
        axis: Vec3::Y,
        closed_rotation: Quat::IDENTITY,
        open_angle_rad: 1.2,
        progress: 0.0,
        is_open: false,
    };
    let door = app.world_mut().spawn((part, hinge)).id();
    let cutoff = |app: &mut App| {
        app.update();
        app.world().resource::<Acoustics>().cutoff_hz
    };
    assert_eq!(cutoff(&mut app), CUTOFF_CAB_HZ);
    app.world_mut().get_mut::<HingePart>(door).unwrap().is_open = true;
    assert_eq!(cutoff(&mut app), CUTOFF_CAB_OPEN_HZ);
    app.world_mut().get_mut::<HingePart>(door).unwrap().is_open = false;
    assert_eq!(cutoff(&mut app), CUTOFF_CAB_HZ);
    // A door that is off the van leaves its doorway open.
    app.world_mut().get_mut::<DetachablePart>(door).unwrap().installed = false;
    assert_eq!(cutoff(&mut app), CUTOFF_CAB_OPEN_HZ);
}

#[test]
fn every_clip_is_in_the_repository_heard_and_centred() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio");
    for name in CLIPS.into_iter().chain(ImpactClip::ALL.map(ImpactClip::file)) {
        let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        assert_eq!(&bytes[..4], b"RIFF", "{name}");
        assert_eq!((word(22), word(34)), (1, 16), "{name}: mono, 16 bit");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 44_100, "{name}");
        let samples: Vec<f32> = bytes[44..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).collect();
        let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        assert!(peak > 0.3 && peak < 0.96 && mean.abs() < 0.01, "{name}: peak {peak}, mean {mean}");
    }
}

#[test]
fn no_loop_falls_still_before_it_wraps() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio");
    // The first twelve of `CLIPS` are the ones that loop.
    for name in &CLIPS[..12] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let samples: Vec<f32> = bytes[44..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]]))).collect();
        let stir = |w: &[f32]| w.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f32>() / (w.len() - 1) as f32;
        let end = stir(&samples[samples.len() - 176..]) / stir(&samples);
        let step = (samples[0] - samples[samples.len() - 1]).abs();
        let steepest = samples.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f32::max);
        assert!(end > 0.3, "{name}: the last 4 ms stir {end:.2} of the usual");
        assert!(step <= steepest * 1.2, "{name}: a click of {step} at the wrap, {steepest} at most inside");
    }
}

#[test]
fn the_game_writes_no_sound_files() {
    for source in [
        include_str!("../src/bukhanka/audio.rs"),
        include_str!("../src/bukhanka/impact_audio.rs"),
        include_str!("../src/bukhanka/belt_audio.rs"),
        include_str!("../src/bukhanka/tyre_audio.rs"),
    ] {
        assert!(!source.contains("fs::write") && !source.contains("create_dir_all"));
    }
}
