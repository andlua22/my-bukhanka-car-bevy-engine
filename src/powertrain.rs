use crate::car_loader::{BoltFastener, CarAssemblyRegistry, CarPart, WiringConnector};
use crate::catalog::{self, SpinRole};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

/// Authentic VW 1.6 16V AZD (036) & Magneti Marelli 4MV ECU fluid/electrical levels.
#[derive(Resource, Debug, Clone)]
pub struct EngineFluids {
    pub oil_liters: f32,
    pub coolant_liters: f32,
    pub fuel_liters: f32,
    pub battery_volts: f32,
}

impl EngineFluids {
    pub const MAX_OIL: f32 = 4.5;
    pub const MAX_COOLANT: f32 = 6.0;
    pub const MAX_FUEL: f32 = 55.0;
}

impl Default for EngineFluids {
    fn default() -> Self {
        Self {
            oil_liters: Self::MAX_OIL,
            coolant_liters: Self::MAX_COOLANT,
            fuel_liters: 42.0,
            battery_volts: 12.6,
        }
    }
}

/// Real VW 02K (DUU/ERT) 5-speed manual transmission ratios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gear02K {
    Reverse,
    Neutral,
    First,
    Second,
    Third,
    Fourth,
    Fifth,
}

impl Gear02K {
    pub const FINAL_DRIVE: f32 = 4.250;

    pub fn ratio(self) -> f32 {
        match self {
            Gear02K::Reverse => -3.167,
            Gear02K::Neutral => 0.0,
            Gear02K::First => 3.455,
            Gear02K::Second => 1.944,
            Gear02K::Third => 1.370,
            Gear02K::Fourth => 1.032,
            Gear02K::Fifth => 0.850,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Gear02K::Reverse => "R",
            Gear02K::Neutral => "N",
            Gear02K::First => "1",
            Gear02K::Second => "2",
            Gear02K::Third => "3",
            Gear02K::Fourth => "4",
            Gear02K::Fifth => "5",
        }
    }

    pub fn shift_up(self) -> Self {
        match self {
            Gear02K::Reverse => Gear02K::Neutral,
            Gear02K::Neutral => Gear02K::First,
            Gear02K::First => Gear02K::Second,
            Gear02K::Second => Gear02K::Third,
            Gear02K::Third => Gear02K::Fourth,
            Gear02K::Fourth | Gear02K::Fifth => Gear02K::Fifth,
        }
    }

    pub fn shift_down(self) -> Self {
        match self {
            Gear02K::Fifth => Gear02K::Fourth,
            Gear02K::Fourth => Gear02K::Third,
            Gear02K::Third => Gear02K::Second,
            Gear02K::Second => Gear02K::First,
            Gear02K::First => Gear02K::Neutral,
            Gear02K::Neutral | Gear02K::Reverse => Gear02K::Reverse,
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct PowertrainState {
    pub ignition_on: bool,
    pub starter_cranking: bool,
    pub engine_running: bool,
    pub rpm: f32,
    pub crank_angle: f32,
    pub throttle: f32,
    pub coolant_temp_c: f32,
    pub firing_cylinders: u8,
    pub low_oil_timer: f32,
    pub epc_lamp: bool,
    pub check_engine_lamp: bool,
    pub oil_lamp: bool,
    pub battery_lamp: bool,
    pub overheat_lamp: bool,
    pub dtc_codes: Vec<String>,
    pub can_crank: bool,
    pub can_drive: bool,
    pub alternator_charging: bool,
    pub starter_timer: f32,
}

impl Default for PowertrainState {
    fn default() -> Self {
        Self {
            ignition_on: true,
            starter_cranking: false,
            engine_running: false,
            rpm: 0.0,
            crank_angle: 0.0,
            throttle: 0.0,
            coolant_temp_c: 24.0,
            firing_cylinders: 4,
            low_oil_timer: 0.0,
            epc_lamp: false,
            check_engine_lamp: false,
            oil_lamp: false,
            battery_lamp: false,
            overheat_lamp: false,
            dtc_codes: Vec::new(),
            can_crank: true,
            can_drive: true,
            alternator_charging: true,
            starter_timer: 0.0,
        }
    }
}

/// Pure data snapshot of installed parts + bolted status + connected wiring (used by runtime AND headless tests).
#[derive(Debug, Clone, Default)]
pub struct EcuInputs {
    pub installed_parts: HashSet<String>,
    pub unbolted_parts: HashSet<String>,
    pub connected_conns: HashSet<String>,
}

impl EcuInputs {
    pub fn all_assembled_and_wired() -> Self {
        let mut installed_parts = HashSet::new();
        for p in catalog::ALL_PARTS {
            installed_parts.insert(p.id.to_owned());
        }
        let connected_conns: HashSet<String> = [
            "Conn_Battery_Pos",
            "Conn_Battery_Neg",
            "Conn_FuseBox_Main",
            "Conn_ECU_4MV",
            "Conn_CrankSensor_G28",
            "Conn_KnockSensor_G61",
            "Conn_OilPressure_F1",
            "Conn_CamSensor_G40",
            "Conn_Coil_1",
            "Conn_Coil_2",
            "Conn_Coil_3",
            "Conn_Coil_4",
            "Conn_CoolantTemp_G62",
            "Conn_Alternator_BPlus",
            "Conn_Alternator_DFM",
            "Conn_Throttle",
            "Conn_MAP_G71",
            "Conn_EGR_N18",
            "Conn_O2Sensor_G39",
            "Conn_Injector_1",
            "Conn_Injector_2",
            "Conn_Injector_3",
            "Conn_Injector_4",
            "Conn_Starter_50",
            "Conn_ReverseSwitch_F4",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        Self {
            installed_parts,
            unbolted_parts: HashSet::new(),
            connected_conns,
        }
    }

    pub fn has_part(&self, id: &str) -> bool {
        self.installed_parts.contains(id) && !self.unbolted_parts.contains(id)
    }

    pub fn has_conn(&self, id: &str) -> bool {
        self.connected_conns.contains(id)
    }
}

#[derive(Debug, Clone)]
pub struct EcuDiagnosis {
    pub has_power: bool,
    pub can_crank: bool,
    pub can_run: bool,
    pub can_drive: bool,
    pub alternator_charging: bool,
    pub firing_cylinders: u8,
    pub dtc_codes: Vec<String>,
}

/// Evaluates VW Magneti Marelli 4MV ECU readiness, DTC codes, and 3-cylinder misfire capability.
pub fn evaluate_azd_ecu(inputs: &EcuInputs, fluids: &EngineFluids) -> EcuDiagnosis {
    let mut dtc_codes: Vec<String> = Vec::new();

    let has_power = inputs.has_part("Part_Wiring_Battery")
        && inputs.has_part("Part_Wiring_BatteryFuseBox")
        && inputs.has_part("Part_Wiring_ECU_4MV")
        && inputs.has_part("Harness_Power_Positive")
        && inputs.has_part("Harness_Power_Ground")
        && inputs.has_part("Harness_ECU_Engine")
        && inputs.has_conn("Conn_Battery_Pos")
        && inputs.has_conn("Conn_Battery_Neg")
        && inputs.has_conn("Conn_FuseBox_Main")
        && inputs.has_conn("Conn_ECU_4MV")
        && fluids.battery_volts >= 11.2;

    if !has_power {
        dtc_codes.push("P0562 — Низька напруга / АКБ або ЕБУ 4MV".to_owned());
    }

    let can_crank = has_power
        && inputs.has_part("Part_02K_StarterMotor")
        && inputs.has_conn("Conn_Starter_50")
        && inputs.has_part("Part_Block_Flywheel")
        && inputs.has_part("Part_Block_Crankshaft");

    if !inputs.has_part("Part_02K_StarterMotor") || !inputs.has_conn("Conn_Starter_50") {
        dtc_codes.push("P0615 — Несправність кола стартера (клема 50)".to_owned());
    }

    let mechanical_ok = inputs.has_part("Part_Block_CylinderBlock")
        && inputs.has_part("Part_Block_HeadGasket")
        && inputs.has_part("Part_AZD_CylinderHead")
        && inputs.has_part("Part_Block_MainBearingGirdle")
        && inputs.has_part("Part_Block_Piston_1")
        && inputs.has_part("Part_Block_Piston_2")
        && inputs.has_part("Part_Block_Piston_3")
        && inputs.has_part("Part_Block_Piston_4")
        && inputs.has_part("Part_Block_ConRod_1")
        && inputs.has_part("Part_Block_ConRod_2")
        && inputs.has_part("Part_Block_ConRod_3")
        && inputs.has_part("Part_Block_ConRod_4")
        && inputs.has_part("Part_AZD_Camshaft_Intake")
        && inputs.has_part("Part_AZD_Camshaft_Exhaust")
        && inputs.has_part("Part_AZD_CamCarrierCover")
        && inputs.has_part("Part_AZD_TimingBelt_Main")
        && inputs.has_part("Part_AZD_TimingBelt_Secondary")
        && inputs.has_part("Part_AZD_TimingTensioner")
        && inputs.has_part("Part_AZD_WaterPump");

    if !mechanical_ok {
        dtc_codes.push("P0016 — Механіка / синхронізація ГРМ AZD".to_owned());
    }

    let g28_ok = inputs.has_conn("Conn_CrankSensor_G28");
    if !g28_ok {
        dtc_codes.push("P0335 — Датчик обертів колінвала G28".to_owned());
    }
    let g40_ok = inputs.has_conn("Conn_CamSensor_G40");
    if !g40_ok {
        dtc_codes.push("P0340 — Датчик фаз распредвала G40".to_owned());
    }

    let air_fuel_ok = inputs.has_part("Part_InEx_IntakeManifold")
        && inputs.has_part("Part_InEx_ThrottleBody")
        && inputs.has_conn("Conn_Throttle")
        && inputs.has_part("Part_InEx_FuelRail")
        && fluids.fuel_liters > 0.5;

    if !inputs.has_part("Part_InEx_ThrottleBody") || !inputs.has_conn("Conn_Throttle") {
        dtc_codes.push("P1545 — Дросельна заслінка DBW".to_owned());
    }
    if fluids.fuel_liters <= 0.5 {
        dtc_codes.push("P0230 — Немає палива (A-98)".to_owned());
    }

    let mut firing_cylinders = 0u8;
    for cyl in 1..=4u8 {
        let coil_part = format!("Part_AZD_IgnitionCoil_{}", cyl);
        let coil_conn = format!("Conn_Coil_{}", cyl);
        let inj_part = format!("Part_InEx_Injector_{}", cyl);
        let inj_conn = format!("Conn_Injector_{}", cyl);

        let coil_ok = inputs.has_part(&coil_part) && inputs.has_conn(&coil_conn);
        let inj_ok = inputs.has_part(&inj_part) && inputs.has_conn(&inj_conn);

        if !inj_ok {
            dtc_codes.push(format!("P020{} — Обрив форсунки циліндра №{}", cyl, cyl));
        }
        if !coil_ok {
            dtc_codes.push(format!("P030{} — Пропуск запалювання (котушка №{})", cyl, cyl));
        }
        if coil_ok && inj_ok {
            firing_cylinders += 1;
        }
    }

    let alternator_charging = inputs.has_part("Part_AZD_Alternator")
        && inputs.has_part("Part_AZD_SerpentineBelt")
        && inputs.has_conn("Conn_Alternator_BPlus");
    if !alternator_charging {
        dtc_codes.push("P0560 — Немає зарядки генератора".to_owned());
    }

    let drivetrain_ok = inputs.has_part("Part_02K_GearboxHousing")
        && inputs.has_part("Part_Block_ClutchDisc")
        && inputs.has_part("Part_Block_ClutchPressurePlate")
        && inputs.has_part("Part_02K_DriveShaft_Left")
        && inputs.has_part("Part_02K_DriveShaft_Right")
        && inputs.has_part("Part_Golf4_Wheel_FL")
        && inputs.has_part("Part_Golf4_Wheel_FR")
        && inputs.has_part("Part_Golf4_Wheel_RL")
        && inputs.has_part("Part_Golf4_Wheel_RR");

    // AZD 16V can still start & limp-run on 3 cylinders (lumpy misfire + EPC!)
    let can_run = has_power && mechanical_ok && g28_ok && g40_ok && air_fuel_ok && firing_cylinders >= 3;

    EcuDiagnosis {
        has_power,
        can_crank,
        can_run,
        can_drive: drivetrain_ok,
        alternator_charging,
        firing_cylinders,
        dtc_codes,
    }
}

/// Authentic cold-start fast-idle target RPM for Magneti Marelli 4MV ECU:
/// 1180 rpm at <= 0°C, smoothly dropping to 750 rpm at >= 75°C.
pub fn azd_idle_target_rpm(coolant_temp_c: f32) -> f32 {
    let t = (coolant_temp_c / 75.0).clamp(0.0, 1.0);
    1180.0 + (750.0 - 1180.0) * t
}

/// Authentic VW 1.6 16V AZD torque curve: peak 148 Nm @ 4500 rpm, 77 kW (105 PS) @ 5700 rpm.
pub fn azd_engine_torque_nm(rpm: f32, throttle: f32, firing_cylinders: u8) -> f32 {
    if firing_cylinders < 3 || rpm >= 6500.0 {
        return 0.0;
    }
    let rpm_clamped = rpm.clamp(700.0, 6500.0);
    // Smooth curve matching 112 Nm @ 1500, 148 Nm @ 4500, 129 Nm @ 5700 (77 kW)
    let base_curve = if rpm_clamped < 4500.0 {
        let t = (rpm_clamped - 750.0) / 3750.0;
        92.0 + 56.0 * (1.0 - (1.0 - t).powi(2))
    } else {
        let t = (rpm_clamped - 4500.0) / 2000.0;
        148.0 - 38.0 * t.powf(1.35)
    };
    let cyl_factor = if firing_cylinders == 4 { 1.0 } else { 0.70 };
    base_curve * throttle.clamp(0.0, 1.0) * cyl_factor
}

pub fn update_powertrain_and_ecu(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    registry: Res<CarAssemblyRegistry>,
    parts_q: Query<&CarPart>,
    bolts_q: Query<&BoltFastener>,
    conns_q: Query<&WiringConnector>,
    mut fluids: ResMut<EngineFluids>,
    mut pt: ResMut<PowertrainState>,
) {
    if !registry.loaded {
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let inputs = gather_ecu_inputs(&registry, &parts_q, &bolts_q, &conns_q);
    let diag = evaluate_azd_ecu(&inputs, &fluids);

    pt.can_crank = diag.can_crank;
    pt.can_drive = diag.can_drive;
    pt.firing_cylinders = diag.firing_cylinders;
    pt.alternator_charging = diag.alternator_charging;
    pt.dtc_codes = diag.dtc_codes;

    // [I] toggles engine start / stop
    if keys.just_pressed(KeyCode::KeyI) {
        if pt.engine_running {
            pt.engine_running = false;
            pt.starter_cranking = false;
            pt.starter_timer = 0.0;
        } else {
            pt.ignition_on = true;
            if diag.can_crank {
                pt.starter_cranking = true;
                pt.starter_timer = 0.65;
            }
        }
    }

    if pt.starter_cranking {
        pt.starter_timer -= dt;
        pt.rpm = 240.0 + (pt.crank_angle * 4.0).sin() * 18.0;
        if pt.starter_timer <= 0.0 {
            pt.starter_cranking = false;
            if diag.can_run {
                pt.engine_running = true;
                pt.rpm = 950.0;
            } else {
                pt.engine_running = false;
            }
        }
    }

    if pt.engine_running && !diag.can_run {
        pt.engine_running = false;
    }

    if pt.engine_running {
        // Fuel burn & battery charging
        let burn_lps = (0.00022 + pt.throttle * 0.0018) * (pt.rpm / 1000.0).max(0.7);
        fluids.fuel_liters = (fluids.fuel_liters - burn_lps * dt).max(0.0);

        if diag.alternator_charging {
            fluids.battery_volts = (fluids.battery_volts + 0.8 * dt).min(14.2);
        } else {
            fluids.battery_volts = (fluids.battery_volts - 0.08 * dt).max(10.0);
        }

        // Oil pressure protection
        if fluids.oil_liters < 1.5 {
            pt.oil_lamp = true;
            pt.low_oil_timer += dt;
            if pt.low_oil_timer > 6.0 {
                pt.engine_running = false;
                pt.dtc_codes.push("P0524 — Заглушено: критично низький тиск оливи!".to_owned());
            }
        } else {
            pt.oil_lamp = false;
            pt.low_oil_timer = 0.0;
        }

        // Thermal model (90 °C normal thermostat equilibrium, overheats if G12 drained)
        let target_temp = if fluids.coolant_liters < 3.5 {
            125.0
        } else {
            90.0 + pt.throttle * 4.0
        };
        let heat_rate = if fluids.coolant_liters < 3.5 {
            4.5
        } else {
            0.9
        };
        pt.coolant_temp_c += (target_temp - pt.coolant_temp_c).signum()
            * (heat_rate * dt).min((target_temp - pt.coolant_temp_c).abs());
    } else {
        pt.rpm = (pt.rpm - 1800.0 * dt).max(0.0);
        pt.coolant_temp_c = (pt.coolant_temp_c - 0.35 * dt).max(22.0);
        pt.oil_lamp = pt.ignition_on && diag.has_power;
    }

    pt.epc_lamp = pt.ignition_on && (!diag.can_run || diag.firing_cylinders == 3);
    pt.check_engine_lamp = pt.ignition_on && !pt.dtc_codes.is_empty();
    pt.battery_lamp = pt.ignition_on && (!diag.alternator_charging || !pt.engine_running);
    pt.overheat_lamp = pt.coolant_temp_c >= 112.0;

    // Advance crankshaft angle continuously for live 3D engine animation
    pt.crank_angle = (pt.crank_angle + (pt.rpm * TAU / 60.0) * dt) % (TAU * 2.0);
}

pub fn animate_engine_internals(
    pt: Res<PowertrainState>,
    mech: Res<crate::mechanic::MechanicState>,
    registry: Res<CarAssemblyRegistry>,
    mut parts_q: Query<(&CarPart, &mut Transform)>,
) {
    if !registry.loaded {
        return;
    }
    let exp = mech.exploded_current;
    let crank = pt.crank_angle;
    let half_stroke = 0.04345_f32; // Real AZD 86.9 mm stroke / 2
    let rod_len = 0.138_f32;
    let has_belt = registry
        .parts
        .get("Part_AZD_SerpentineBelt")
        .and_then(|&e| parts_q.get(e).ok())
        .map(|(p, _)| p.installed)
        .unwrap_or(false);

    for (part, mut tf) in &mut parts_q {
        let Some(role) = part.spin_role else {
            continue;
        };
        let exp_offset = catalog::lookup_part(&part.id)
            .map(|m| m.exploded_offset_gltf)
            .unwrap_or(Vec3::ZERO);

        match role {
            SpinRole::Crankshaft | SpinRole::CrankAccessory => {
                tf.rotation = part.base_rotation * Quat::from_rotation_x(crank);
            }
            SpinRole::Camshaft => {
                tf.rotation = part.base_rotation * Quat::from_rotation_x(crank * 0.5);
            }
            SpinRole::WaterPump | SpinRole::Tensioner => {
                tf.rotation = part.base_rotation * Quat::from_rotation_x(crank * 1.15);
            }
            SpinRole::Alternator => {
                if has_belt {
                    tf.rotation = part.base_rotation * Quat::from_rotation_x(crank * 2.4);
                }
            }
            SpinRole::Piston { index } => {
                let sign = if index == 1 || index == 4 { 1.0 } else { -1.0 };
                let stroke_center_y = 0.1440_f32;
                let y = stroke_center_y + sign * half_stroke * crank.cos();
                tf.translation = Vec3::new(part.base_translation.x, y, part.base_translation.z)
                    + exp_offset * exp;
            }
            SpinRole::ConRod { index } => {
                let sign = if index == 1 || index == 4 { 1.0 } else { -1.0 };
                let y = sign * half_stroke * crank.cos();
                let swing = (half_stroke / rod_len) * crank.sin() * sign;
                tf.translation = Vec3::new(part.base_translation.x, y, part.base_translation.z)
                    + exp_offset * exp;
                tf.rotation = part.base_rotation * Quat::from_rotation_x(swing);
            }
            SpinRole::WheelFront { .. }
            | SpinRole::WheelRear { .. }
            | SpinRole::SteeringWheel
            | SpinRole::GearStick
            | SpinRole::Handbrake
            | SpinRole::Wiper { .. } => {}
        }
    }
}

pub fn gather_ecu_inputs(
    registry: &CarAssemblyRegistry,
    parts_q: &Query<&CarPart>,
    bolts_q: &Query<&BoltFastener>,
    conns_q: &Query<&WiringConnector>,
) -> EcuInputs {
    let mut inputs = EcuInputs::default();
    let mut bolt_looseness_by_part: HashMap<&str, bool> = HashMap::new();
    for b in bolts_q {
        if b.looseness > 0.45 {
            bolt_looseness_by_part.insert(b.owner_part_id.as_str(), true);
        }
    }

    for (id, &pe) in &registry.parts {
        if let Ok(part) = parts_q.get(pe)
            && part.installed
        {
            inputs.installed_parts.insert(id.clone());
            if bolt_looseness_by_part.contains_key(id.as_str()) {
                inputs.unbolted_parts.insert(id.clone());
            }
        }
    }

    for c in conns_q {
        if c.connected {
            inputs.connected_conns.insert(c.id.clone());
        }
    }

    inputs
}
