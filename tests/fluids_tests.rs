//! Phase 6: no litre appears or disappears, a dry engine seizes, a healthy one keeps its heat.

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use my_golf_4_car::bukhanka::orders::{OrdersState, shop_price};
use my_golf_4_car::bukhanka::assets::{BoltSocket, BukhankaRegistry, DetachablePart, HingeKind, HingePart, VehicleModule};
use my_golf_4_car::bukhanka::engine_heat::{
    CRANK_PARTS, Cooling, FIRST_TO_STARVE, bearing_wear_per_s, boil_off_lps, coolant_step, gasket_heat_s, heat_torque_factor, oil_pressure_bar, seized,
};
use avian3d::prelude::ColliderDisabled;
use my_golf_4_car::bukhanka::fluids::{
    FluidServicePoint, ServicePointKind,
    FluidContainer, FluidDroplet, FluidKind, FluidSystemPlugin, OilDrainPanMarker, SpillDecal, VehicleFluids,
    DIPSTICK_MAX_M, DIPSTICK_MIN_M, DipstickFilm, dipstick_wet_m, drain_flow_lps, oil_at, pour_amount, puddle_radius, ray_miss, slick_scale,
};

const DT: f32 = 1.0 / 60.0;



fn yard() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>()
        .init_resource::<BukhankaRegistry>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(DT)))
        .add_plugins(FluidSystemPlugin);
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn slack_drain_bolt(app: &mut App) -> Entity {
    app.world_mut()
        .spawn(BoltSocket {
            name: "Socket_Bolt_M10_DrainPlug".to_owned(),
            wrench_mm: 17,
            tightness: 0.0,
            occupied: true,
            bolt_entity: None,
            rest_local_pos: Vec3::ZERO,
            rest_local_rot: Quat::IDENTITY,
            parent_part: None,
            is_wheel_lug: None,
            is_hose_clamp: false,
        })
        .id()
}

fn pan(app: &mut App, liters: f32) -> Entity {
    // On the floor of the pit, under the plug.
    let at = Transform::from_xyz(0.045, -1.58, 0.88);
    let body = FluidContainer { kind: FluidKind::MotorOil, liters, max_liters: 9.0 };
    app.world_mut().spawn((OilDrainPanMarker, body, at, GlobalTransform::from(at))).id()
}

/// Every litre of anything there is: in the van, dripping, falling, lying and held.
fn everything(app: &mut App) -> f32 {
    let world = app.world_mut();
    let fluids = world.resource::<VehicleFluids>().clone();
    let mut total = fluids.total_liters();
    total += world.query::<&FluidDroplet>().iter(world).map(|d| d.volume_l).sum::<f32>();
    total += world.query::<&SpillDecal>().iter(world).map(|s| s.litres).sum::<f32>();
    total += world.query::<&FluidContainer>().iter(world).map(|c| c.liters).sum::<f32>();
    total
}

fn run(app: &mut App, seconds: f32) {
    for _ in 0..(seconds / DT) as u32 {
        app.update();
    }
}

#[test]
fn draining_into_the_pan_loses_nothing_and_leaves_the_floor_clean() {
    let mut app = yard();
    slack_drain_bolt(&mut app);
    let pan = pan(&mut app, 0.0);
    let before = everything(&mut app);
    for _ in 0..24 {
        run(&mut app, 5.0);
        assert!((everything(&mut app) - before).abs() < 0.001, "{} of {before} L", everything(&mut app));
    }
    assert!(app.world().resource::<VehicleFluids>().oil_liters < 0.001);
    let held = app.world().get::<FluidContainer>(pan).unwrap().liters;
    assert!((held - 4.8).abs() < 0.001, "the pan has {held} L");
    assert_eq!(app.world_mut().query::<&SpillDecal>().iter(app.world()).count(), 0);
}

#[test]
fn draining_onto_the_floor_and_over_a_full_pan_loses_nothing() {
    for held in [None, Some(7.0)] {
        let mut app = yard();
        slack_drain_bolt(&mut app);
        let pan = held.map(|litres| pan(&mut app, litres));
        let before = everything(&mut app);
        run(&mut app, 120.0);
        assert!((everything(&mut app) - before).abs() < 0.001, "{} of {before} L", everything(&mut app));
        let spilt: f32 = app.world_mut().query::<&SpillDecal>().iter(app.world()).map(|s| s.litres).sum();
        match pan {
            // The pan takes 2 of the 4.8 litres and the rest runs over.
            Some(pan) => {
                assert!((app.world().get::<FluidContainer>(pan).unwrap().liters - 9.0).abs() < 0.001);
                assert!((spilt - 2.8).abs() < 0.001, "{spilt}");
            }
            None => assert!((spilt - 4.8).abs() < 0.001, "{spilt}"),
        }
    }
}

fn drip(app: &mut App, kind: FluidKind, at: Vec3, volume_l: f32) {
    let drop = FluidDroplet { kind, vel: Vec3::ZERO, volume_l, age: 0.0 };
    app.world_mut().spawn((drop, Transform::from_translation(at)));
}

#[test]
fn with_every_slick_in_use_a_new_one_keeps_its_own_fluid_and_no_slick_slides() {
    let mut app = yard();
    let before = everything(&mut app);
    for i in 0..24 {
        drip(&mut app, FluidKind::MotorOil, Vec3::new(3.0 * i as f32, 0.05, 40.0), 0.01 * (i + 1) as f32);
    }
    run(&mut app, 1.0);
    let slicks = |app: &mut App| -> Vec<(FluidKind, f32, Vec3)> {
        app.world_mut().query::<(&SpillDecal, &Transform)>().iter(app.world()).map(|(s, t)| (s.kind, s.litres, t.translation)).collect()
    };
    let laid = slicks(&mut app);
    assert_eq!(laid.len(), 24);
    let poured = laid.iter().map(|s| s.1).sum::<f32>();
    drip(&mut app, FluidKind::Coolant, Vec3::new(0.0, 0.05, -30.0), 0.5);
    run(&mut app, 1.0);
    let now = slicks(&mut app);
    assert_eq!(now.len(), 24);
    let coolant: Vec<_> = now.iter().filter(|s| s.0 == FluidKind::Coolant).collect();
    assert_eq!(coolant.len(), 1);
    assert!((coolant[0].1 - 0.5).abs() < 1e-4 && (coolant[0].2.z + 30.0).abs() < 0.01, "{coolant:?}");
    // The oil is all still oil, and every slick of it lies where it lay.
    let oil: Vec<_> = now.iter().filter(|s| s.0 == FluidKind::MotorOil).collect();
    assert!((oil.iter().map(|s| s.1).sum::<f32>() - poured).abs() < 1e-4);
    for s in oil {
        assert!(laid.iter().any(|l| l.2.distance(s.2) < 1e-5), "{:?} moved", s.2);
    }
    assert!((everything(&mut app) - before - poured - 0.5).abs() < 0.001);
}

#[test]
fn a_pan_is_named_for_what_it_mostly_holds() {
    let mut app = yard();
    let pan = pan(&mut app, 0.0);
    let over = Vec3::new(0.045, -1.50, 0.88);
    let kind = |app: &App| app.world().get::<FluidContainer>(pan).unwrap().kind;
    let add = |app: &mut App, what, litres| {
        drip(app, what, over, litres);
        run(app, 0.5);
    };
    add(&mut app, FluidKind::Coolant, 0.2);
    assert_eq!(kind(&app), FluidKind::Coolant);
    add(&mut app, FluidKind::MotorOil, 4.0);
    assert_eq!(kind(&app), FluidKind::MotorOil);
    add(&mut app, FluidKind::Coolant, 0.01);
    assert_eq!(kind(&app), FluidKind::MotorOil);
    add(&mut app, FluidKind::Coolant, 4.2);
    assert_eq!(kind(&app), FluidKind::Coolant);
    // Poured nearly all away, it is still mostly coolant, and takes a little oil without a new name.
    app.world_mut().get_mut::<FluidContainer>(pan).unwrap().liters = 0.5;
    add(&mut app, FluidKind::MotorOil, 0.01);
    assert_eq!(kind(&app), FluidKind::Coolant);
    add(&mut app, FluidKind::MotorOil, 0.5);
    assert_eq!(kind(&app), FluidKind::MotorOil);
}

#[test]
fn two_leaks_with_every_slick_in_use_each_keep_their_own() {
    let mut app = yard();
    for i in 0..24 {
        let kind = if i % 2 == 0 { FluidKind::MotorOil } else { FluidKind::Gasoline };
        drip(&mut app, kind, Vec3::new(3.0 * i as f32, 0.05, 40.0), 0.05);
    }
    run(&mut app, 8.0);
    let (fuel_at, oil_at) = (Vec3::new(0.0, 0.05, -30.0), Vec3::new(20.0, 0.05, -30.0));
    for _ in 0..10 {
        drip(&mut app, FluidKind::Gasoline, fuel_at, 0.002);
        run(&mut app, 0.2);
        drip(&mut app, FluidKind::MotorOil, oil_at, 0.002);
        run(&mut app, 0.2);
    }
    for at in [fuel_at, oil_at] {
        let under: Vec<f32> = app
            .world_mut()
            .query::<(&SpillDecal, &Transform)>()
            .iter(app.world())
            .filter(|(_, t)| Vec2::new(t.translation.x - at.x, t.translation.z - at.z).length() < 0.1)
            .map(|(s, _)| s.litres)
            .collect();
        assert!(under.len() == 1 && (under[0] - 0.02).abs() < 1e-4, "{under:?} under {at}");
    }
}

#[test]
fn a_dry_engine_can_be_repaired_from_the_money_a_new_game_starts_with() {
    let bill = shop_price("Item_Spare_Piston").unwrap() + shop_price("Item_Spare_ConRod").unwrap();
    assert!(bill <= OrdersState::default().money_uah, "{bill}");
    let mut fitted = [Some(1.0); 8];
    for name in FIRST_TO_STARVE {
        fitted[CRANK_PARTS.iter().position(|&p| p == name).unwrap()] = Some(0.0);
    }
    assert!(seized(false, fitted));
    // The two new ones, and it turns again.
    assert!(!seized(true, [Some(1.0); 8]));
}

#[test]
fn a_slow_weep_is_counted_to_the_drop() {
    let mut app = yard();
    let clamp = app.world_mut().spawn_empty().id();
    app.world_mut().entity_mut(clamp).insert(BoltSocket {
        name: "Socket_Bolt_M6_HoseClamp_Upper_01".to_owned(),
        wrench_mm: 10,
        tightness: 0.0,
        occupied: true,
        bolt_entity: None,
        rest_local_pos: Vec3::ZERO,
        rest_local_rot: Quat::IDENTITY,
        parent_part: None,
        is_wheel_lug: None,
        is_hose_clamp: true,
    });
    let before = everything(&mut app);
    run(&mut app, 30.0);
    let lost = 10.6 - app.world().resource::<VehicleFluids>().coolant_liters;
    assert!((lost - 0.45).abs() < 0.01, "0.015 L/s for 30 s, not {lost}");
    assert!((everything(&mut app) - before).abs() < 0.001, "{} of {before} L", everything(&mut app));
}

#[test]
fn the_drain_runs_at_the_plug_and_slower_as_it_empties() {
    assert!((drain_flow_lps(1.0) - 0.14).abs() < 1e-6);
    assert!((drain_flow_lps(0.25) - 0.07).abs() < 1e-6);
    assert_eq!(drain_flow_lps(0.0), 0.0);
    let mut app = yard();
    slack_drain_bolt(&mut app);
    run(&mut app, 0.5);
    let drops: Vec<Vec3> = app.world_mut().query_filtered::<&Transform, With<FluidDroplet>>().iter(app.world()).map(|t| t.translation).collect();
    assert!(!drops.is_empty());
    for d in drops {
        assert!((d.x - 0.045).abs() < 1e-3 && (d.z - 0.88).abs() < 1e-3, "{d}");
    }
    // From 4.8 of 5.5 L the sump is dry after 2·√(4.8·5.5)/0.14 = 73 s.
    run(&mut app, 70.0);
    assert!(app.world().resource::<VehicleFluids>().oil_liters > 0.0);
    run(&mut app, 4.0);
    assert!(app.world().resource::<VehicleFluids>().oil_liters < 0.001);
}

#[test]
fn a_pan_on_its_side_catches_nothing() {
    let mut app = yard();
    slack_drain_bolt(&mut app);
    let pan = pan(&mut app, 0.0);
    let at = Transform::from_xyz(0.045, -1.5, 0.88).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
    app.world_mut().entity_mut(pan).insert((at, GlobalTransform::from(at)));
    run(&mut app, 10.0);
    assert_eq!(app.world().get::<FluidContainer>(pan).unwrap().liters, 0.0);
    assert!(app.world_mut().query::<&SpillDecal>().iter(app.world()).map(|s| s.litres).sum::<f32>() > 0.3);
}

#[test]
fn a_drawn_dipstick_is_wet_as_far_as_the_oil_stands() {
    assert_eq!(dipstick_wet_m(3.5), DIPSTICK_MIN_M);
    assert_eq!(dipstick_wet_m(5.5), DIPSTICK_MAX_M);
    assert_eq!(dipstick_wet_m(1.0), 0.0);
    let mut app = yard();
    let stick = app
        .world_mut()
        .spawn(DetachablePart {
            name: "Part_UMZ417_Dipstick".to_owned(),
            module: VehicleModule::EngineUmz417,
            installed: true,
            required_bolts: Vec::new(),
            mass_kg: 0.08,
            mount_parent: None,
            mount_local_tf: Transform::IDENTITY,
        })
        .id();
    app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert("Part_UMZ417_Dipstick".to_owned(), stick);
    let film = |app: &mut App| {
        app.update();
        // The pieces of oil and the two marks, and how much rod the oil covers.
        let pieces: Vec<f32> = app.world_mut().query_filtered::<&Transform, With<DipstickFilm>>().iter(app.world()).map(|t| t.scale.y).collect();
        let marks = pieces.iter().filter(|&&long| (long - 0.003).abs() < 1e-5).count();
        (marks, pieces.iter().sum::<f32>() - marks as f32 * 0.003)
    };
    assert_eq!(film(&mut app), (0, 0.0), "in its tube it shows nothing");
    for (litres, wet) in [(4.8, 0.066), (2.5, 0.02), (0.0, 0.0)] {
        app.world_mut().resource_mut::<VehicleFluids>().oil_liters = litres;
        app.world_mut().get_mut::<DetachablePart>(stick).unwrap().installed = false;
        let (marks, covered) = film(&mut app);
        assert_eq!(marks, 2);
        assert!((covered - wet).abs() < 1e-4, "{litres} L: {covered} m");
        // It shows what was in the sump when it was drawn.
        app.world_mut().resource_mut::<VehicleFluids>().oil_liters = 5.5;
        assert!((film(&mut app).1 - wet).abs() < 1e-4);
        app.world_mut().get_mut::<DetachablePart>(stick).unwrap().installed = true;
        assert_eq!(film(&mut app), (0, 0.0), "put back, it is wiped");
    }
}

// ---- oil pressure and seizure ----

/// Seconds at this speed and oil level until new bearings are gone, up to `limit`.
fn seconds_to_seize(oil_l: f32, rpm: f32, limit: f32) -> Option<f32> {
    let (mut left, mut t) = (1.0_f32, 0.0);
    while t < limit {
        left -= bearing_wear_per_s(oil_pressure_bar(oil_l, 1.0, rpm, 90.0), rpm) * DT;
        t += DT;
        if left <= 0.0 {
            return Some(t);
        }
    }
    None
}

#[test]
fn no_oil_at_3000_rpm_seizes_in_25_seconds() {
    let t = seconds_to_seize(0.0, 3000.0, 100.0).expect("it never seized");
    assert!((t - 25.0).abs() < 0.5, "{t} s");
    // At a slow idle there is too little load on the bearings.
    assert_eq!(seconds_to_seize(0.0, 730.0, 600.0), None);
}

#[test]
fn a_healthy_engine_keeps_its_pressure() {
    for rpm in [1210.0, 2500.0, 4500.0] {
        for filter in [0.0, 1.0] {
            for temp in [-6.0, 90.0, 125.0] {
                let p = oil_pressure_bar(4.8, filter, rpm, temp);
                assert!(p >= 0.5 && p <= 6.0, "{p} bar at {rpm} rpm, filter {filter}, {temp} °C");
            }
        }
    }
    assert_eq!(oil_pressure_bar(4.8, 1.0, 0.0, 20.0), 0.0);
    assert_eq!(oil_pressure_bar(0.3, 1.0, 3000.0, 90.0), 0.0);
}

#[test]
fn a_seized_engine_needs_all_its_pistons_and_rods_made_good() {
    let new = [Some(1.0); 8];
    assert!(!seized(false, new));
    let mut ruined = new;
    ruined[2] = Some(0.0);
    assert!(seized(false, ruined));
    // Taking the ruined one out does not free it.
    let mut out = new;
    out[2] = None;
    assert!(seized(true, out));
    assert!(!seized(true, new));
    // One simply taken out of a sound engine does not seize it.
    assert!(!seized(false, out));
}

// ---- heat ----

fn parked(ambient_c: f32, rpm: f32) -> Cooling {
    Cooling {
        ambient_c,
        rpm,
        throttle: if rpm > 1000.0 { 0.3 } else { 0.0 },
        speed_mps: 0.0,
        coolant_fill: 10.6 / 12.0,
        belt: true,
        running: true,
        dry: false,
    }
}

fn after(mut temp: f32, c: &Cooling, seconds: f32) -> f32 {
    for _ in 0..(seconds / DT) as u32 {
        temp = coolant_step(temp, c, DT);
    }
    temp
}

#[test]
fn a_healthy_engine_parked_stays_between_78_and_95() {
    for rpm in [730.0, 2500.0, 3500.0] {
        for ambient in [-6.0, 8.0, 12.0] {
            let c = parked(ambient, rpm);
            let warm = after(ambient, &c, 1200.0);
            assert!((78.0..=95.0).contains(&warm), "{warm} °C at {rpm} rpm in {ambient} °C");
            let later = after(warm, &c, 60.0);
            assert!((later - warm).abs() < 0.5, "still moving at {rpm} rpm: {warm} -> {later}");
        }
    }
}

#[test]
fn a_broken_belt_or_an_empty_radiator_boils() {
    for c in [
        Cooling { belt: false, ..parked(12.0, 2500.0) },
        Cooling { coolant_fill: 0.1, ..parked(12.0, 2500.0) },
    ] {
        assert!(after(85.0, &c, 180.0) > 125.0, "{c:?}");
    }
    // And a stopped one cools to the air around it.
    let off = Cooling { running: false, rpm: 0.0, ..parked(-6.0, 0.0) };
    assert!(after(90.0, &off, 1800.0) < 0.0);
}

#[test]
fn a_boiling_engine_loses_coolant_torque_and_then_its_head_gasket() {
    assert_eq!(boil_off_lps(105.0), 0.0);
    assert!((boil_off_lps(110.0) - 0.02).abs() < 1e-6 && (boil_off_lps(125.0) - 0.08).abs() < 1e-6);
    assert_eq!(heat_torque_factor(false, false), 1.0);
    assert!((heat_torque_factor(true, false) - 0.8).abs() < 1e-6);
    let mut spent = 0.0;
    for _ in 0..(19.0 / DT) as u32 {
        spent = gasket_heat_s(spent, 126.0, DT);
    }
    assert!(spent < 20.0);
    // A cool-off starts the count again.
    assert_eq!(gasket_heat_s(spent, 124.0, DT), 0.0);
}

// ---- pouring ----
#[test]
fn pouring_takes_no_more_than_is_held_or_fits() {
    assert_eq!(pour_amount(0.45, 1.0, 5.0, 9.0), 0.45);
    assert_eq!(pour_amount(0.45, 1.0, 0.2, 9.0), 0.2);
    assert_eq!(pour_amount(0.45, 1.0, 5.0, 0.1), 0.1);
    assert_eq!(pour_amount(0.45, 1.0, 5.0, -0.1), 0.0);
}

#[test]
fn the_line_of_sight_misses_a_neck_by_its_distance_from_it() {
    let (eye, ahead) = (Vec3::ZERO, Vec3::NEG_Z);
    assert!((ray_miss(eye, ahead, Vec3::new(0.08, 0.0, -1.0), 2.2).unwrap() - 0.08).abs() < 1e-6);
    assert_eq!(ray_miss(eye, ahead, Vec3::new(0.0, 0.0, 1.0), 2.2), None);
    assert_eq!(ray_miss(eye, ahead, Vec3::new(0.0, 0.0, -3.0), 2.2), None);
}

#[test]
fn the_oil_filler_and_dipstick_wait_for_the_doghouse_to_be_open() {
    let mut app = yard();
    let part = |name: &str| DetachablePart {
        name: name.to_owned(),
        module: VehicleModule::BodyBukhanka,
        installed: true,
        required_bolts: Vec::new(),
        mass_kg: 1.0,
        mount_parent: None,
        mount_local_tf: Transform::IDENTITY,
    };
    let cover = app
        .world_mut()
        .spawn((
            part("Part_Body_EngineDoghouse"),
            HingePart {
                kind: HingeKind::EngineDoghouse,
                axis: Vec3::Z,
                closed_rotation: Quat::IDENTITY,
                open_angle_rad: 1.5,
                progress: 0.0,
                is_open: false,
            },
        ))
        .id();
    let tank = app.world_mut().spawn(part("Part_Fuel_Tank_Right")).id();
    let mut registry = app.world_mut().resource_mut::<BukhankaRegistry>();
    registry.parts_by_name.insert("Part_Body_EngineDoghouse".to_owned(), cover);
    registry.parts_by_name.insert("Part_Fuel_Tank_Right".to_owned(), tank);
    use ServicePointKind::{FuelFillerRight, OilDipstick, OilFiller, RadiatorCap};
    let points = [OilFiller, OilDipstick, RadiatorCap, FuelFillerRight]
        .map(|kind| app.world_mut().spawn((FluidServicePoint { kind }, Transform::default())).id());
    let shut = |app: &mut App| {
        run(app, 0.1);
        points.map(|p| app.world().get::<ColliderDisabled>(p).is_some())
    };
    assert_eq!(shut(&mut app), [true, true, false, false]);
    app.world_mut().get_mut::<HingePart>(cover).unwrap().is_open = true;
    assert_eq!(shut(&mut app), [false; 4]);
    app.world_mut().get_mut::<HingePart>(cover).unwrap().is_open = false;
    app.world_mut().get_mut::<DetachablePart>(cover).unwrap().installed = false;
    app.world_mut().get_mut::<DetachablePart>(tank).unwrap().installed = false;
    assert_eq!(shut(&mut app), [false, false, false, true]);
}

// ---- puddles ----
#[test]
fn a_puddle_is_two_millimetres_deep_up_to_its_widest() {
    assert!((puddle_radius(1.0) - (0.001_f32 / (std::f32::consts::PI * 0.002)).sqrt()).abs() < 1e-6);
    assert!((puddle_radius(1.0) - 0.399).abs() < 0.001);
    assert_eq!(puddle_radius(50.0), 0.68);
}

#[test]
fn oil_underfoot_is_oil_within_the_slick_on_its_own_floor() {
    let oil = |kind| SpillDecal { kind, litres: 1.0, radius: 0.4, aspect: 0.5 };
    let at = Transform::from_xyz(2.0, 0.004, 1.0)
        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
        .with_scale(slick_scale(0.4, 0.5));
    let slick = (oil(FluidKind::MotorOil), at);
    let on = |p: Vec3| oil_at(p, [(&slick.0, &slick.1)]);
    // Turned a quarter, its long way is along z.
    assert!(on(Vec3::new(2.0, 0.0, 1.35)) && on(Vec3::new(2.15, 0.0, 1.0)));
    assert!(!on(Vec3::new(2.35, 0.0, 1.0)), "across it is half as wide");
    assert!(!on(Vec3::new(2.0, 0.6, 1.0)), "not in the air above it");
    let coolant = (oil(FluidKind::Coolant), at);
    assert!(!oil_at(Vec3::new(2.0, 0.0, 1.0), [(&coolant.0, &coolant.1)]));
}
