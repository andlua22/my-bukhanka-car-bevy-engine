//! The UMZ-4178's oil pressure, bearings and cooling, as plain arithmetic.

use super::wear::oil_pressure_factor;

/// Where the relief valve holds the pressure.
pub const RELIEF_BAR: f32 = 5.5;
/// Under this, faster than `LOAD_RPM`, the bearings run metal on metal.
pub const MIN_PRESSURE_BAR: f32 = 0.5;
pub const LOAD_RPM: f32 = 1200.0;
/// Share of a bearing's life lost each second it runs so.
const WEAR_PER_S: f32 = 0.04;

/// Oil pressure, bar. `filter` is the cartridge's condition, 0 without one. The pickup draws air
/// under 2.5 L and nothing at 0.8; cold oil is thick and hot oil thin.
pub fn oil_pressure_bar(oil_l: f32, filter: f32, rpm: f32, coolant_c: f32) -> f32 {
    if rpm < 100.0 {
        return 0.0;
    }
    let pickup = ((oil_l - 0.8) / 1.7).clamp(0.0, 1.0);
    let thickness = if coolant_c < 90.0 {
        1.0 + 0.35 * ((90.0 - coolant_c) / 70.0).min(1.0)
    } else {
        1.0 - 0.2 * ((coolant_c - 90.0) / 30.0).min(1.0)
    };
    let pumped = (1.2 + 3.4 * rpm / 3500.0) * thickness * oil_pressure_factor(filter);
    pickup * pumped.min(RELIEF_BAR)
}

/// Share of the bearings' life lost per second at this pressure and speed: 25 s from new to seized.
pub fn bearing_wear_per_s(pressure_bar: f32, rpm: f32) -> f32 {
    if rpm > LOAD_RPM && pressure_bar < MIN_PRESSURE_BAR { WEAR_PER_S } else { 0.0 }
}

/// Whether the crank is stuck, given the condition of each of `CRANK_PARTS` that is fitted. A ruined
/// one seizes it, and it stays stuck until all are in again and none of them ruined.
pub fn seized(was: bool, fitted: [Option<f32>; 8]) -> bool {
    fitted.iter().any(|c| c.is_some_and(|c| c <= 0.0)) || (was && fitted.iter().any(Option::is_none))
}

/// The parts that are ruined when the bearings go, and that have to be new again.
pub const CRANK_PARTS: [&str; 8] = [
    "Part_UMZ417_Piston_1",
    "Part_UMZ417_Piston_2",
    "Part_UMZ417_Piston_3",
    "Part_UMZ417_Piston_4",
    "Part_UMZ417_ConRod_1",
    "Part_UMZ417_ConRod_2",
    "Part_UMZ417_ConRod_3",
    "Part_UMZ417_ConRod_4",
];

/// The big end furthest from the pump starves first: its piston and rod are what a dry engine ruins.
pub const FIRST_TO_STARVE: [&str; 2] = ["Part_UMZ417_Piston_4", "Part_UMZ417_ConRod_4"];

/// What the coolant temperature depends on.
#[derive(Debug, Clone, Copy)]
pub struct Cooling {
    pub ambient_c: f32,
    pub rpm: f32,
    pub throttle: f32,
    pub speed_mps: f32,
    /// Coolant in the system, share of full.
    pub coolant_fill: f32,
    /// The belt turns the fan and the water pump.
    pub belt: bool,
    pub running: bool,
    /// The bearings run without oil.
    pub dry: bool,
}

/// The coolant temperature `dt` seconds later, °C. The thermostat opens to the radiator between 80
/// and 88 °C; the fan draws harder with engine speed, and road speed adds its own air.
pub fn coolant_step(temp_c: f32, c: &Cooling, dt: f32) -> f32 {
    let above = temp_c - c.ambient_c;
    // The block gives a little to the air whatever happens.
    let (mut heat, mut loss) = (0.0, 0.003 * above);
    if c.running {
        heat = 0.35 + c.rpm / 3500.0 * 1.65 + c.throttle * 0.6 + if c.dry { 1.5 } else { 0.0 };
        let x = ((temp_c - 80.0) / 8.0).clamp(0.0, 1.0);
        let open = x * x * (3.0 - 2.0 * x);
        let fan = if c.belt { 0.012 + 0.028 * c.rpm / 3500.0 } else { 0.006 };
        // Down to a fifth there is nothing left to pump round.
        let water = ((c.coolant_fill - 0.2) / 0.6).clamp(0.05, 1.0);
        loss += open * (fan + c.speed_mps.abs() * 0.0015) * water * above;
    }
    (temp_c + (heat - loss) * dt).min(140.0)
}

/// Over this the head gasket has this long.
pub const GASKET_TEMP_C: f32 = 125.0;
pub const GASKET_SECONDS: f32 = 20.0;

/// Seconds the gasket has now stood over `GASKET_TEMP_C` without a break.
pub fn gasket_heat_s(spent: f32, temp_c: f32, dt: f32) -> f32 {
    if temp_c > GASKET_TEMP_C { spent + dt } else { 0.0 }
}

/// Litres of coolant boiled away per second.
pub fn boil_off_lps(temp_c: f32) -> f32 {
    0.02 * (temp_c - 105.0).max(0.0) / 5.0
}

/// Litres a blown head gasket lets out per second.
pub const BLOWN_GASKET_LPS: f32 = 0.03;

/// Share of its torque a hot or damaged engine still makes.
pub fn heat_torque_factor(overheating: bool, gasket_blown: bool) -> f32 {
    (if overheating { 0.8 } else { 1.0 }) * if gasket_blown { 0.6 } else { 1.0 }
}
