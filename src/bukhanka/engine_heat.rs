//! The UMZ-4178's oil pressure and bearings, as plain arithmetic.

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
