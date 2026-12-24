//! The van as it stands: a view from above with each part coloured by its health, the readings by
//! group, and every fault with why it is one.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::prelude::*;

use super::{card, column, row, scrolling};
use crate::bukhanka::assets::{BoltSocket, BukhankaRegistry, DetachablePart, WheelCorner};
use crate::bukhanka::engine_heat::{CRANK_PARTS, MIN_PRESSURE_BAR};
use crate::bukhanka::engine_sim::{EngineSimState, floods};
use crate::bukhanka::flexible_wiring::{CABLE_COUNT, CableEnd, GROUND, Harness, cable_id};
use crate::bukhanka::fluids::{FuelTankSelect, Joint, LEAKS_BELOW, VehicleFluids, joint_of};
use crate::bukhanka::gearbox_sim::PartCondition;
use crate::bukhanka::i18n::{Arg, LocKey, Msg};
use crate::bukhanka::tire_physics::{TireCompound, TireState};
use crate::bukhanka::ui::overlay::{FillPage, Page, Tab};
use crate::bukhanka::ui::theme::{ALERT, AMBER, BORDER, CARD, Fonts, GAP, MUTED, RADIUS, SAGE, TEXT, bold, text};
use crate::bukhanka::vehicle_mass::VehicleMassReadout;
use crate::bukhanka::wear::{BELT_BROKEN, BELT_SLIPS, PLUG_DEAD, ROTOR_DEAD};
use crate::bukhanka::wheels::{WHEEL_SPECS, tyre_of};

/// A filter below this starves the engine.
const FILTER_CLOGGED: f32 = 0.25;
/// A synchroniser below this lets its gear jump out, and any part of the box below `BOX_DEAD` will
/// not engage.
const SYNCHRO_WORN: f32 = 0.40;
const BOX_DEAD: f32 = 0.15;
/// Anything below this is told in amber before it is a fault.
const WORN: f32 = 0.5;
/// Litres under which the oil pickup starves, and the coolant share worth topping up.
const OIL_LOW_L: f32 = 2.5;
const COOLANT_LOW: f32 = 0.7;
const SOFT_BAR: f32 = 1.7;
const FLAT_BAR: f32 = 1.2;
const TARGET_BAR: f32 = 2.2;
const BALD: f32 = 0.8;
const BLOWS_OUT: f32 = 0.94;
/// Volts under which the engine does not catch.
const FLAT_BATTERY_V: f32 = 10.2;
/// Pixels to a metre of the van seen from above, and the room it has.
const PX_PER_M: f32 = 112.0;
const VIEW_W: f32 = 232.0;
const VIEW_H: f32 = 500.0;

const OIL_PARTS: [&str; 4] = [
    "Part_UMZ417_DrainPlug",
    "Part_UMZ417_OilFilter_Cartridge",
    "Part_UMZ417_OilFilterHousing",
    "Part_UMZ417_OilPan",
];
const COOLANT_PARTS: [&str; 3] =
    ["Part_UMZ417_Radiator", "Part_UMZ417_RadiatorHose_Upper", "Part_UMZ417_RadiatorHose_Lower"];
/// The tank on the van's left (+X) is the one the valve calls right, and the other way round.
const TANKS: [(FuelTankSelect, &str, Joint); 2] = [
    (FuelTankSelect::Right, "Part_Fuel_Tank_Right", Joint::TankRight),
    (FuelTankSelect::Left, "Part_Fuel_Tank_Left", Joint::TankLeft),
];
const FUEL_PUMP: &str = "Part_UMZ417_FuelPump_Mech";
const BATTERY: &str = "Part_Elec_Battery_12V";
const RADIATOR: &str = "Part_UMZ417_Radiator";
const GASKET: &str = "Part_UMZ417_HeadGasket";
const BELT: &str = "Part_UMZ417_V_Belt";
const ROTOR: &str = "Part_UMZ417_DistributorRotor";
const THROWOUT: &str = "Part_Drive_ThrowoutBearing";
const SPARE_RIM: &str = "Part_Wheel_Spare";
const FILTERS: [&str; 3] =
    ["Part_UMZ417_AirFilter_Element", "Part_UMZ417_FuelFilter", "Part_UMZ417_OilFilter_Cartridge"];
const SHAFTS: [&str; 3] = ["Part_Drive_InputShaft", "Part_Drive_CounterShaft", "Part_Drive_OutputShaft"];
const BEARINGS: [&str; 2] = ["Part_Drive_Bearing_Front", "Part_Drive_Bearing_Rear"];
const GEARS: [&str; 5] = [
    "Part_Drive_Gear_1st",
    "Part_Drive_Gear_2nd",
    "Part_Drive_Gear_3rd",
    "Part_Drive_Gear_4th",
    "Part_Drive_Gear_Reverse",
];
const SYNCHROS: [&str; 2] = ["Part_Drive_Synchro_1_2", "Part_Drive_Synchro_3_4"];
const CASE: [&str; 2] = ["Part_Drive_Gearbox_4Spd", "Part_Drive_Gearbox_TopCover"];
const TRANSFER: &str = "Part_Drive_TransferCase_RK";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
enum Health {
    #[default]
    Good,
    Worn,
    Bad,
}

impl Health {
    /// Of something that is bad below `bad` and worth a look below `worn`.
    fn under(value: f32, worn: f32, bad: f32) -> Self {
        if value < bad {
            Self::Bad
        } else if value < worn {
            Self::Worn
        } else {
            Self::Good
        }
    }

    fn fill(self) -> Color {
        match self {
            Self::Good => SAGE,
            Self::Worn => AMBER,
            Self::Bad => ALERT,
        }
    }

    /// The colour of a reading: nothing is painted that is as it should be.
    fn ink(self) -> Color {
        if self == Self::Good { TEXT } else { self.fill() }
    }
}

/// A part by its node: whether it is off the van, what is left of it, and how many of its
/// fasteners are slack.
#[derive(Debug, Clone, Copy, Default)]
struct Part {
    off: bool,
    condition: Option<f32>,
    slack: u32,
}

#[derive(Debug, Clone, Copy)]
struct Wheel {
    /// The rim is off the van, or off the spare's carrier.
    off: bool,
    bare: bool,
    pressure: f32,
    punctured: bool,
    wear: f32,
    grip: f32,
    compound: TireCompound,
    slack_lugs: u32,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            off: false,
            bare: false,
            pressure: TARGET_BAR,
            punctured: false,
            wear: 0.0,
            grip: 1.0,
            compound: TireCompound::Winter,
            slack_lugs: 0,
        }
    }
}

/// What lets one fluid out.
#[derive(Debug, Clone, Default, PartialEq)]
struct Leak {
    off: Vec<&'static str>,
    slack: Vec<String>,
}

/// Everything the tab says, read off the game once.
#[derive(Default)]
struct Van {
    parts: HashMap<String, Part>,
    sim: EngineSimState,
    fluids: VehicleFluids,
    /// Oil, coolant, the tank on the van's left and the one on its right.
    leaks: [Leak; 4],
    /// As `WHEEL_SPECS` lists them, then the spare.
    wheels: [Wheel; 5],
    loose_wires: Vec<&'static str>,
    /// What is wrong with the battery's own two cables, if anything. The voltage is then the dead
    /// circuit's, and says nothing about the charge.
    miswired: Option<LocKey>,
    mass_kg: f32,
    com: Vec3,
}

/// The side of the van a wheel is on: the node called left stands at −X, which is its right.
fn side(corner: WheelCorner) -> LocKey {
    match corner {
        WheelCorner::FrontLeft => LocKey::DiagFrontRight,
        WheelCorner::FrontRight => LocKey::DiagFrontLeft,
        WheelCorner::RearLeft => LocKey::DiagRearRight,
        WheelCorner::RearRight => LocKey::DiagRearLeft,
    }
}

fn wheel_key(i: usize) -> LocKey {
    WHEEL_SPECS.get(i).map_or(LocKey::DiagSpare, |spec| side(spec.corner))
}

fn percent_of(share: f32) -> Arg {
    format!("{:.0}", share.clamp(0.0, 1.0) * 100.0).into()
}

fn tenths(value: f32) -> Arg {
    format!("{value:.1}").into()
}

fn names(ids: impl IntoIterator<Item = impl Into<String>>) -> Arg {
    Arg::List(ids.into_iter().map(Arg::name).collect())
}

impl Van {
    fn part(&self, name: &str) -> Part {
        self.parts.get(name).copied().unwrap_or_default()
    }

    fn off(&self, name: &str) -> bool {
        self.part(name).off
    }

    /// What is left of a part that wears, `None` when it is off the van.
    fn left(&self, name: &str) -> Option<f32> {
        let part = self.part(name);
        (!part.off).then(|| part.condition.unwrap_or(1.0))
    }

    /// The health of a part that is bad when off or below `bad`.
    fn health(&self, name: &str, bad: f32) -> Health {
        self.left(name).map_or(Health::Bad, |c| Health::under(c, WORN.max(bad), bad))
    }

    fn worst(&self, names: &[&str], bad: f32) -> Health {
        names.iter().map(|n| self.health(n, bad)).max().unwrap_or_default()
    }

    /// One reading for several parts, a dash for each that is off.
    fn shares(&self, key: LocKey, parts: &[&str], bad: f32) -> (Msg, Health) {
        let msg = parts.iter().fold(Msg::from(key), |msg, name| {
            msg.with(self.left(name).map_or_else(|| Arg::from("—"), percent_of))
        });
        (msg, self.worst(parts, bad))
    }

    fn share(&self, name: &str, bad: f32) -> (Msg, Health) {
        match self.left(name) {
            Some(c) => (LocKey::HudPercent.with(percent_of(c)), self.health(name, bad)),
            None => (LocKey::DiagOff.into(), Health::Bad),
        }
    }

    fn fitted(&self, name: &str) -> (Msg, Health) {
        if self.off(name) {
            (LocKey::DiagOff.into(), Health::Bad)
        } else {
            (LocKey::DiagFitted.into(), Health::Good)
        }
    }

    fn worst_crank(&self) -> (Msg, Health) {
        let worst = CRANK_PARTS.iter().map(|n| self.left(n)).try_fold(1.0_f32, |low, c| c.map(|c| low.min(c)));
        match worst {
            Some(c) => (LocKey::HudPercent.with(percent_of(c)), Health::under(c, WORN, 0.01)),
            None => (LocKey::DiagOff.into(), Health::Bad),
        }
    }

    fn corner(&self, i: usize) -> (Msg, Health) {
        let spec = &WHEEL_SPECS[i];
        let (spring, shock) = (self.part(spec.spring_part_name), self.part(spec.shock_part_name));
        let slack = spring.slack + shock.slack;
        match (spring.off, shock.off) {
            (true, true) => (LocKey::DiagNoSpringShock.into(), Health::Bad),
            (true, false) => (LocKey::DiagNoSpring.into(), Health::Bad),
            (false, true) => (LocKey::DiagNoShock.into(), Health::Bad),
            _ if slack > 0 => (LocKey::DiagLoose.with(slack), Health::Worn),
            _ => (LocKey::DiagGood.into(), Health::Good),
        }
    }

    fn wheel_health(&self, i: usize) -> Health {
        let wheel = self.wheels[i];
        if wheel.off || wheel.bare || wheel.punctured || wheel.pressure < FLAT_BAR {
            Health::Bad
        } else if wheel.pressure < SOFT_BAR || wheel.wear > BALD || wheel.slack_lugs > 0 {
            Health::Worn
        } else {
            Health::Good
        }
    }

    fn tyre(&self, i: usize) -> (Msg, Health) {
        let wheel = self.wheels[i];
        let msg = if wheel.off {
            LocKey::DiagWheelOff.into()
        } else if wheel.bare {
            LocKey::DiagBare.into()
        } else if wheel.punctured {
            LocKey::DiagPunctured.with(tenths(wheel.pressure))
        } else {
            let (bar, wear) = (tenths(wheel.pressure), percent_of(wheel.wear));
            // The spare rolls on nothing, so it has no grip to speak of.
            if i < 4 {
                LocKey::DiagTyre.with(bar).with(wear).with(percent_of(wheel.grip))
            } else {
                LocKey::DiagSpareTyre.with(bar).with(wear)
            }
        };
        (msg, self.wheel_health(i))
    }

    /// The two tanks, the one on the van's left first.
    fn tank(&self, i: usize) -> (Msg, Health) {
        let (valve, name, _) = TANKS[i];
        if self.off(name) {
            return (LocKey::DiagOff.into(), Health::Bad);
        }
        let litres = match valve {
            FuelTankSelect::Right => self.fluids.fuel_right_liters,
            _ => self.fluids.fuel_left_liters,
        };
        let key = if self.fluids.fuel_valve == valve { LocKey::DiagFeeding } else { LocKey::DiagLitres };
        let msg = key.with(format!("{litres:.0}")).with(format!("{:.0}", self.fluids.fuel_tank_max));
        let health = if self.leaks[2 + i] != Leak::default() || litres < 2.0 { Health::Worn } else { Health::Good };
        (msg, health)
    }

    fn oil_health(&self) -> Health {
        Health::under(self.fluids.oil_liters, 3.5, OIL_LOW_L)
    }

    fn coolant_health(&self) -> Health {
        let share = self.fluids.coolant_liters / self.fluids.coolant_max_liters;
        Health::under(share, COOLANT_LOW, 0.4)
    }

    fn engine_health(&self) -> Health {
        let sim = &self.sim;
        if sim.seized || sim.missing_reason.is_some() || sim.gasket_blown || sim.oil_knocking {
            Health::Bad
        } else if sim.misfire_count > 0 || sim.sputtering || sim.overheating {
            Health::Worn
        } else {
            Health::Good
        }
    }

    fn radiator_health(&self) -> Health {
        if self.off(RADIATOR) || self.sim.overheating {
            Health::Bad
        } else if self.leaks[1] != Leak::default() {
            Health::Worn
        } else {
            self.coolant_health()
        }
    }

    fn gearbox_health(&self) -> Health {
        let parts = [&CASE[..], &SHAFTS[..], &BEARINGS[..], &GEARS[..]].concat();
        self.worst(&parts, BOX_DEAD).max(self.worst(&SYNCHROS, SYNCHRO_WORN)).max(self.health(THROWOUT, BOX_DEAD))
    }

    fn battery_health(&self) -> Health {
        if self.off(BATTERY) || self.miswired.is_some() {
            Health::Bad
        } else {
            Health::under(self.sim.battery_volts, 12.0, FLAT_BATTERY_V)
        }
    }

    fn readings(&self) -> [(LocKey, Vec<(Msg, Msg, Health)>); 6] {
        let sim = &self.sim;
        let line = |key: LocKey, (value, health): (Msg, Health)| (Msg::from(key), value, health);
        let plain = |key: LocKey, value: Msg, health: Health| (Msg::from(key), value, health);
        let state = if sim.running {
            (LocKey::DiagRunning.into(), Health::Good)
        } else if sim.missing_reason.is_some() || sim.seized {
            (LocKey::DiagWontStart.into(), Health::Bad)
        } else {
            (LocKey::DiagStopped.into(), Health::Good)
        };
        let heat = if sim.overheating { Health::Bad } else { Health::Good };
        let pressure = if sim.running && sim.oil_pressure_bar < MIN_PRESSURE_BAR { Health::Bad } else { Health::Good };
        let wires = CABLE_COUNT - self.loose_wires.len();
        let gasket = if sim.gasket_blown { (LocKey::HudPercent.with("0"), Health::Bad) } else { self.share(GASKET, 0.01) };
        let engine = vec![
            line(LocKey::DiagState, state),
            plain(LocKey::DiagSpeedLabel, LocKey::HudRpm.with(format!("{:.0}", sim.rpm)), Health::Good),
            plain(LocKey::DiagCoolantTemp, LocKey::DiagDegrees.with(format!("{:.0}", sim.coolant_temp_c)), heat),
            plain(LocKey::DiagOilPressure, LocKey::DiagBarValue.with(tenths(sim.oil_pressure_bar)), pressure),
            line(LocKey::DiagFilters, self.shares(LocKey::DiagThree, &FILTERS, FILTER_CLOGGED)),
            line(LocKey::DiagPlugs, self.shares(
                LocKey::DiagFour,
                &[
                    "Part_UMZ417_SparkPlug_1",
                    "Part_UMZ417_SparkPlug_2",
                    "Part_UMZ417_SparkPlug_3",
                    "Part_UMZ417_SparkPlug_4",
                ],
                PLUG_DEAD,
            )),
            line(LocKey::DiagRotor, self.share(ROTOR, ROTOR_DEAD)),
            line(LocKey::DiagBelt, self.share(BELT, BELT_SLIPS)),
            line(LocKey::DiagGasket, gasket),
            line(LocKey::DiagPistons, self.worst_crank()),
            plain(
                LocKey::DiagWires,
                LocKey::DiagOfValue.with(wires).with(CABLE_COUNT),
                if self.loose_wires.is_empty() { Health::Good } else { Health::Worn },
            ),
        ];
        let case = CASE.iter().find(|n| self.off(n)).map_or_else(|| self.fitted(CASE[0]), |n| self.fitted(n));
        let transfer = if self.off(TRANSFER) {
            self.fitted(TRANSFER)
        } else {
            (sim.drive_mode.key().into(), Health::Good)
        };
        let gearbox = vec![
            line(LocKey::DiagCase, case),
            line(LocKey::DiagShafts, self.shares(LocKey::DiagThree, &SHAFTS, BOX_DEAD)),
            line(LocKey::DiagBearings, self.shares(LocKey::DiagTwo, &BEARINGS, BOX_DEAD)),
            line(LocKey::DiagGears, self.shares(LocKey::DiagFive, &GEARS, BOX_DEAD)),
            line(LocKey::DiagSynchros, self.shares(LocKey::DiagTwo, &SYNCHROS, SYNCHRO_WORN)),
            line(LocKey::DiagThrowout, self.share(THROWOUT, BOX_DEAD)),
            line(LocKey::DiagTransfer, transfer),
        ];
        let mut suspension: Vec<_> = (0..4).map(|i| line(wheel_key(i), self.corner(i))).collect();
        suspension.push(line(LocKey::DiagFrontAxle, self.fitted("Part_Axle_Front")));
        suspension.push(line(LocKey::DiagRearAxle, self.fitted("Part_Axle_Rear")));
        let tyres = (0..5)
            .map(|i| {
                let (value, health) = self.tyre(i);
                let wheel = self.wheels[i];
                let name = if wheel.off || wheel.bare {
                    wheel_key(i).into()
                } else {
                    LocKey::DiagNamed.with(wheel_key(i)).with(wheel.compound.key())
                };
                (name, value, health)
            })
            .collect();
        let litres = |now: f32, max: f32| LocKey::DiagLitres.with(tenths(now)).with(tenths(max));
        let fluids = vec![
            plain(LocKey::DiagOil, litres(self.fluids.oil_liters, self.fluids.oil_max_liters), self.oil_health()),
            plain(
                LocKey::FluidCoolant,
                litres(self.fluids.coolant_liters, self.fluids.coolant_max_liters),
                self.coolant_health(),
            ),
            line(LocKey::DiagTankLeftRow, self.tank(0)),
            line(LocKey::DiagTankRightRow, self.tank(1)),
        ];
        let battery = if self.off(BATTERY) {
            (LocKey::DiagOff.into(), Health::Bad)
        } else if let Some(wrong) = self.miswired {
            (wrong.into(), Health::Bad)
        } else {
            (LocKey::DiagVolts.with(tenths(sim.battery_volts)), self.battery_health())
        };
        // With the engine stopped nothing charges, but a belt or a wire that is off shows already.
        let charging: (Msg, Health) = match (sim.running, sim.charging) {
            (true, true) => (LocKey::DiagYes.into(), Health::Good),
            (true, false) => (LocKey::DiagNo.into(), Health::Bad),
            (false, true) => (LocKey::Plain.with("—"), Health::Good),
            (false, false) => (LocKey::DiagNo.into(), Health::Worn),
        };
        // The van's own +X is its left.
        // Adding zero turns a rounded "-0.00" into "0.00".
        let com = [self.com.z, self.com.x, self.com.y]
            .into_iter()
            .map(|m| (m * 100.0).round() / 100.0 + 0.0)
            .fold(Msg::from(LocKey::DiagComValue), |msg, m| msg.with(format!("{m:.2}")));
        let power = vec![
            line(LocKey::DiagBatteryRow, battery),
            line(LocKey::DiagCharging, charging),
            plain(LocKey::DiagMass, LocKey::DiagKg.with(format!("{:.0}", self.mass_kg)), Health::Good),
            plain(LocKey::DiagCom, com, Health::Good),
        ];
        [
            (LocKey::DiagEngine, engine),
            (LocKey::DiagSuspension, suspension),
            (LocKey::DiagFluids, fluids),
            (LocKey::DiagGearbox, gearbox),
            (LocKey::DiagTyres, tyres),
            (LocKey::DiagPower, power),
        ]
    }

    /// Why a circuit leaks.
    fn leak_why(&self, i: usize) -> Option<Msg> {
        let leak = &self.leaks[i];
        let gasket = i == 1 && self.left(GASKET).is_some_and(|c| c <= 0.0);
        Some(match (leak.off.is_empty(), leak.slack.is_empty()) {
            (false, false) => LocKey::DiagWhyOffSlack.with(names(leak.off.clone())).with(names(leak.slack.clone())),
            (false, true) => LocKey::DiagWhyOff.with(names(leak.off.clone())),
            (true, false) => LocKey::DiagWhySlack.with(names(leak.slack.clone())),
            (true, true) if gasket => LocKey::DiagWhyThroughGasket.into(),
            (true, true) => return None,
        })
    }

    /// Every fault, the ones that stop the van first.
    fn faults(&self) -> Vec<Fault> {
        let sim = &self.sim;
        let mut out = Vec::new();
        let mut bad = |title: Msg, why: Msg| out.push(Fault { health: Health::Bad, title, why });
        if sim.seized {
            bad(LocKey::DiagFaultSeized.into(), LocKey::DiagWhySeized.into());
        } else if let Some(reason) = &sim.missing_reason {
            bad(LocKey::DiagFaultNoStart.into(), reason.clone());
        }
        if sim.gasket_blown {
            bad(LocKey::DiagFaultGasket.into(), LocKey::DiagWhyGasket.into());
        }
        let low_coolant = self.coolant_health() != Health::Good;
        let (coolant, coolant_max) = (tenths(self.fluids.coolant_liters), tenths(self.fluids.coolant_max_liters));
        let no_belt = self.left(BELT).is_none_or(|c| c < BELT_BROKEN);
        if sim.overheating {
            let why = if self.off(RADIATOR) {
                LocKey::DiagWhyNoRadiator.into()
            } else if low_coolant {
                LocKey::DiagWhyLowCoolant.with(coolant.clone()).with(coolant_max.clone())
            } else if no_belt {
                LocKey::DiagWhyNoBelt.into()
            } else if sim.oil_knocking {
                LocKey::DiagWhyHot.into()
            } else {
                // A stopped engine cools slowly, and the clock stands under these tabs.
                LocKey::DiagWhyStillHot.into()
            };
            bad(LocKey::DiagFaultOverheat.into(), why);
        }
        if sim.oil_knocking {
            bad(LocKey::DiagFaultKnock.into(), LocKey::DiagWhyKnock.into());
        }
        if self.fluids.oil_liters < OIL_LOW_L {
            bad(LocKey::DiagFaultLowOil.into(), LocKey::DiagWhyLowOil.with(tenths(self.fluids.oil_liters)));
        }
        for (i, title) in [
            LocKey::DiagFaultOilLeak,
            LocKey::DiagFaultCoolantLeak,
            LocKey::DiagFaultLeftTankLeak,
            LocKey::DiagFaultRightTankLeak,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(why) = self.leak_why(i) {
                bad(title.into(), why);
            }
        }
        for i in 0..5 {
            let (wheel, at) = (self.wheels[i], wheel_key(i));
            if wheel.off {
                if i < 4 {
                    bad(LocKey::DiagFaultWheelOff.with(at), LocKey::DiagWhyWheelOff.into());
                }
            } else if wheel.bare {
                bad(LocKey::DiagFaultBare.with(at), LocKey::DiagWhyBare.into());
            } else if wheel.punctured {
                // No patch brings back a tread.
                let why = if wheel.wear > BLOWS_OUT { LocKey::DiagWhyTreadGone } else { LocKey::DiagWhyPuncture };
                bad(LocKey::DiagFaultPuncture.with(at), why.into());
            }
        }
        if !self.off(BATTERY) && self.miswired.is_none() && sim.battery_volts < FLAT_BATTERY_V {
            bad(LocKey::DiagFaultFlat.into(), LocKey::DiagWhyFlat.with(tenths(sim.battery_volts)));
        }
        if sim.spark_wire_short {
            bad(LocKey::DiagFaultShort.into(), LocKey::DiagWhyShort.into());
        }
        if sim.running && !sim.charging {
            bad(LocKey::DiagFaultNoCharge.into(), LocKey::DiagWhyNoCharge.into());
        }
        if self.off(RADIATOR) && !sim.overheating {
            bad(LocKey::DiagFaultMissing.with(Arg::name(RADIATOR)), LocKey::DiagWhyNoRadiator.into());
        }
        if no_belt {
            // Worn through, it is still on its pulleys.
            let title = if self.off(BELT) { LocKey::DiagFaultMissing } else { LocKey::DiagFaultWorn };
            bad(title.with(Arg::name(BELT)), LocKey::DiagWhyNoBelt.into());
        }
        for (_, name, _) in TANKS {
            if self.off(name) {
                bad(LocKey::DiagFaultMissing.with(Arg::name(name)), LocKey::DiagWhyNoTank.into());
            }
        }
        for i in 0..4 {
            let spec = &WHEEL_SPECS[i];
            for (name, why) in
                [(spec.spring_part_name, LocKey::DiagWhyNoLeaf), (spec.shock_part_name, LocKey::DiagWhyNoDamper)]
            {
                if self.off(name) {
                    bad(LocKey::DiagFaultMissing.with(Arg::name(name)), why.into());
                }
            }
        }

        let mut worn = |title: Msg, why: Msg| out.push(Fault { health: Health::Worn, title, why });
        if sim.misfire_count > 0 {
            worn(LocKey::DiagFaultMisfire.with(sim.misfire_count), LocKey::DiagWhyMisfire.into());
        }
        let clogged = [FILTERS[0], FILTERS[1]].iter().any(|n| self.left(n).is_some_and(|c| c < FILTER_CLOGGED));
        if sim.sputtering && clogged {
            worn(LocKey::DiagFaultRough.into(), LocKey::DiagWhyClogged.into());
        } else if sim.sputtering && floods(sim.choke, sim.coolant_temp_c) {
            worn(LocKey::DiagFaultRough.into(), LocKey::DiagWhyFlooded.into());
        }
        if self.off(FILTERS[0]) {
            worn(LocKey::DiagFaultMissing.with(Arg::name(FILTERS[0])), LocKey::DiagWhyNoElement.into());
        }
        if low_coolant && !sim.overheating {
            worn(LocKey::DiagFaultLowCoolant.into(), LocKey::DiagWhyTopUp.with(coolant).with(coolant_max));
        }
        for i in 0..5 {
            let (wheel, at) = (self.wheels[i], wheel_key(i));
            if wheel.off || wheel.bare {
                continue;
            }
            if !wheel.punctured && wheel.pressure < SOFT_BAR {
                let why = LocKey::DiagWhySoft.with(tenths(wheel.pressure)).with(tenths(TARGET_BAR));
                worn(LocKey::DiagFaultSoft.with(at), why);
            }
            if wheel.wear > BALD {
                let why = if wheel.wear > BLOWS_OUT {
                    LocKey::DiagWhyTreadGone.into()
                } else {
                    LocKey::DiagWhyBald.with(percent_of(wheel.wear))
                };
                worn(LocKey::DiagFaultBald.with(at), why);
            }
            if wheel.slack_lugs > 0 {
                worn(LocKey::DiagFaultLugs.with(at), LocKey::DiagWhyLugs.with(wheel.slack_lugs));
            }
        }
        if !self.loose_wires.is_empty() {
            worn(LocKey::DiagFaultWires.into(), LocKey::DiagWhyWires.with(names(self.loose_wires.iter().copied())));
        }
        let mut wearing = |name: &str, below: f32, why: Msg| {
            if self.left(name).is_some_and(|c| c < below) {
                worn(LocKey::DiagFaultWorn.with(Arg::name(name)), why);
            }
        };
        for name in FILTERS {
            wearing(name, FILTER_CLOGGED, LocKey::DiagWhyFilter.into());
        }
        for i in 1..=4 {
            wearing(&format!("Part_UMZ417_SparkPlug_{i}"), PLUG_DEAD, LocKey::DiagWhySpark.into());
        }
        wearing(ROTOR, ROTOR_DEAD, LocKey::DiagWhySpark.into());
        if let Some(c) = self.left(BELT).filter(|&c| (BELT_BROKEN..BELT_SLIPS).contains(&c)) {
            wearing(BELT, BELT_SLIPS, LocKey::DiagWhyBeltSlips.with(percent_of(c)));
        }
        for name in CRANK_PARTS {
            wearing(name, BOX_DEAD, LocKey::DiagWhyCrank.into());
        }
        for name in SYNCHROS {
            wearing(name, SYNCHRO_WORN, LocKey::DiagWhySynchro.into());
        }
        let box_parts = [&SHAFTS[..], &BEARINGS[..], &GEARS[..], &[THROWOUT]].concat();
        for name in &box_parts {
            wearing(name, BOX_DEAD, LocKey::DiagWhyGearPart.into());
        }
        for name in [&CASE[..], &box_parts[..], &SYNCHROS[..]].concat() {
            if self.off(name) {
                let why = if name == THROWOUT { LocKey::DiagWhyNoRelease } else { LocKey::DiagWhyGearMissing };
                worn(LocKey::DiagFaultMissing.with(Arg::name(name)), why.into());
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Fault {
    health: Health,
    title: Msg,
    why: Msg,
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    parts: Query<'w, 's, (&'static DetachablePart, Option<&'static PartCondition>, Option<&'static TireState>)>,
    bolts: Query<'w, 's, &'static BoltSocket>,
    sim: Res<'w, EngineSimState>,
    fluids: Res<'w, VehicleFluids>,
    harness: Res<'w, Harness>,
    mass: Res<'w, VehicleMassReadout>,
}

impl Game<'_, '_> {
    fn van(&self) -> Van {
        let mut parts: HashMap<String, Part> = HashMap::new();
        for (name, &entity) in &self.registry.parts_by_name {
            let Ok((part, condition, _)) = self.parts.get(entity) else { continue };
            let condition = condition.map(|c| c.condition);
            parts.insert(name.clone(), Part { off: !part.installed, condition, slack: 0 });
        }
        let name_of = |e: Option<Entity>| e.and_then(|e| self.parts.get(e).ok()).map(|p| p.0.name.clone());
        let mut lugs: HashMap<WheelCorner, u32> = HashMap::new();
        let mut joints: Vec<(Joint, String)> = Vec::new();
        for bolt in &self.bolts {
            let owner = name_of(bolt.parent_part);
            // A part that is off takes its fasteners with it: only one on the van can be slack.
            if owner.as_deref().is_some_and(|n| parts.get(n).is_some_and(|p| p.off)) {
                continue;
            }
            if bolt.tightness >= LEAKS_BELOW {
                continue;
            }
            match bolt.is_wheel_lug {
                Some(corner) => *lugs.entry(corner).or_default() += 1,
                None => {
                    if let Some(part) = owner.as_ref().and_then(|n| parts.get_mut(n)) {
                        part.slack += 1;
                    }
                }
            }
            if let Some(joint) = joint_of(bolt) {
                joints.push((joint, owner.unwrap_or_else(|| bolt.name.clone())));
            }
        }
        let off = |name: &str| parts.get(name).is_some_and(|p| p.off);
        let slack = |wanted: &[Joint]| {
            let mut found: Vec<String> =
                joints.iter().filter(|(j, _)| wanted.contains(j)).map(|(_, part)| part.clone()).collect();
            found.sort();
            found.dedup();
            found
        };
        let gone = |of: &[&'static str]| of.iter().copied().filter(|n| off(n)).collect::<Vec<_>>();
        let tank = |i: usize| {
            let (valve, name, joint) = TANKS[i];
            if off(name) {
                return Leak::default();
            }
            // What the pump spills comes from the tank it draws on.
            let drawn = self.fluids.fuel_valve == valve;
            Leak {
                off: if drawn { gone(&[FUEL_PUMP]) } else { Vec::new() },
                slack: if drawn { slack(&[joint, Joint::Pump]) } else { slack(&[joint]) },
            }
        };
        let leaks = [
            Leak { off: gone(&OIL_PARTS), slack: slack(&[Joint::Drain, Joint::Oil]) },
            Leak { off: gone(&COOLANT_PARTS), slack: slack(&[Joint::Coolant]) },
            tank(0),
            tank(1),
        ];
        let wheel = |i: usize| {
            let (rim, corner) = match WHEEL_SPECS.get(i) {
                Some(spec) => (spec.rim_part_name, Some(spec.corner)),
                None => (SPARE_RIM, None),
            };
            let entity = self.registry.parts_by_name.get(rim);
            let tire = entity.and_then(|&e| self.parts.get(e).ok()).and_then(|p| p.2).cloned().unwrap_or_default();
            Wheel {
                off: off(rim),
                bare: off(&tyre_of(rim)),
                pressure: tire.pressure_bar,
                punctured: tire.punctured,
                wear: tire.tread_wear,
                grip: tire.grip_multiplier,
                compound: tire.tread(),
                slack_lugs: corner.and_then(|c| lugs.get(&c).copied()).unwrap_or(0),
            }
        };
        let wheels = std::array::from_fn(wheel);
        // As `engine_sim` reads the two cables.
        let made = |a, b| self.harness.made(a, b);
        let miswired = if made("Conn_Battery_Neg", "Conn_Starter") && made("Conn_Battery_Pos", GROUND) {
            Some(LocKey::DiagReversed)
        } else if made("Conn_Battery_Pos", "Conn_Starter") && made("Conn_Battery_Neg", GROUND) {
            None
        } else {
            Some(LocKey::DiagNotConnected)
        };
        let loose_wires = (0..CABLE_COUNT)
            .filter(|&c| [CableEnd::A, CableEnd::B].into_iter().any(|end| self.harness.at(c, end).is_none()))
            .map(cable_id)
            .collect();
        Van {
            parts,
            sim: self.sim.clone(),
            fluids: VehicleFluids {
                oil_liters: self.fluids.oil_liters,
                oil_max_liters: self.fluids.oil_max_liters,
                coolant_liters: self.fluids.coolant_liters,
                coolant_max_liters: self.fluids.coolant_max_liters,
                fuel_left_liters: self.fluids.fuel_left_liters,
                fuel_right_liters: self.fluids.fuel_right_liters,
                fuel_tank_max: self.fluids.fuel_tank_max,
                fuel_valve: self.fluids.fuel_valve,
                ..default()
            },
            leaks,
            wheels,
            loose_wires,
            miswired,
            mass_kg: self.mass.total_mass_kg,
            com: self.mass.com_local,
        }
    }
}

/// One zone of the view from above: what it is, the ground it covers in the van's x and z, its
/// health and what is written on it. `None` for a part that is not there.
struct Zone {
    x: (f32, f32),
    z: (f32, f32),
    health: Option<Health>,
    label: Option<Msg>,
}

impl Van {
    fn zones(&self) -> Vec<Zone> {
        let zone = |x: (f32, f32), z: (f32, f32), name: &str, health: Health, label: Option<LocKey>| Zone {
            x,
            z,
            health: (!self.off(name)).then_some(health),
            label: label.map(Msg::from),
        };
        let mut zones = Vec::new();
        for (name, z) in [("Part_Axle_Front", 1.15), ("Part_Axle_Rear", -1.15)] {
            zones.push(zone((-0.62, 0.62), (z - 0.04, z + 0.04), name, self.health(name, 0.01), None));
        }
        for (i, spec) in WHEEL_SPECS.iter().enumerate() {
            let (x, z) = (spec.mount_local.x.signum(), spec.mount_local.z);
            let across = |a: f32, b: f32| if x > 0.0 { (a, b) } else { (-b, -a) };
            let slack = |name: &str| if self.part(name).slack > 0 { Health::Worn } else { Health::Good };
            let spring = spec.spring_part_name;
            zones.push(zone(across(0.36, 0.45), (z - 0.55, z + 0.55), spring, slack(spring), None));
            let shock = spec.shock_part_name;
            zones.push(zone(across(0.49, 0.58), (z - 0.1, z + 0.1), shock, slack(shock), None));
            let mut tyre = zone(across(0.62, 0.90), (z - 0.37, z + 0.37), spec.rim_part_name, self.wheel_health(i), None);
            let wheel = self.wheels[i];
            tyre.label = (!wheel.off && !wheel.bare).then(|| LocKey::Plain.with(tenths(wheel.pressure)));
            zones.push(tyre);
        }
        for (i, (_, name, _)) in TANKS.into_iter().enumerate() {
            let x = if i == 0 { (0.52, 0.88) } else { (-0.88, -0.52) };
            zones.push(zone(x, (-0.60, 0.28), name, self.tank(i).1, Some(LocKey::DiagTankShort)));
        }
        let mut spare = zone((-0.16, 0.36), (-1.96, -1.44), SPARE_RIM, self.wheel_health(4), None);
        let wheel = self.wheels[4];
        spare.label = (!wheel.off && !wheel.bare).then(|| LocKey::Plain.with(tenths(wheel.pressure)));
        zones.push(spare);
        zones.push(zone((-0.18, 0.18), (0.00, 0.34), TRANSFER, self.health(TRANSFER, 0.01), Some(LocKey::DiagTransferShort)));
        zones.push(zone((-0.18, 0.18), (0.38, 0.72), CASE[0], self.gearbox_health(), Some(LocKey::DiagGearbox)));
        zones.push(zone((-0.30, 0.30), (0.76, 1.56), "Part_UMZ417_Block", self.engine_health(), Some(LocKey::DiagEngine)));
        zones.push(zone((-0.39, 0.39), (1.68, 1.96), RADIATOR, self.radiator_health(), Some(LocKey::DiagRadiator)));
        zones.push(zone((0.39, 0.77), (0.46, 0.74), BATTERY, self.battery_health(), Some(LocKey::DiagBatteryShort)));
        zones
    }
}

pub struct DiagnosticsPlugin;

impl Plugin for DiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(FillPage));
    }
}

fn fill(mut commands: Commands, pages: Query<(Entity, &Page), Added<Page>>, game: Game, fonts: Res<Fonts>) {
    let Some((page, _)) = pages.iter().find(|(_, page)| page.0 == Tab::Diagnostics) else { return };
    let van = game.van();
    commands.entity(page).with_children(|page| {
        view_from_above(page, &fonts, &van);
        let readings = van.readings();
        for half in readings.chunks(3) {
            page.spawn(column(px(318))).with_children(|col| {
                for (title, lines) in half {
                    card(col, &fonts, *title, Node::default()).with_children(|card| {
                        if *title == LocKey::DiagTyres {
                            card.spawn((text(&fonts, LocKey::DiagTyreColumns, 11.0, MUTED), Node { align_self: AlignSelf::End, ..default() }));
                        }
                        for (label, value, health) in lines {
                            card.spawn(row(&fonts, label.clone(), value.clone(), health.ink()));
                        }
                    });
                }
            });
        }
        fault_list(page, &fonts, &van.faults());
    });
}

fn view_from_above(page: &mut ChildSpawnerCommands, fonts: &Fonts, van: &Van) {
    // The van's left (+X) is on the left of the picture and its nose at the top.
    let place = |x: (f32, f32), z: (f32, f32)| Node {
        position_type: PositionType::Absolute,
        left: px(VIEW_W / 2.0 - x.1 * PX_PER_M),
        top: px(VIEW_H / 2.0 - z.1 * PX_PER_M),
        width: px((x.1 - x.0) * PX_PER_M),
        height: px((z.1 - z.0) * PX_PER_M),
        border: UiRect::all(px(1)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    };
    page.spawn(column(px(VIEW_W))).with_children(|col| {
        col.spawn((
            Node { width: px(VIEW_W), height: px(VIEW_H), flex_shrink: 0.0, ..default() },
            Pickable::IGNORE,
        ))
        .with_children(|view| {
            let mut body = place((-0.97, 0.97), (-2.09, 2.10));
            body.border = UiRect::all(px(2));
            body.border_radius = BorderRadius::all(px(18));
            view.spawn((body, BorderColor::all(BORDER), Pickable::IGNORE));
            view.spawn((text(fonts, LocKey::DiagFront, 10.0, MUTED), place((-0.3, 0.3), (2.10, 2.22))));
            for zone in van.zones() {
                let mut node = place(zone.x, zone.z);
                node.border_radius = BorderRadius::all(px(RADIUS * 2.0));
                // What is missing leaves a red outline of where it was.
                let (fill, edge) = match zone.health {
                    Some(health) => (health.fill().with_alpha(0.38), health.fill()),
                    None => (CARD.with_alpha(0.0), ALERT),
                };
                let mut drawn = view.spawn((node, BackgroundColor(fill), BorderColor::all(edge), Pickable::IGNORE));
                if let Some(label) = zone.label {
                    drawn.with_child(bold(fonts, label, 10.0, TEXT));
                }
            }
        });
        let legend = Node { flex_wrap: FlexWrap::Wrap, column_gap: px(GAP), row_gap: px(2), ..default() };
        col.spawn((legend, Pickable::IGNORE)).with_children(|legend| {
            for (health, key) in
                [(Health::Good, LocKey::DiagGood), (Health::Worn, LocKey::DiagWorn), (Health::Bad, LocKey::DiagBad)]
            {
                legend.spawn((
                    Node { align_items: AlignItems::Center, column_gap: px(4), ..default() },
                    Pickable::IGNORE,
                    children![
                        (
                            Node { width: px(10), height: px(10), ..default() },
                            BackgroundColor(health.fill()),
                            Pickable::IGNORE
                        ),
                        text(fonts, key, 11.0, MUTED),
                    ],
                ));
            }
        });
    });
}

/// The one part of the tab that can outgrow it, so it scrolls.
fn fault_list(page: &mut ChildSpawnerCommands, fonts: &Fonts, faults: &[Fault]) {
    let node = Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), min_height: px(0), ..default() };
    card(page, fonts, LocKey::DiagFaults, node).with_children(|card| {
        scrolling(card, |list| {
            if faults.is_empty() {
                list.spawn(text(fonts, LocKey::DiagNoFaults, 13.0, SAGE));
            }
            for fault in faults {
                list.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_shrink: 0.0,
                        padding: UiRect::left(px(6)),
                        border: UiRect::left(px(2)),
                        ..default()
                    },
                    BorderColor::all(fault.health.fill()),
                    Pickable::IGNORE,
                    children![
                        bold(fonts, fault.title.clone(), 12.5, fault.health.fill()),
                        text(fonts, fault.why.clone(), 12.0, TEXT),
                    ],
                ));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A van with nothing wrong: full of oil and coolant, the battery charged.
    fn sound() -> Van {
        let sim = EngineSimState { battery_volts: 12.6, missing_reason: None, ..default() };
        Van { sim, mass_kg: 1900.0, ..default() }
    }

    fn titles(van: &Van) -> Vec<LocKey> {
        van.faults().iter().map(|f| f.title.key).collect()
    }

    #[test]
    fn a_sound_van_has_no_faults_and_nothing_red() {
        let van = sound();
        assert_eq!(titles(&van), []);
        assert!(van.zones().iter().all(|z| z.health == Some(Health::Good)));
        let wrong: Vec<_> = van.readings().into_iter().flat_map(|(_, l)| l).filter(|l| l.2 != Health::Good).collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn each_thing_wrong_is_a_fault_with_its_reason() {
        let mut van = sound();
        van.wheels[0].punctured = true;
        van.fluids.oil_liters = 2.0;
        van.leaks[0].off = vec!["Part_UMZ417_DrainPlug"];
        van.parts.insert("Part_Susp_Shock_RL".into(), Part { off: true, ..default() });
        van.parts.insert(SYNCHROS[0].into(), Part { condition: Some(0.3), ..default() });
        assert_eq!(
            titles(&van),
            [
                LocKey::DiagFaultLowOil,
                LocKey::DiagFaultOilLeak,
                LocKey::DiagFaultPuncture,
                LocKey::DiagFaultMissing,
                LocKey::DiagFaultWorn,
            ]
        );
        // The wheel the game calls front left stands on the van's right.
        assert_eq!(van.faults()[2].title, LocKey::DiagFaultPuncture.with(LocKey::DiagFrontRight));
        assert_eq!(van.corner(2), (LocKey::DiagNoShock.into(), Health::Bad));
    }

    fn why(van: &Van, title: impl Into<Msg>) -> Option<LocKey> {
        let title = title.into();
        van.faults().into_iter().find(|f| f.title == title).map(|f| f.why.key)
    }

    fn off() -> Part {
        Part { off: true, ..default() }
    }

    #[test]
    fn only_dry_bearings_are_blamed_for_dry_bearings() {
        let mut van = sound();
        van.sim.overheating = true;
        assert_eq!(why(&van, LocKey::DiagFaultOverheat), Some(LocKey::DiagWhyStillHot));
        van.sim.oil_knocking = true;
        assert_eq!(why(&van, LocKey::DiagFaultOverheat), Some(LocKey::DiagWhyHot));
    }

    #[test]
    fn a_missing_air_element_is_not_taken_for_the_choke() {
        let mut van = sound();
        van.parts.insert(FILTERS[0].into(), off());
        (van.sim.running, van.sim.charging, van.sim.sputtering) = (true, true, true);
        assert_eq!(titles(&van), [LocKey::DiagFaultMissing]);
        assert_eq!(van.faults()[0].why.key, LocKey::DiagWhyNoElement);
        (van.sim.choke, van.sim.coolant_temp_c) = (0.8, 90.0);
        assert_eq!(why(&van, LocKey::DiagFaultRough), Some(LocKey::DiagWhyFlooded));
        // The choke of a cold engine floods nothing.
        van.sim.coolant_temp_c = 20.0;
        assert_eq!(why(&van, LocKey::DiagFaultRough), None);
    }

    #[test]
    fn a_tyre_worn_through_is_not_to_be_patched() {
        let mut van = sound();
        let at = wheel_key(0);
        van.wheels[0].wear = 0.9;
        assert_eq!(why(&van, LocKey::DiagFaultBald.with(at)), Some(LocKey::DiagWhyBald));
        van.wheels[0].wear = 0.97;
        assert_eq!(why(&van, LocKey::DiagFaultBald.with(at)), Some(LocKey::DiagWhyTreadGone));
        van.wheels[0].punctured = true;
        assert_eq!(why(&van, LocKey::DiagFaultPuncture.with(at)), Some(LocKey::DiagWhyTreadGone));
        van.wheels[0].wear = 0.1;
        assert_eq!(why(&van, LocKey::DiagFaultPuncture.with(at)), Some(LocKey::DiagWhyPuncture));
    }

    #[test]
    fn a_battery_with_a_cable_off_is_not_called_flat() {
        let mut van = sound();
        van.sim.battery_volts = 0.0;
        assert_eq!(titles(&van), [LocKey::DiagFaultFlat]);
        for wrong in [LocKey::DiagNotConnected, LocKey::DiagReversed] {
            van.miswired = Some(wrong);
            assert_eq!(titles(&van), []);
            assert_eq!(van.battery_health(), Health::Bad);
            let row = van.readings()[5].1[0].clone();
            assert_eq!((row.1, row.2), (wrong.into(), Health::Bad));
        }
    }

    #[test]
    fn a_belt_worn_through_is_worn_not_missing() {
        let mut van = sound();
        van.parts.insert(BELT.into(), Part { condition: Some(0.03), ..default() });
        assert_eq!(titles(&van), [LocKey::DiagFaultWorn]);
        van.parts.insert(BELT.into(), off());
        assert_eq!(titles(&van), [LocKey::DiagFaultMissing]);
    }

    #[test]
    fn a_blown_gasket_is_why_the_coolant_goes() {
        let mut van = sound();
        assert_eq!(van.leak_why(1), None);
        van.parts.insert(GASKET.into(), Part { condition: Some(0.0), ..default() });
        assert_eq!(van.leak_why(1), Some(LocKey::DiagWhyThroughGasket.into()));
    }
}
