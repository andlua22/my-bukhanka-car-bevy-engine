use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use my_golf_4_car::catalog::{self, ALL_PARTS};
use my_golf_4_car::driving::{DriveInput, DrivingState};
use my_golf_4_car::passport::GOLF4_2001_PASSPORT;
use my_golf_4_car::powertrain::{
    EcuInputs, EngineFluids, Gear02K, PowertrainState, azd_engine_torque_nm, azd_idle_target_rpm,
    evaluate_azd_ecu,
};
use my_golf_4_car::winter::{RoadSurface, surface_at};
use my_golf_4_car::{GameMode, MyGolf4HeadlessSimPlugin};
use std::collections::HashSet;
use std::time::Duration;

#[test]
fn test_etka_catalog_covers_all_92_parts_and_no_self_cycles() {
    assert_eq!(
        ALL_PARTS.len(),
        92,
        "All 6 glTFs contain 92 Part_*/Harness_* nodes (24 chassis + 68 powertrain/wiring)"
    );
    let mut seen = HashSet::new();
    for p in ALL_PARTS {
        assert!(seen.insert(p.id), "Duplicate part id: {}", p.id);
        assert!(!p.name_uk.is_empty(), "Missing Ukrainian name for {}", p.id);
        assert!(!p.oem_etka.is_empty(), "Missing ETKA number for {}", p.id);
        assert!(p.exploded_offset_gltf.is_finite(), "NaN offset on {}", p.id);
        assert!(
            !p.blocked_by_for_removal.contains(&p.id),
            "Self removal cycle on {}",
            p.id
        );
        assert!(
            !p.install_requires.contains(&p.id),
            "Self install cycle on {}",
            p.id
        );
    }
}

#[test]
fn test_2001_golf4_azd_technical_passport_specs() {
    let p = &GOLF4_2001_PASSPORT;
    assert_eq!(p.year, 2001);
    assert_eq!(p.displacement_cc, 1598);
    assert!((p.bore_mm - 76.5).abs() < 0.01);
    assert!((p.stroke_mm - 86.9).abs() < 0.01);
    assert!((p.compression_ratio - 11.5).abs() < 0.01);
    assert!((p.power_kw - 77.0).abs() < 0.01);
    assert!((p.torque_nm - 148.0).abs() < 0.01);
    assert_eq!(p.length_mm, 4149);
    assert_eq!(p.width_mm, 1735);
    assert_eq!(p.height_mm, 1439);
    assert_eq!(p.wheelbase_mm, 2511);
    assert!((p.curb_weight_kg - 1125.0).abs() < 0.1);
    assert_eq!(p.gearbox_ratios, [3.455, 1.944, 1.370, 1.032, 0.850]);
    assert!((p.final_drive - 4.250).abs() < 0.001);
}

#[test]
fn test_assembly_dependencies_and_hierarchy() {
    let mut installed: HashSet<String> = ALL_PARTS.iter().map(|p| p.id.to_owned()).collect();

    let blockers = catalog::blocking_parts_for_removal("Part_AZD_CamCarrierCover", &installed);
    assert!(blockers.contains(&"Part_InEx_EngineCoverAirbox"));
    assert!(blockers.contains(&"Part_AZD_IgnitionCoil_1"));

    let head_blockers = catalog::blocking_parts_for_removal("Part_AZD_CylinderHead", &installed);
    assert!(head_blockers.contains(&"Part_AZD_CamCarrierCover"));
    assert!(head_blockers.contains(&"Part_AZD_TimingBelt_Main"));

    installed.remove("Part_InEx_EngineCoverAirbox");
    for i in 1..=4 {
        installed.remove(&format!("Part_AZD_IgnitionCoil_{}", i));
    }
    assert!(catalog::blocking_parts_for_removal("Part_AZD_CamCarrierCover", &installed).is_empty());

    installed.remove("Part_AZD_CylinderHead");
    installed.remove("Part_Block_HeadGasket");
    let missing = catalog::missing_parents_for_install("Part_AZD_CylinderHead", &installed);
    assert!(missing.contains(&"Part_Block_HeadGasket"));
}

#[test]
fn test_azd_4mv_ecu_cold_start_and_3cyl_misfire() {
    // Cold-start enrichment idle check
    let cold_idle = azd_idle_target_rpm(-14.0);
    let warm_idle = azd_idle_target_rpm(90.0);
    assert!(cold_idle > 1100.0, "Cold fast-idle should exceed 1100 rpm, got {}", cold_idle);
    assert!((warm_idle - 750.0).abs() < 5.0, "Warm idle should be ~750 rpm, got {}", warm_idle);

    let fluids = EngineFluids::default();
    let full = EcuInputs::all_assembled_and_wired();
    let diag = evaluate_azd_ecu(&full, &fluids);
    assert!(diag.has_power && diag.can_crank && diag.can_run && diag.can_drive);
    assert_eq!(diag.firing_cylinders, 4);
    assert!(diag.dtc_codes.is_empty());

    let mut missing_coil3 = full.clone();
    missing_coil3.installed_parts.remove("Part_AZD_IgnitionCoil_3");
    let d3 = evaluate_azd_ecu(&missing_coil3, &fluids);
    assert!(d3.can_run);
    assert_eq!(d3.firing_cylinders, 3);
    assert!(d3.dtc_codes.iter().any(|c| c.contains("P0303")));
    assert!(azd_engine_torque_nm(4500.0, 1.0, 3) < azd_engine_torque_nm(4500.0, 1.0, 4) * 0.75);

    let mut no_g28 = full;
    no_g28.connected_conns.remove("Conn_CrankSensor_G28");
    let d_g28 = evaluate_azd_ecu(&no_g28, &fluids);
    assert!(!d_g28.can_run);
    assert!(d_g28.dtc_codes.iter().any(|c| c.contains("P0335")));
}

#[test]
fn test_02k_winter_driving_asphalt_vs_ice_grip() {
    assert_eq!(surface_at(Vec3::new(0.0, 0.0, -50.0)), RoadSurface::WinterAsphalt);
    assert_eq!(surface_at(Vec3::new(0.0, 0.0, -148.0)), RoadSurface::BlackIce);
    assert!(RoadSurface::BlackIce.grip() < RoadSurface::WinterAsphalt.grip() * 0.5);

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(StatesPlugin)
        .add_plugins(MyGolf4HeadlessSimPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));

    app.world_mut()
        .resource_mut::<NextState<GameMode>>()
        .set_if_different(GameMode::Driving);
    app.update();

    {
        let mut pt = app.world_mut().resource_mut::<PowertrainState>();
        pt.engine_running = true;
        pt.can_drive = true;
        pt.firing_cylinders = 4;
        pt.rpm = 1200.0;
    }
    {
        let mut drv = app.world_mut().resource_mut::<DrivingState>();
        drv.position = Vec3::new(0.0, 0.0, -30.0);
        drv.gear = Gear02K::First;
        drv.auto_shift = true;
    }
    {
        let mut inp = app.world_mut().resource_mut::<DriveInput>();
        inp.throttle = 1.0;
    }

    for _ in 0..480 {
        app.update();
    }

    let drv = app.world().resource::<DrivingState>();
    let kmh = drv.speed_kmh();
    assert!(kmh > 65.0, "Expected > 65 km/h after 8s WOT, got {:.1}", kmh);
    assert!(
        matches!(drv.gear, Gear02K::Second | Gear02K::Third | Gear02K::Fourth),
        "Expected 02K auto-shift beyond 1st gear, got {:?}",
        drv.gear
    );

    // Move onto black-ice patch and slam full brake -> verify ABS/ASR wheel_slip triggers!
    {
        let mut drv_m = app.world_mut().resource_mut::<DrivingState>();
        drv_m.position = Vec3::new(0.0, 0.0, -148.0);
        let mut inp = app.world_mut().resource_mut::<DriveInput>();
        inp.throttle = 0.0;
        inp.brake = 1.0;
    }
    app.update();
    let drv_ice = app.world().resource::<DrivingState>();
    assert_eq!(drv_ice.surface, RoadSurface::BlackIce);
    assert!(drv_ice.wheel_slip, "Expected wheel_slip on black ice under full braking");
}
