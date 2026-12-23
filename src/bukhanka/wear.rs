//! Service parts: what each one is good for in kilometres, and what a worn one does to the engine.

use super::wheels::is_tyre;

/// Parts that are changed for another of the same sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsumableKind {
    AirFilter,
    OilFilter,
    FuelFilter,
    SparkPlug,
    Rotor,
    VBelt,
    /// Pistons and rods do not wear by distance; a bought one still goes in any of their places.
    Piston,
    ConRod,
    /// Fails from heat, not distance.
    HeadGasket,
}

/// Below this a spark plug does not fire.
pub const PLUG_DEAD: f32 = 0.15;
/// Below this a distributor rotor passes no spark at all.
pub const ROTOR_DEAD: f32 = 0.08;
/// Below this no fuel gets through the filter.
pub const FUEL_FILTER_BLOCKED: f32 = 0.05;
/// Below this the belt is in two pieces; under `BELT_SLIPS` it squeals.
pub const BELT_BROKEN: f32 = 0.05;
pub const BELT_SLIPS: f32 = 0.30;

/// The kind of a vehicle part or of a shelf spare, by its node name.
pub fn kind_of(node: &str) -> Option<ConsumableKind> {
    use ConsumableKind::*;
    let name = node.strip_prefix("Part_UMZ417_").or_else(|| node.strip_prefix("Item_Spare_"))?;
    Some(match name {
        "AirFilter_Element" | "AirFilter" => AirFilter,
        "OilFilter_Cartridge" | "OilFilter" => OilFilter,
        "FuelFilter" => FuelFilter,
        "DistributorRotor" | "Rotor" => Rotor,
        "V_Belt" | "VBelt" => VBelt,
        n if n.starts_with("SparkPlug") => SparkPlug,
        n if n.starts_with("Piston") => Piston,
        n if n.starts_with("ConRod") => ConRod,
        "HeadGasket" => HeadGasket,
        _ => return None,
    })
}

/// Whether a part in the hand goes where another is missing.
pub fn interchangeable(held: &str, socket: &str) -> bool {
    kind_of(held).is_some_and(|k| kind_of(socket) == Some(k))
}

/// Whether the socket of the part `socket` takes the thing named `held`, besides its own part.
pub fn fits_socket(held: &str, socket: &str) -> bool {
    interchangeable(held, socket) || (held.starts_with("Item_Spare_Tire_") && is_tyre(socket))
}

/// Distance a new part lasts, km. A dusty road is hard on the air filter only.
pub fn life_km(kind: ConsumableKind, dusty: bool) -> Option<f32> {
    use ConsumableKind::*;
    Some(match kind {
        AirFilter if dusty => 40.0,
        AirFilter => 150.0,
        OilFilter => 120.0,
        FuelFilter => 100.0,
        SparkPlug => 90.0,
        Rotor => 110.0,
        VBelt => 130.0,
        Piston | ConRod | HeadGasket => return None,
    })
}

/// Condition after `metres` more of road.
pub fn worn(condition: f32, kind: ConsumableKind, metres: f32, dusty: bool) -> f32 {
    life_km(kind, dusty).map_or(condition, |km| (condition - metres / (km * 1000.0)).max(0.0))
}

/// Share of its torque the engine still makes. `air` and `fuel` are filter conditions, 0 when
/// missing; `dead` counts cylinders that do not fire.
pub fn torque_factor(air: f32, fuel: f32, rpm: f32, dead: u8) -> f32 {
    let air = 0.55 + 0.45 * air.clamp(0.0, 1.0);
    // A tired fuel filter passes enough to idle and cruise, not enough for high revs.
    let high = ((rpm - 2500.0) / 500.0).clamp(0.0, 1.0);
    let fuel = 1.0 - high * 0.65 * (1.0 - fuel.clamp(0.0, 1.0));
    air * fuel * (1.0 - 0.25 * f32::from(dead.min(4)))
}

/// Share of the oil pressure that gets past the filter.
pub fn oil_pressure_factor(filter: f32) -> f32 {
    0.5 + 0.5 * filter.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConsumableKind::*;

    #[test]
    fn parts_and_spares_of_one_kind_change_places() {
        assert!(interchangeable("Item_Spare_SparkPlug", "Part_UMZ417_SparkPlug_3"));
        assert!(interchangeable("Part_UMZ417_SparkPlug_1", "Part_UMZ417_SparkPlug_4"));
        assert!(interchangeable("Item_Spare_AirFilter", "Part_UMZ417_AirFilter_Element"));
        assert!(!interchangeable("Item_Spare_AirFilter", "Part_UMZ417_AirFilter_Lid"));
        assert!(!interchangeable("Item_Spare_OilFilter", "Part_UMZ417_FuelFilter"));
        assert!(!interchangeable("Part_Drive_Gear_1st", "Part_Drive_Gear_2nd"));
        assert!(fits_socket("Item_Spare_Tire_Winter", "Part_Wheel_Tire_FL"));
        assert!(!fits_socket("Item_Spare_Tire_Winter", "Part_Wheel_Rim_FL"));
    }

    #[test]
    fn a_part_lasts_its_distance() {
        assert!((worn(1.0, AirFilter, 20_000.0, true) - 0.5).abs() < 1e-6);
        assert!((worn(1.0, AirFilter, 75_000.0, false) - 0.5).abs() < 1e-6);
        assert_eq!(worn(0.01, SparkPlug, 90_000.0, false), 0.0);
        assert_eq!(worn(0.7, Piston, 1e9, true), 0.7);
    }

    #[test]
    fn dirt_and_dead_cylinders_take_torque() {
        assert_eq!(torque_factor(1.0, 1.0, 3500.0, 0), 1.0);
        assert!((torque_factor(1.0, 1.0, 800.0, 1) - 0.75).abs() < 1e-6);
        assert!((torque_factor(0.0, 1.0, 2000.0, 0) - 0.55).abs() < 1e-6);
        // A half-blocked fuel filter is felt only high up.
        assert_eq!(torque_factor(1.0, 0.5, 2500.0, 0), 1.0);
        assert!((torque_factor(1.0, 0.5, 3000.0, 0) - 0.675).abs() < 1e-6);
        assert_eq!(oil_pressure_factor(0.0), 0.5);
        assert_eq!(oil_pressure_factor(1.0), 1.0);
    }
}
