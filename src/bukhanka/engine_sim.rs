use bevy::prelude::*;

use super::engine_heat::{
    CRANK_PARTS, Cooling, FIRST_TO_STARVE, GASKET_SECONDS, bearing_wear_per_s, boil_off_lps, coolant_step, gasket_heat_s, oil_pressure_bar,
    seized,
};
use super::assets::{
    AnimCoolingFan, AnimGaugeNeedle, AnimLever, AnimSteeringWheel,
    BoltSocket, BukhankaRegistry, DetachablePart, GaugeKind, LeverKind,
};
use super::drivetrain::{DrivetrainState, gear_ratio};
use super::environment::{MudPatchZones, is_in_mud};
use super::fluids::{FuelTankSelect, VehicleFluids};
use super::flexible_wiring::{GROUND, Harness};
use super::gearbox_sim::{GearboxState, PartCondition, gap_above, gear_parts, grinds};
use super::input::{Action, Actions};
use super::i18n::{Arg, LocKey, Msg};
use super::surface::Surface;
use super::wear::{
    BELT_BROKEN, FUEL_FILTER_BLOCKED, PLUG_DEAD, ROTOR_DEAD, kind_of, worn,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum DriveMode {
    #[default]
    TwoWd,
    FourWdHigh,
    FourWdLow,
}

impl DriveMode {
    pub fn key(self) -> LocKey {
        match self {
            Self::TwoWd => LocKey::EngDriveTwoWd,
            Self::FourWdHigh => LocKey::EngDriveFourWdHigh,
            Self::FourWdLow => LocKey::EngDriveFourWdLow,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::TwoWd => Self::FourWdHigh,
            Self::FourWdHigh => Self::FourWdLow,
            Self::FourWdLow => Self::TwoWd,
        }
    }
}

/// Complete live UMZ-4178 engine, electrical check, transmission, 4x4 chassis & driving state.
#[derive(Resource, Debug, Clone)]
pub struct EngineSimState {
    pub driving_mode: bool,
    pub ignition_on: bool,
    pub starter_cranking: bool,
    /// Whether the key has a starter to turn: one fitted, with a battery that can drive it.
    pub starter_powered: bool,
    /// How long the cranked engine has been firing without yet running on its own.
    pub catch_s: f32,
    pub running: bool,
    pub seized: bool,
    pub choke: f32,
    pub throttle: f32,
    pub clutch: f32,
    pub rpm: f32,
    pub coolant_temp_c: f32,
    pub oil_pressure_bar: f32,
    pub battery_volts: f32,
    pub misfire_count: u8,
    pub headlights_on: bool,
    pub overheating: bool,
    pub oil_knocking: bool,
    /// Seconds spent hot enough to cost the head gasket, and whether it has.
    pub gasket_heat_s: f32,
    pub gasket_blown: bool,

    pub gear: i8, // -1 R, 0 N, 1..=4
    /// Where the lever rests in neutral: the gears `Q` and `E` reach from there.
    pub lever_gap: (i8, i8),
    pub drive_mode: DriveMode,
    pub handbrake: bool,

    // Real 4x4 chassis pose & kinematics over uneven terrain.
    pub veh_pos: Vec3,
    pub veh_yaw: f32,
    pub veh_speed: f32, // signed m/s along forward (+Z local)
    pub veh_pitch: f32,
    pub veh_roll: f32,
    pub steer_angle: f32,
    pub wheel_spin: f32,
    pub mud_factor: f32,

    // Why the engine fails to start, if something stops it.
    pub missing_reason: Option<Msg>,
    pub has_v_belt: bool,
    /// The alternator turns and its cable reaches the battery.
    pub charging: bool,
    pub spark_wire_short: bool,
    /// Current at the battery's positive post: fitted, earthed and not flat.
    pub battery_live: bool,
    pub cab_toggle_cooldown: f32,
    pub air_filter_ok: f32,
    pub fuel_filter_ok: f32,
    pub oil_filter_ok: f32,
    /// Condition of the fitted V-belt, 0 without one.
    pub belt_condition: f32,
    /// How far a clogged air filter has richened the mixture, 0..1.
    pub mixture_rich: f32,
    pub sputtering: bool,
    pub fan_angle: f32,
    pub cam_g_sway: Vec2,
    pub driver_cam_pos: Vec3,
    /// Surface under the van, refreshed by the physics step (used by the cab HUD).
    pub surface: super::surface::Surface,
    /// Outside air temperature, °C.
    pub ambient_temp_c: f32,
    /// Cabin air temperature, °C (starts cold, warms with the heater).
    pub cabin_temp_c: f32,
    /// Windscreen icing/fogging, 0 = clear, 1 = opaque.
    pub windshield_frost: f32,
}

impl Default for EngineSimState {
    fn default() -> Self {
        Self {
            lever_gap: (-1, 1),
            driving_mode: false,
            ignition_on: false,
            starter_cranking: false,
            starter_powered: false,
            catch_s: 0.0,
            running: false,
            seized: false,
            choke: 0.0,
            throttle: 0.0,
            clutch: 0.0,
            rpm: 0.0,
            coolant_temp_c: 22.0,
            oil_pressure_bar: 0.0,
            battery_volts: 12.6,
            misfire_count: 0,
            headlights_on: false,
            overheating: false,
            oil_knocking: false,
            gasket_heat_s: 0.0,
            gasket_blown: false,

            gear: 0,
            drive_mode: DriveMode::TwoWd,
            handbrake: false,

            veh_pos: Vec3::ZERO,
            veh_yaw: 0.0,
            veh_speed: 0.0,
            veh_pitch: 0.0,
            veh_roll: 0.0,
            steer_angle: 0.0,
            wheel_spin: 0.0,
            mud_factor: 0.0,

            missing_reason: None,
            has_v_belt: true,
            charging: true,
            spark_wire_short: false,
            battery_live: false,
            cab_toggle_cooldown: 0.0,
            air_filter_ok: 1.0,
            fuel_filter_ok: 1.0,
            oil_filter_ok: 1.0,
            belt_condition: 1.0,
            mixture_rich: 0.0,
            sputtering: false,
            fan_angle: 0.0,
            cam_g_sway: Vec2::ZERO,
            // True LHD (+X LEFT side in Bevy facing +Z!) aligned ahead of rebuilt driver seat backrest!
            driver_cam_pos: Vec3::new(0.60, 1.50, 1.16),
            surface: super::surface::Surface::Asphalt,
            // A clear day, with the van in the garage.
            ambient_temp_c: 12.0,
            cabin_temp_c: super::climate::GARAGE_CABIN_TARGET_C,
            windshield_frost: 0.0,
        }
    }
}

/// Alive UMZ-4178 engine simulation, starter/misfire/overheat/seizure,
/// raycast/terrain 4x4 physics, and real-time mechanical animations.
pub struct EngineSimPlugin;

impl Plugin for EngineSimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EngineSimState>()
            .init_resource::<Harness>()
            .init_resource::<GearboxState>()
            .init_resource::<DrivetrainState>()
            .add_systems(
            Update,
            (
                handle_driving_inputs,
                step_umz417_engine,
                step_4x4_vehicle_physics,
                animate_vehicle_mechanisms,
            )
                .chain(),
        );
    }
}

/// Nothing steers the van without it.
pub(crate) const STEERING_WHEEL: &str = "Part_Body_SteeringWheel";

/// Half of the needle sweep: minimum at -135 deg, maximum at +135 deg from straight up.
const GAUGE_HALF_SWEEP: f32 = 135.0 * std::f32::consts::PI / 180.0;
/// How fast a needle follows its value.
const GAUGE_SMOOTHING_PER_S: f32 = 6.0;

/// Needle pose for a value `0..=1` of the scale. The rest pose points straight up (+Y in Bevy).
///
/// Sign: Bevy (x, y, z) = Blender (x, z, -y), so the dial faces -Z and the driver looks along +Z.
/// Their right hand is then on -X. A positive turn about +Z carries the tip from +Y towards -X,
/// which the driver sees as clockwise.
pub fn needle_rotation(rest: Quat, value: f32) -> Quat {
    let angle = (value.clamp(0.0, 1.0) * 2.0 - 1.0) * GAUGE_HALF_SWEEP;
    rest * Quat::from_rotation_z(angle)
}

/// Current through the ammeter, A. Positive charges the battery.
pub fn ammeter_amps(ignition_on: bool, cranking: bool, running: bool, charging: bool) -> f32 {
    if cranking {
        -25.0
    } else if running {
        if charging { 10.0 } else { -10.0 }
    } else if ignition_on {
        -5.0
    } else {
        0.0
    }
}

/// Where a needle belongs on its scale, `0..=1`. `fuel` is the fill of the selected tank.
/// With the ignition off the electric gauges drop to their minimum (the ammeter reads 0 A, its
/// middle). The speedometer is driven by a cable and works without the key.
pub fn gauge_value(kind: GaugeKind, sim: &EngineSimState, fuel: f32) -> f32 {
    let on = |v: f32| if sim.ignition_on { v } else { 0.0 };
    let value = match kind {
        GaugeKind::Speedo => sim.veh_speed.abs() * 3.6 / 120.0,
        GaugeKind::Temp => on((sim.coolant_temp_c - 40.0) / 80.0),
        GaugeKind::Oil => on(sim.oil_pressure_bar / 6.0),
        GaugeKind::Fuel => on(fuel),
        GaugeKind::Ammeter => {
            let amps = ammeter_amps(sim.ignition_on, sim.starter_cranking, sim.running, sim.charging);
            (amps + 30.0) / 60.0
        }
    };
    value.clamp(0.0, 1.0)
}

/// What a gear change costs the synchroniser; without the clutch it is 1.8 times that.
const SHIFT_WEAR: f32 = 0.002;
/// What a refused, grinding one costs.
const GRIND_WEAR: f32 = 0.02;

/// Moves the lever to `want`: into the gear if the box has the parts and the two sides are close
/// enough in speed, otherwise into neutral.
fn shift(
    step: i8,
    clutch_down: bool,
    sim: &mut EngineSimState,
    hands: &mut super::inventory::HandsState,
    gb: &GearboxState,
    drive: &DrivetrainState,
    parts: &mut Query<(&DetachablePart, &mut PartCondition)>,
) {
    let from = sim.gear;
    let want = match from {
        0 if step > 0 => sim.lever_gap.1,
        0 => sim.lever_gap.0,
        _ => (from + step).clamp(-1, 4),
    };
    if want == from {
        return;
    }
    // The lever passes through neutral between two gears. With the clutch down it goes straight
    // on; without it, it stops there for the revs to be matched.
    if want == 0 || (from != 0 && !clutch_down) {
        sim.lever_gap = gap_above(if step > 0 { from } else { from - 1 });
        sim.gear = 0;
        return;
    }
    // The neutral beyond the refused gear, and the one short of it.
    let beyond = gap_above(if step > 0 { want } else { want - 1 });
    let short = gap_above(if step > 0 { want - 1 } else { want });
    let mut refuse = |sim: &mut EngineSimState, gap: (i8, i8), message: Msg| {
        hands.notify(message);
        hands.push_sfx(super::inventory::MechanicSfx::GearGrind);
        sim.lever_gap = gap;
        sim.gear = 0;
    };
    // A gear that is not there lets the lever go by.
    if let Err(message) = gb.check_gear_engage(want) {
        refuse(sim, beyond, message);
        return;
    }
    let (wheel, synchro) = gear_parts(want);
    let condition = synchro.map_or(0.0, |n| gb.condition(n));
    let (input, output) = (drive.input_shaft_omega, drive.output_omega(sim.drive_mode));
    let grinding = grinds(input, output, gear_ratio(want), condition, clutch_down);
    let wear = if grinding { GRIND_WEAR } else { SHIFT_WEAR * if clutch_down { 1.0 } else { 1.8 } };
    // Reverse has no synchroniser: its own teeth take it.
    let worn = synchro.or(if grinding { wheel } else { None });
    for (part, mut pc) in parts.iter_mut() {
        if part.installed && Some(part.name.as_str()) == worn {
            pc.condition = (pc.condition - wear).max(0.0);
        }
    }
    if !grinding {
        sim.gear = want;
    } else if clutch_down && step > 0 && input < output * gear_ratio(want) {
        // The clutch is down and the van is too fast for this gear: the next one up may go in.
        refuse(sim, beyond, LocKey::EngGrindTooFast.into());
    } else {
        refuse(sim, short, LocKey::EngGrindMatchRevs.into());
    }
}

/// The keys of the cab, and the only writer of `starter_cranking`.
pub(crate) fn handle_driving_inputs(
    time: Res<Time>,
    actions: Actions,
    mut cab: ResMut<super::cab_controls::CabControlsState>,
    mut sim: ResMut<EngineSimState>,
    mut fluids: ResMut<VehicleFluids>,
    mut hands: ResMut<super::inventory::HandsState>,
    gb: Res<GearboxState>,
    drive: Res<DrivetrainState>,
    mut gearbox_q: Query<(&DetachablePart, &mut PartCondition)>,
) {
    if sim.cab_toggle_cooldown > 0.0 {
        sim.cab_toggle_cooldown = (sim.cab_toggle_cooldown - time.delta_secs()).max(0.0);
    }
    // Allow headlight toggle (`L`) anytime, even outside inspecting the front!
    if actions.just_pressed(Action::Lights) {
        sim.headlights_on = !sim.headlights_on;
        hands.notify(if sim.headlights_on { LocKey::EngHeadlightsOn } else { LocKey::EngHeadlightsOff });
    }
    // The key springs back from START as soon as the click that holds it there ends, or the engine
    // runs. On foot `E` holds it as the button does.
    let held = actions.pressed(if sim.driving_mode { Action::CabUse } else { Action::Use });
    if cab.key_hold_start && (!held || sim.running) {
        cab.key_hold_start = false;
    }
    if !sim.driving_mode {
        sim.starter_cranking = cab.key_hold_start && sim.ignition_on && !sim.seized;
        sim.throttle = 0.0;
        return;
    }

    // Exit cab cleanly with F (sets cooldown so inventory.rs NEVER re-enters on the same frame!).
    if actions.just_pressed(Action::CabExit) && sim.cab_toggle_cooldown <= 0.0 {
        sim.driving_mode = false;
        sim.cab_toggle_cooldown = 0.40;
        hands.notify(LocKey::EngExitedCab);
        return;
    }

    if actions.just_pressed(Action::Ignition) {
        sim.ignition_on = !sim.ignition_on;
        if !sim.ignition_on {
            sim.running = false;
        }
        hands.notify(if sim.ignition_on { LocKey::EngIgnitionOn } else { LocKey::EngIgnitionOff });
    }
    sim.starter_cranking =
        sim.ignition_on && (actions.pressed(Action::Starter) || cab.key_hold_start) && !sim.seized;

    if actions.just_pressed(Action::Clutch) && gb.pedal(1.0) < 0.5 {
        hands.notify(LocKey::EngNoThrowoutBearing);
    }
    // A control that is off the van does nothing; the van says which.
    let off = |part: &str| LocKey::EngPartOff.with(Arg::name(part));
    if (actions.just_pressed(Action::SteerLeft) || actions.just_pressed(Action::SteerRight)) && gb.missing(STEERING_WHEEL) {
        hands.notify(off(STEERING_WHEEL));
    }
    let step = i8::from(actions.just_pressed(Action::GearUp)) - i8::from(actions.just_pressed(Action::GearDown));
    if step != 0 && gb.missing("Part_Drive_GearLever") {
        hands.notify(off("Part_Drive_GearLever"));
    } else if step != 0 {
        // The key itself: `sim.clutch` follows it only later in the frame.
        let pedal = actions.value(Action::Clutch);
        let clutch_down = gb.pedal(pedal) > 0.5;
        shift(step, clutch_down, &mut sim, &mut hands, &gb, &drive, &mut gearbox_q);
    }
    if actions.just_pressed(Action::DriveMode) {
        let low_lever = "Part_Drive_TransferLever_LowRange";
        let mut next = sim.drive_mode.next();
        // Without its lever the low range is passed by.
        if next == DriveMode::FourWdLow && gb.missing(low_lever) {
            next = next.next();
        }
        if gb.missing("Part_Drive_TransferLever_4WD") {
            hands.notify(off("Part_Drive_TransferLever_4WD"));
        } else if sim.drive_mode == DriveMode::FourWdLow && gb.missing(low_lever) {
            hands.notify(off(low_lever));
        } else {
            sim.drive_mode = next;
            hands.notify(LocKey::EngTransferCase.with(sim.drive_mode.key()));
        }
    }
    if actions.just_pressed(Action::TankValve) {
        fluids.fuel_valve = fluids.fuel_valve.next();
        hands.notify(LocKey::EngFuelValve.with(fluids.fuel_valve.key()));
    }
    if actions.just_pressed(Action::Handbrake) && gb.missing("Part_Lever_Handbrake") {
        hands.notify(off("Part_Lever_Handbrake"));
    } else if actions.just_pressed(Action::Handbrake) {
        sim.handbrake = !sim.handbrake;
        hands.notify(if sim.handbrake { LocKey::EngHandbrakeOn } else { LocKey::EngHandbrakeOff });
    }
    let pull = i8::from(actions.pressed(Action::ChokeOut)) - i8::from(actions.pressed(Action::ChokeIn));
    if pull != 0 {
        let step = CHOKE_PER_S * time.delta_secs().min(0.05) * f32::from(pull);
        sim.choke = (sim.choke + step).clamp(0.0, 1.0);
    }
}

/// A warm engine left on the choke floods.
pub fn floods(choke: f32, coolant_c: f32) -> bool {
    choke > 0.5 && coolant_c > 60.0
}

/// How willing the UMZ-4178 is to catch right now: choke, residual coolant heat and a mild
/// ambient bonus against a penalty for frost-cold oil.
pub fn cold_start_chance(choke: f32, coolant_c: f32, ambient_c: f32) -> f32 {
    let cold = (-ambient_c).max(0.0);
    let cold_penalty = ((cold - 5.0) / 25.0).clamp(0.0, 0.6);
    (0.50
        + choke.clamp(0.0, 1.0) * 0.55
        + (coolant_c / 90.0).clamp(0.0, 1.0) * 0.50
        + (ambient_c / 40.0).clamp(0.0, 0.30)
        - cold_penalty)
        .clamp(0.0, 1.0)
}

const CLUTCH_TRAVEL_S: f32 = 0.25;
/// How far the choke knob goes in a second of `Z` or `C`.
const CHOKE_PER_S: f32 = 0.9;

/// Chance above which the engine catches while cranking.
pub const COLD_START_CATCH_CHANCE: f32 = 0.72;

/// How long a warm engine must be cranked before it runs.
pub const CATCH_SECONDS: f32 = 0.6;

/// How long it takes at this coolant temperature: a second longer for one frozen through.
pub fn catch_seconds(coolant_c: f32) -> f32 {
    CATCH_SECONDS + ((20.0 - coolant_c) / 26.0).clamp(0.0, 1.0)
}

fn step_umz417_engine(
    time: Res<Time>,
    actions: Actions,
    drive: Res<DrivetrainState>,
    gb: Res<GearboxState>,
    ground: Res<super::surface::SurfaceState>,
    cab: Res<super::cab_controls::CabControlsState>,
    mut sim: ResMut<EngineSimState>,
    mut fluids: ResMut<VehicleFluids>,
    registry: Res<BukhankaRegistry>,
    mut parts_q: Query<(&DetachablePart, Option<&mut PartCondition>)>,
    harness: Res<Harness>,
    bolts_q: Query<&BoltSocket>,
) {
    let dt = time.delta_secs().min(0.05);

    // Check required parts, consumable filter/rotor conditions, wiring connectors, and loose battery terminals.
    let part_ok = |name: &str| {
        registry
            .parts_by_name
            .get(name)
            .and_then(|e| parts_q.get(*e).ok())
            .is_some_and(|(p, _)| p.installed)
    };
    let part_cond = |name: &str| -> Option<f32> {
        registry
            .parts_by_name
            .get(name)
            .and_then(|e| parts_q.get(*e).ok())
            .and_then(|(p, c)| if p.installed { Some(c.as_ref().map(|x| x.condition).unwrap_or(1.0)) } else { None })
    };
    let has_battery = part_ok("Part_Elec_Battery_12V")
        && harness.made("Conn_Battery_Pos", "Conn_Starter")
        && harness.made("Conn_Battery_Neg", GROUND);
    let reversed = harness.made("Conn_Battery_Neg", "Conn_Starter") && harness.made("Conn_Battery_Pos", GROUND);
    let shorted = harness.made("Conn_Battery_Pos", "Conn_Battery_Neg");
    let has_starter = part_ok("Part_UMZ417_Starter");
    // `battery_volts` is the voltage in the starting circuit, so it means the charge only while
    // that circuit is whole: with its cable off, the battery itself is as good as it was.
    sim.battery_live = part_ok("Part_Elec_Battery_12V")
        && harness.made("Conn_Battery_Neg", GROUND)
        && (!has_battery || sim.battery_volts > 9.0);
    let has_coil = part_ok("Part_UMZ417_IgnitionCoil")
        && harness.made("Conn_Coil_HV", "Conn_Dist_Center")
        && harness.made("Conn_Coil_Low", "Conn_FuseBox");
    let has_dist_body = part_ok("Part_UMZ417_Distributor");
    let has_dist_cap = part_ok("Part_UMZ417_DistributorCap");
    let dist_rotor_cond = part_cond("Part_UMZ417_DistributorRotor");
    let has_carb = part_ok("Part_UMZ417_Carburetor_K151");
    let has_fuel_pump = part_ok("Part_UMZ417_FuelPump_Mech");
    let v_belt_cond = part_cond("Part_UMZ417_V_Belt");
    sim.belt_condition = v_belt_cond.unwrap_or(0.0);
    sim.has_v_belt = sim.belt_condition >= BELT_BROKEN;

    let air = part_cond("Part_UMZ417_AirFilter_Element");
    sim.air_filter_ok = air.unwrap_or(0.0);
    // Without an element the engine gulps freely; a clogged one starves it of air.
    // A clogged element and a pulled choke both starve it of air.
    sim.mixture_rich = (air.map_or(0.0, |c| 1.0 - c) + sim.choke).min(1.0);
    sim.fuel_filter_ok = part_cond("Part_UMZ417_FuelFilter").unwrap_or(0.0);
    sim.oil_filter_ok = part_cond("Part_UMZ417_OilFilter_Cartridge").unwrap_or(0.0);

    let mut missing_sparks = 0u8;
    for i in 1..=4 {
        let plug_cond = part_cond(&format!("Part_UMZ417_SparkPlug_{i}"));
        let lead = harness.made(&format!("Conn_Dist_{i}"), &format!("Conn_SparkPlug_{i}"));
        if plug_cond.is_none_or(|c| c < PLUG_DEAD) || !lead {
            missing_sparks += 1;
        }
    }
    sim.misfire_count = missing_sparks;
    sim.charging = sim.has_v_belt && harness.made("Conn_Alternator", "Conn_Battery_Pos");
    sim.spark_wire_short = shorted
        || bolts_q.iter().any(|b| b.name.contains("Battery") && b.tightness < 0.35);

    // A seized engine turns again only with every piston and rod in and none of them ruined.
    let crank = CRANK_PARTS.map(part_cond);
    let whole = crank.iter().all(Option::is_some);
    sim.seized = seized(sim.seized, crank);

    // Fitted nowhere, a part of the van; one the game never had is not missed.
    let taken_off = |name: &str| {
        registry
            .parts_by_name
            .get(name)
            .and_then(|e| parts_q.get(*e).ok())
            .is_some_and(|(p, _)| !p.installed)
    };
    let tank_off = match fluids.fuel_valve {
        FuelTankSelect::Left => taken_off("Part_Fuel_Tank_Left"),
        FuelTankSelect::Right => taken_off("Part_Fuel_Tank_Right"),
        FuelTankSelect::Off => false,
    };
    let no_gasket = taken_off("Part_UMZ417_HeadGasket");

    sim.missing_reason = if sim.seized {
        Some(LocKey::EngSeized.into())
    } else if reversed {
        Some(LocKey::EngBatteryReversed.into())
    } else if !has_battery {
        Some(LocKey::EngCheckBattery.into())
    } else if !has_starter {
        Some(LocKey::EngNoStarter.into())
    } else if !has_coil {
        Some(LocKey::EngNoCoil.into())
    } else if !has_dist_body || !has_dist_cap {
        Some(LocKey::EngNoDistributor.into())
    } else if dist_rotor_cond.is_none_or(|c| c < ROTOR_DEAD) {
        Some(LocKey::EngNoRotor.into())
    } else if !whole {
        Some(LocKey::EngNoPistons.into())
    } else if no_gasket {
        Some(LocKey::EngNoHeadGasket.into())
    } else if !has_carb || !has_fuel_pump {
        Some(LocKey::EngNoCarbOrPump.into())
    } else if part_cond("Part_UMZ417_FuelFilter").is_none_or(|c| c < FUEL_FILTER_BLOCKED) {
        Some(LocKey::EngNoFuelFilter.into())
    } else if tank_off || fluids.active_fuel_liters() <= 0.02 {
        Some(LocKey::EngNoFuel.with(fluids.fuel_valve.key()))
    } else if missing_sparks >= 3 {
        Some(LocKey::EngNoSpark.into())
    } else {
        None
    };

    // Dirty filters and a dead cylinder make it run lumpy; `wear::torque_factor` takes the power.
    let flooded = floods(sim.choke, sim.coolant_temp_c);
    sim.sputtering =
        sim.running && (sim.air_filter_ok < 0.25 || sim.fuel_filter_ok < 0.25 || missing_sparks > 0 || flooded);

    // Starter cranking draws battery volts and catches engine when all checks pass.
    // As far as a trigger is pulled; a key is all the way.
    let gas = if sim.driving_mode { actions.value(Action::Gas) } else { 0.0 };
    sim.throttle = if gas > 0.0 && sim.throttle <= gas {
        (sim.throttle + dt * 3.8).min(gas)
    } else {
        (sim.throttle - dt * 5.0).max(gas)
    };
    // The foot takes a quarter of a second to put the pedal down, and to let it up.
    let foot = if sim.driving_mode { actions.value(Action::Clutch) } else { 0.0 };
    sim.clutch += (foot - sim.clutch).clamp(-dt / CLUTCH_TRAVEL_S, dt / CLUTCH_TRAVEL_S);

    // Frost on everything outside the heated garage.
    sim.ambient_temp_c = ground.air_temp_c;
    let in_garage = sim.veh_pos.x.abs() < 6.4 && sim.veh_pos.z > -6.6 && sim.veh_pos.z < 12.2;
    let mut climate = super::climate::CabinClimate::new(
        ground.air_temp_c,
        sim.cabin_temp_c,
        sim.windshield_frost,
    );
    climate.step(super::climate::ClimateInput {
        in_garage,
        heater_on: cab.heater_fan_on,
        engine_running: sim.running,
        coolant_c: sim.coolant_temp_c,
        wipers_on: cab.wiper_mode != super::cab_controls::WiperMode::Off
            && cab.ignition_pos != super::cab_controls::IgnitionPos::Off
            && sim.battery_volts > 9.0,
        dt,
    });
    sim.cabin_temp_c = climate.cabin_c;
    sim.windshield_frost = climate.windshield_frost;

    if shorted {
        sim.battery_volts = (sim.battery_volts - dt * 2.0).max(0.0);
    }

    sim.starter_powered = has_battery && has_starter && sim.battery_volts > 9.0;
    let mut firing = false;
    if sim.starter_cranking && sim.starter_powered && !sim.seized {
        // A cold battery sags harder and recovers slower.
        let cold = (-sim.ambient_temp_c).max(0.0);
        sim.battery_volts = (sim.battery_volts - dt * (0.25 + cold * 0.020)).max(9.2);
        // The starter spins the real crank through `drivetrain`, so we only observe the result.
        sim.rpm = drive.rpm;
        // Cold engine + cold oil: the choke is what gets it to catch.
        firing = !sim.running
            && sim.missing_reason.is_none()
            && sim.battery_volts > 10.2
            && cold_start_chance(sim.choke, sim.coolant_temp_c, sim.ambient_temp_c) > COLD_START_CATCH_CHANCE;
    } else if !sim.running {
        sim.rpm = drive.rpm;
        sim.battery_volts = sim.battery_volts.lerp(if has_battery { 12.6 } else { 0.0 }, dt * 0.8);
    }

    // Letting go of the key, or anything that stops it firing, starts the count again.
    sim.catch_s = if firing { sim.catch_s + dt } else { 0.0 };
    if firing && sim.catch_s >= catch_seconds(sim.coolant_temp_c) {
        sim.running = true;
        sim.catch_s = 0.0;
    }

    if sim.running {
        if !sim.ignition_on || sim.seized || sim.missing_reason.is_some() {
            sim.running = false;
        } else {
            // Crank speed is produced by `drivetrain` (torque curve + clutch + wheels); what is
            // added here is the roughness the tachometer and the ear get.
            let sputter_wave = if sim.sputtering {
                ((time.elapsed_secs() * 9.5).sin() * 0.5 + (time.elapsed_secs() * 21.0).cos() * 0.5) * 90.0
            } else {
                0.0
            };
            sim.rpm = (drive.rpm + sputter_wave - sim.misfire_count as f32 * 55.0).max(0.0);

            // Real stall: clutch dumped in gear while the crank drops under its idle floor. The
            // tachometer's wave is not part of it.
            let crank = drive.rpm - sim.misfire_count as f32 * 55.0;
            if sim.gear != 0
                && gb.pedal(sim.clutch) < 0.5
                && sim.throttle < 0.15
                && crank < 420.0
                && !sim.starter_cranking
            {
                sim.running = false;
                sim.rpm = 0.0;
            }

            // Fuel consumption by RPM / throttle / choke (liters/sec).
            let lps = (0.00028 + (sim.rpm / 4500.0) * 0.0018)
                * (0.85 + sim.throttle * 1.4)
                * (1.0 + 0.35 * sim.mixture_rich);
            if tank_off || !fluids.consume_active_fuel(lps * dt) {
                sim.running = false;
            }

            // Charging system if V-belt installed.
            sim.battery_volts = sim.battery_volts.lerp(if sim.charging { 13.8 } else { 11.7 }, dt * 0.8);

            // The gauge lags a little; the bearings do not.
            let pressure = oil_pressure_bar(fluids.oil_liters, sim.oil_filter_ok, sim.rpm, sim.coolant_temp_c);
            sim.oil_pressure_bar = sim.oil_pressure_bar.lerp(pressure, dt * 3.0);
            let wear = bearing_wear_per_s(pressure, sim.rpm);
            sim.oil_knocking = wear > 0.0 || fluids.oil_liters < 0.8;
            if wear > 0.0 {
                for name in FIRST_TO_STARVE {
                    if let Some(&e) = registry.parts_by_name.get(name)
                        && let Ok((_, Some(mut c))) = parts_q.get_mut(e)
                    {
                        c.condition = (c.condition - wear * dt).max(0.0);
                    }
                }
            }

            // Service parts wear by the road covered; loose surfaces choke the air filter sooner.
            let metres = sim.veh_speed.abs() * dt;
            let dusty = matches!(sim.surface, Surface::Dirt | Surface::Grass) && ground.wetness < 0.5;
            if metres > 0.0 {
                for (p, pc) in &mut parts_q {
                    if let (true, Some(mut pc), Some(kind)) = (p.installed, pc, kind_of(&p.name)) {
                        pc.condition = worn(pc.condition, kind, metres, dusty);
                    }
                }
            }

        }
    } else {
        sim.oil_pressure_bar = sim.oil_pressure_bar.lerp(0.0, dt * 2.5);
        sim.oil_knocking = false;
    }

    // Heat, running or not. The garage is warmer than the weather outside it.
    let air = if in_garage { super::climate::GARAGE_CABIN_TARGET_C } else { climate.ambient_c };
    let cooling = Cooling {
        ambient_c: air,
        rpm: sim.rpm,
        throttle: sim.throttle,
        speed_mps: sim.veh_speed,
        coolant_fill: fluids.coolant_liters / fluids.coolant_max_liters,
        belt: sim.has_v_belt,
        running: sim.running,
        dry: sim.running && sim.oil_knocking,
    };
    sim.coolant_temp_c = coolant_step(sim.coolant_temp_c, &cooling, dt);
    sim.overheating = sim.coolant_temp_c > 105.0;

    let boiled = (boil_off_lps(sim.coolant_temp_c) * dt).min(fluids.coolant_liters);
    fluids.coolant_liters -= boiled;
    fluids.boiled_off_l += boiled;

    sim.gasket_heat_s = gasket_heat_s(sim.gasket_heat_s, sim.coolant_temp_c, dt);
    sim.gasket_blown = false;
    if let Some(&e) = registry.parts_by_name.get("Part_UMZ417_HeadGasket")
        && let Ok((part, Some(mut c))) = parts_q.get_mut(e)
    {
        if sim.gasket_heat_s >= GASKET_SECONDS && part.installed {
            c.condition = 0.0;
        }
        sim.gasket_blown = part.installed && c.condition <= 0.0;
    }
}

fn step_4x4_vehicle_physics(
    time: Res<Time>,
    mut sim: ResMut<EngineSimState>,
    mud: Res<MudPatchZones>,
) {
    // True RigidBody::Dynamic motion, raycast leaf springs, tire slip & chassis pose
    // are driven in FixedUpdate by `SuspensionPhysicsPlugin`. Here we only refresh
    // mud zone factor and gentle cab G-force sway from live physics telemetry!
    let dt = time.delta_secs().min(0.05);
    sim.mud_factor = is_in_mud(sim.veh_pos.x, sim.veh_pos.z, &mud);
    sim.cam_g_sway.x = sim
        .cam_g_sway
        .x
        .lerp(-sim.steer_angle * sim.veh_speed.clamp(-12.0, 12.0) * 0.004, (dt * 5.0).min(1.0));
    sim.cam_g_sway.y = sim
        .cam_g_sway
        .y
        .lerp(-sim.throttle * if sim.running && sim.gear != 0 { 0.012 } else { 0.0 }, (dt * 5.0).min(1.0));
}

#[allow(clippy::too_many_arguments)]
fn animate_vehicle_mechanisms(
    time: Res<Time>,
    mut sim: ResMut<EngineSimState>,
    fluids: Res<VehicleFluids>,
    // A part taken off the van is not moved by the van: it lies as it was put down.
    mut fan_q: Query<(&AnimCoolingFan, &mut Transform, Option<&super::assets::DetachablePart>)>,
    mut steer_q: Query<(&AnimSteeringWheel, &mut Transform, Option<&super::assets::DetachablePart>), Without<AnimCoolingFan>>,
    mut levers_q: Query<(&AnimLever, &mut Transform, Option<&super::assets::DetachablePart>), (Without<AnimCoolingFan>, Without<AnimSteeringWheel>)>,
    mut needles_q: Query<(&mut AnimGaugeNeedle, &mut Transform, Option<&super::assets::DetachablePart>), (Without<AnimCoolingFan>, Without<AnimSteeringWheel>, Without<AnimLever>)>,
    registry: Res<BukhankaRegistry>,
    harness: Res<Harness>,
    mut vib_q: Query<&mut Transform, (Without<AnimCoolingFan>, Without<AnimSteeringWheel>, Without<AnimLever>, Without<AnimGaugeNeedle>)>,
    parts_q: Query<&super::assets::DetachablePart>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();

    // Cooling fan spins proportional to RPM if V-belt installed.
    if sim.has_v_belt {
        sim.fan_angle += (sim.rpm / 60.0) * std::f32::consts::TAU * 0.45 * dt;
    }
    for (fan, mut tf, part) in &mut fan_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        tf.rotation = fan.rest_rotation * Quat::from_rotation_z(sim.fan_angle);
    }
    for (sw, mut tf, part) in &mut steer_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        // Blender local +Z shaft axis maps to Bevy local -Y under glTF export_yup=True!
        tf.rotation = sw.rest_rotation * Quat::from_rotation_y(sim.steer_angle * 4.2);
    }
    for (lv, mut tf, part) in &mut levers_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        let delta = match lv.kind {
            LeverKind::MainGear => match sim.gear {
                // Checked against the cab geometry by scripts/blender/phase0b/check_b4.py.
                -1 => Quat::from_euler(EulerRot::XYZ, 0.18, 0.0, -0.18),
                1 => Quat::from_euler(EulerRot::XYZ, -0.18, 0.0, -0.10),
                2 => Quat::from_euler(EulerRot::XYZ, 0.18, 0.0, -0.10),
                3 => Quat::from_euler(EulerRot::XYZ, -0.18, 0.0, 0.10),
                4 => Quat::from_euler(EulerRot::XYZ, 0.18, 0.0, 0.10),
                _ => Quat::IDENTITY,
            },
            LeverKind::Transfer4wd => match sim.drive_mode {
                DriveMode::TwoWd => Quat::IDENTITY,
                // Forward: backwards the knob runs into the raised engine cover.
                _ => Quat::from_rotation_x(0.32),
            },
            LeverKind::TransferLowRange => match sim.drive_mode {
                DriveMode::FourWdLow => Quat::from_rotation_x(0.32),
                _ => Quat::IDENTITY,
            },
            LeverKind::Handbrake => {
                if sim.handbrake {
                    Quat::from_rotation_x(-0.42)
                } else {
                    Quat::IDENTITY
                }
            }
        };
        tf.rotation = tf.rotation.slerp(lv.rest_rotation * delta, (dt * 9.0).min(1.0));
    }

    // Dashboard gauge needles.
    let sender = match fluids.fuel_valve {
        FuelTankSelect::Left => Some("Conn_FuelSender_L_Plug"),
        FuelTankSelect::Right => Some("Conn_FuelSender_R_Plug"),
        FuelTankSelect::Off => None,
    };
    let wired = sender.is_some_and(|s| harness.made("Conn_FuseBox", s));
    let fuel = if wired { fluids.active_fuel_liters() / fluids.fuel_tank_max } else { 0.0 };
    for (mut n, mut tf, part) in &mut needles_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        let target = gauge_value(n.kind, &sim, fuel);
        n.shown += (target - n.shown) * (dt * GAUGE_SMOOTHING_PER_S).min(1.0);
        tf.rotation = needle_rotation(n.rest_rotation, n.shown);
    }

    // RPM-driven lumpy idle / misfire engine shake on block & doghouse cover!
    let shake_amp = if sim.running {
        let idle_lump = (1.0 - (sim.rpm / 2200.0).clamp(0.0, 1.0)) * 0.0045;
        let misfire_bump = sim.misfire_count as f32 * 0.004;
        idle_lump + misfire_bump
    } else if sim.starter_cranking {
        0.006
    } else {
        0.0
    };
    let freq = (sim.rpm / 20.0).max(8.0);
    let shake_rot = Quat::from_rotation_z((t * freq).sin() * shake_amp * 2.5);
    // A block that has been lifted out lies as it was put down.
    if let Some(blk) = registry.engine_block
        && parts_q.get(blk).is_ok_and(|p| p.installed)
        && let Ok(mut tf) = vib_q.get_mut(blk)
    {
        tf.rotation = shake_rot;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The driver looks along +Z with -X on their right.
    #[test]
    fn needles_turn_clockwise_for_the_driver() {
        let tip = |v: f32| needle_rotation(Quat::IDENTITY, v) * Vec3::Y;
        let d = std::f32::consts::FRAC_1_SQRT_2;
        // Minimum bottom left, middle straight up, maximum bottom right.
        assert!(tip(0.0).abs_diff_eq(Vec3::new(d, -d, 0.0), 1e-5), "{}", tip(0.0));
        assert!(tip(0.5).abs_diff_eq(Vec3::Y, 1e-5), "{}", tip(0.5));
        assert!(tip(1.0).abs_diff_eq(Vec3::new(-d, -d, 0.0), 1e-5), "{}", tip(1.0));
        // A quarter of the scale is still on the left, above the minimum.
        assert!(tip(0.25).x > 0.0 && tip(0.25).y > tip(0.0).y, "{}", tip(0.25));
        assert_eq!(tip(-3.0), tip(0.0));
        assert_eq!(tip(7.0), tip(1.0));
    }

    #[test]
    fn needle_turns_on_top_of_its_rest_pose() {
        let rest = Quat::from_rotation_x(0.3);
        assert!(needle_rotation(rest, 0.5).abs_diff_eq(rest, 1e-6));
    }

    #[test]
    fn ammeter_follows_the_engine_state() {
        assert_eq!(ammeter_amps(false, false, false, true), 0.0);
        assert_eq!(ammeter_amps(true, false, false, true), -5.0);
        assert_eq!(ammeter_amps(true, true, false, true), -25.0);
        assert_eq!(ammeter_amps(true, false, true, true), 10.0);
        assert_eq!(ammeter_amps(true, false, true, false), -10.0);
    }

    #[test]
    fn gauges_rest_at_minimum_without_ignition() {
        let mut sim = EngineSimState {
            coolant_temp_c: 90.0,
            oil_pressure_bar: 3.0,
            veh_speed: 60.0 / 3.6,
            ..default()
        };
        for kind in [GaugeKind::Temp, GaugeKind::Oil, GaugeKind::Fuel] {
            assert_eq!(gauge_value(kind, &sim, 0.75), 0.0, "{kind:?}");
        }
        assert_eq!(gauge_value(GaugeKind::Ammeter, &sim, 0.75), 0.5);
        assert!((gauge_value(GaugeKind::Speedo, &sim, 0.75) - 0.5).abs() < 1e-6);
        sim.ignition_on = true;
        assert!((gauge_value(GaugeKind::Temp, &sim, 0.75) - 0.625).abs() < 1e-6);
        assert!((gauge_value(GaugeKind::Oil, &sim, 0.75) - 0.5).abs() < 1e-6);
        assert!((gauge_value(GaugeKind::Fuel, &sim, 0.75) - 0.75).abs() < 1e-6);
        assert!((gauge_value(GaugeKind::Ammeter, &sim, 0.75) - 25.0 / 60.0).abs() < 1e-6);
    }

    /// The real input system on a driving van: a missed shift grinds, a matched one goes in.
    #[test]
    fn a_missed_shift_grinds_and_a_matched_one_goes_in_without_the_clutch() {
        use crate::bukhanka::assets::VehicleModule;
        use crate::bukhanka::gearbox_sim::GEARBOX_PARTS;
        use crate::bukhanka::inventory::HandsState;

        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<HandsState>()
            .init_resource::<VehicleFluids>()
            .init_resource::<DrivetrainState>()
            .insert_resource(EngineSimState { driving_mode: true, running: true, gear: 1, ..default() })
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<super::super::cab_controls::CabControlsState>()
            .add_systems(Update, handle_driving_inputs);
        let mut gearbox = GearboxState::default();
        let mut synchro = Entity::PLACEHOLDER;
        for &name in GEARBOX_PARTS {
            gearbox.installed_cache.insert(name.to_owned(), (true, 1.0));
            let part = DetachablePart {
                name: name.to_owned(),
                module: VehicleModule::TransmissionDrivetrain,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg: 1.0,
                mount_parent: None,
                mount_local_tf: Transform::IDENTITY,
            };
            let entity = app.world_mut().spawn((part, PartCondition { label: "Gearbox part", condition: 1.0 })).id();
            if name == "Part_Drive_Synchro_1_2" {
                synchro = entity;
            }
        }
        app.insert_resource(gearbox);
        let shift_up = |app: &mut App, engine_omega: f32| {
            // 100 rad/s at the gearbox output; the input shaft follows the engine, clutch up.
            let mut drive = app.world_mut().resource_mut::<DrivetrainState>();
            for wheel in &mut drive.wheels {
                wheel.omega = 100.0 / 4.11;
            }
            drive.input_shaft_omega = engine_omega;
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyE);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyE);
            keys.clear();
        };
        let condition = |app: &App| app.world().get::<PartCondition>(synchro).unwrap().condition;
        let gear = |app: &App| app.world().resource::<EngineSimState>().gear;

        // With the clutch up the lever first comes to rest between the gears, at no cost.
        shift_up(&mut app, 378.0);
        assert_eq!(gear(&app), 0);
        assert_eq!(condition(&app), 1.0);

        // Still at first gear's revs, second wants 252: grind, neutral, a bitten synchro.
        shift_up(&mut app, 378.0);
        assert_eq!(gear(&app), 0);
        assert!((condition(&app) - 0.98).abs() < 1e-6, "{}", condition(&app));

        // The revs have come down: the same key takes second, at 1.8 shifts' worth of wear.
        shift_up(&mut app, 260.0);
        assert_eq!(gear(&app), 2);
        assert!((condition(&app) - (0.98 - 0.0036)).abs() < 1e-6, "{}", condition(&app));

        // Rolling at this speed with the clutch down and the input shaft run down, first and
        // second are too low: the lever passes on to third.
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        {
            let mut sim = app.world_mut().resource_mut::<EngineSimState>();
            (sim.gear, sim.lever_gap) = (0, (-1, 1));
        }
        for reached in [0, 0, 3] {
            shift_up(&mut app, 0.0);
            assert_eq!(gear(&app), reached);
        }

        // With first gear out of the box, the lever goes by it to second.
        app.world_mut().resource_mut::<GearboxState>().installed_cache.insert("Part_Drive_Gear_1st".to_owned(), (false, 1.0));
        {
            let mut sim = app.world_mut().resource_mut::<EngineSimState>();
            (sim.gear, sim.lever_gap) = (0, (-1, 1));
            let mut drive = app.world_mut().resource_mut::<DrivetrainState>();
            drive.wheels.iter_mut().for_each(|w| w.omega = 0.0);
        }
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyE);
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyE);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
        assert_eq!((gear(&app), app.world().resource::<EngineSimState>().lever_gap), (0, (1, 2)));
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyE);
        app.update();
        assert_eq!(gear(&app), 2);
    }
}
