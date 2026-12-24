//! What a save holds: plain data keyed by GLB node name, `SpawnedId` or a numbered id, never an
//! `Entity`. A derived `Default` would mean a removed part and a slack bolt, so what a file leaves
//! out is either as the factory had it, or "not said" (`None`, `UNSAID`) for `merge` to fill from
//! the world as it was born.
//!
//! A name a DTO does not know is an error: a misspelled block would otherwise load as if it had
//! been left out, and the next saves would write over what it held. So a field added here needs a
//! new `VERSION` if an older game is to say "newer" of the file rather than "broken".

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::super::assets::WheelCorner;
use super::super::atmos_weather::WeatherPreset;
use super::super::cab_controls::{CabControlsState, WiperMode};
use super::super::engine_sim::{DriveMode, EngineSimState};
use super::super::fluids::{FluidKind, FuelTankSelect, ServicePointKind, VehicleFluids};
use super::super::orders::OrdersState;
use super::super::tire_physics::{TireCompound, TireState};
use super::walk::{Fields, Walk, fields};

/// The only version this game reads and writes.
pub const VERSION: u32 = 1;

/// A number the file did not say and that has no factory value: `merge` takes the world's.
pub const UNSAID: f32 = f32::NAN;

/// The start of the id of a bought thing. Those are not born with the world.
pub const SPAWNED: &str = "spawned:";

/// The whole saved game.
///
/// `parts`, `bolts`, `wires`, `items`, `tires` and `jacks` name things the world is born with;
/// bought items, `loose_fasteners` and `puddles` are the file's own, and its list is the whole list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SaveV1 {
    pub version: u32,
    /// Unix seconds.
    pub saved_at: u64,
    /// The van's parts, by node name.
    pub parts: BTreeMap<String, PartDto>,
    /// Bolt sockets, by node name.
    pub bolts: BTreeMap<String, BoltDto>,
    /// Bolts out of their sockets, `bolt:000` and on (`renumber`).
    pub loose_fasteners: BTreeMap<String, FastenerDto>,
    /// Both ends of each wire, by the wire's name.
    pub wires: BTreeMap<String, WireDto>,
    /// Tools and workshop things by node name, bought ones by `SpawnedId`.
    pub items: BTreeMap<String, ItemDto>,
    pub hands: Option<HandsDto>,
    pub fluids: Option<FluidsDto>,
    /// `puddle:00` and on (`renumber`).
    pub puddles: BTreeMap<String, PuddleDto>,
    /// The tyre on each rim and on the spare, by the rim's node name.
    pub tires: BTreeMap<String, TyreDto>,
    pub engine: Option<EngineDto>,
    pub cab: Option<CabDto>,
    /// By the jack's node name.
    pub jacks: BTreeMap<String, JackDto>,
    pub world: Option<WorldDto>,
    pub orders: Option<OrdersDto>,
    pub player: Option<PlayerDto>,
    pub van: Option<Pose>,
    /// The body is up on the hoist.
    pub body_lifted: bool,
}

/// Where something is and how it is turned (x, y, z, w).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pose {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
}

impl Default for Pose {
    fn default() -> Self {
        Self { pos: [UNSAID; 3], rot: [0.0, 0.0, 0.0, 1.0] }
    }
}

impl Pose {
    pub fn new(pos: Vec3, rot: Quat) -> Self {
        Self { pos: pos.to_array(), rot: rot.to_array() }
    }

    pub fn translation(&self) -> Vec3 {
        Vec3::from_array(self.pos)
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_array(self.rot)
    }

    pub fn transform(&self) -> Transform {
        Transform::from_translation(self.translation()).with_rotation(self.rotation())
    }
}

/// Where a part out of the van, an item or a handful of bolts is. One place each.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Place {
    /// Lying free. `clear`: it has been outside the van, which it then collides with.
    Loose {
        #[serde(default)]
        at: Pose,
        #[serde(default)]
        clear: bool,
    },
    /// Standing where it was put down: a jack.
    Stood(Pose),
    /// Locked to the van's floor; the pose is in the van's frame.
    Cargo(Pose),
    /// In a toolbox or bag slot; `order` is where it comes in the container's list.
    Stowed {
        #[serde(default)]
        container: String,
        #[serde(default)]
        slot: u32,
        #[serde(default)]
        order: u32,
    },
    /// In a hand or on the back: `hands` says which.
    Held,
    /// On the lamp hook of this name.
    Hung(String),
    /// A socket on this ratchet.
    Ratchet(String),
    /// Chains wrapped over the tyre on this rim.
    Chains(String),
    /// The funnel, standing in a filler.
    Filler(ServicePointKind),
}

impl Default for Place {
    fn default() -> Self {
        Self::Loose { at: Pose::default(), clear: false }
    }
}

impl Place {
    /// The pose of a place that has one of its own.
    pub fn pose(&self) -> Option<&Pose> {
        match self {
            Self::Loose { at, .. } | Self::Stood(at) | Self::Cargo(at) => Some(at),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PartDto {
    pub installed: bool,
    /// Only the consumable parts wear.
    pub condition: Option<f32>,
    /// Where a part lies that is not installed.
    pub place: Option<Place>,
}

impl Default for PartDto {
    fn default() -> Self {
        Self { installed: true, condition: None, place: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BoltDto {
    pub tightness: f32,
    pub occupied: bool,
}

impl Default for BoltDto {
    fn default() -> Self {
        Self { tightness: 1.0, occupied: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FastenerDto {
    /// The wrench that fits.
    pub size: u8,
    pub count: u8,
    pub place: Option<Place>,
}

impl Default for FastenerDto {
    fn default() -> Self {
        Self { size: 13, count: 1, place: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum WireEnd {
    /// The file does not say: as the van was built.
    #[default]
    Unsaid,
    Hanging,
    /// On this terminal.
    On(String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WireDto {
    pub a: WireEnd,
    pub b: WireEnd,
}

/// A thing of the workshop or the shop.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemDto {
    /// The GLB node it is made from; a bought one is made again from the shelf's display of it.
    pub node: String,
    pub place: Option<Place>,
    pub condition: Option<f32>,
    pub fluid: Option<FluidDto>,
    /// A tyre that is on no rim.
    pub tyre: Option<TyreDto>,
    /// How many slots a container has, 0 for anything else. The world's own, never the file's.
    pub slots: u32,
}

/// What is in the hands and on the back, by id: a part, an item or a handful of bolts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HandsDto {
    pub main: Option<String>,
    pub off: Option<String>,
    pub worn: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FluidDto {
    pub kind: FluidKind,
    pub litres: f32,
}

impl Default for FluidDto {
    fn default() -> Self {
        Self { kind: FluidKind::MotorOil, litres: UNSAID }
    }
}

/// The van's fluids and the drum they are drained into.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FluidsDto {
    pub oil_l: f32,
    pub coolant_l: f32,
    pub fuel_left_l: f32,
    pub fuel_right_l: f32,
    pub valve: FuelTankSelect,
    pub boiled_off_l: f32,
    pub waste_drum: FluidDto,
}

impl Default for FluidsDto {
    fn default() -> Self {
        let born = VehicleFluids::default();
        Self {
            oil_l: born.oil_liters,
            coolant_l: born.coolant_liters,
            fuel_left_l: born.fuel_left_liters,
            fuel_right_l: born.fuel_right_liters,
            valve: born.fuel_valve,
            boiled_off_l: born.boiled_off_l,
            waste_drum: FluidDto::default(),
        }
    }
}

/// A slick on the ground. How wide it is follows from the litres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PuddleDto {
    pub kind: FluidKind,
    pub litres: f32,
    pub aspect: f32,
    pub pos: [f32; 3],
    pub yaw: f32,
}

impl Default for PuddleDto {
    fn default() -> Self {
        Self { kind: FluidKind::MotorOil, litres: 0.0, aspect: 1.0, pos: [UNSAID; 3], yaw: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TyreDto {
    pub compound: TireCompound,
    pub pressure_bar: f32,
    pub punctured: bool,
    pub leak_rate_bar_s: f32,
    pub tread_wear: f32,
}

impl Default for TyreDto {
    fn default() -> Self {
        let born = TireState::default().tyre();
        Self {
            compound: born.compound,
            pressure_bar: born.pressure_bar,
            punctured: born.punctured,
            leak_rate_bar_s: born.leak_rate_bar_s,
            tread_wear: born.tread_wear,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EngineDto {
    pub ignition_on: bool,
    pub running: bool,
    pub seized: bool,
    pub choke: f32,
    pub coolant_temp_c: f32,
    pub battery_volts: f32,
    pub headlights_on: bool,
    pub gasket_heat_s: f32,
    pub gear: i8,
    pub lever_gap: (i8, i8),
    pub drive_mode: DriveMode,
    pub handbrake: bool,
    pub cabin_temp_c: f32,
    pub windshield_frost: f32,
}

impl Default for EngineDto {
    fn default() -> Self {
        let born = EngineSimState::default();
        Self {
            ignition_on: born.ignition_on,
            running: born.running,
            seized: born.seized,
            choke: born.choke,
            coolant_temp_c: born.coolant_temp_c,
            battery_volts: born.battery_volts,
            headlights_on: born.headlights_on,
            gasket_heat_s: born.gasket_heat_s,
            gear: born.gear,
            lever_gap: born.lever_gap,
            drive_mode: born.drive_mode,
            handbrake: born.handbrake,
            cabin_temp_c: born.cabin_temp_c,
            windshield_frost: born.windshield_frost,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CabDto {
    pub wiper_mode: WiperMode,
    pub heater_fan_on: bool,
    pub cabin_light_on: bool,
    pub doghouse_latched: [bool; 4],
    pub window_crank_l_turns: f32,
    pub window_crank_r_turns: f32,
    /// Every hinge of the van and lid of a container, by node name: whether it is open.
    pub hinges: BTreeMap<String, bool>,
}

impl Default for CabDto {
    fn default() -> Self {
        let born = CabControlsState::default();
        Self {
            wiper_mode: born.wiper_mode,
            heater_fan_on: born.heater_fan_on,
            cabin_light_on: born.cabin_light_on,
            doghouse_latched: born.doghouse_latched,
            window_crank_l_turns: born.window_crank_l_turns,
            window_crank_r_turns: born.window_crank_r_turns,
            hinges: BTreeMap::new(),
        }
    }
}

/// The point of the van over a jack (van's frame) and its height when the saddle met it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SaddleDto {
    pub at: [f32; 3],
    pub rest: f32,
}

impl Default for SaddleDto {
    fn default() -> Self {
        Self { at: [UNSAID; 3], rest: UNSAID }
    }
}

/// Where the jack itself stands is its item's place.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JackDto {
    pub corner: Option<WheelCorner>,
    /// Under an axle: `Some(true)` the front one.
    pub axle: Option<bool>,
    pub height: f32,
    pub target: f32,
    pub saddle: Option<SaddleDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldDto {
    /// Time of day, hours.
    pub hour: f32,
    /// `None`: the player chose none, the look's own sky is in force.
    pub weather: Option<WeatherPreset>,
    /// How wet the ground is, 0..1.
    pub wetness: f32,
    pub snow_depth: f32,
    pub van_wetness: f32,
    pub van_mud: f32,
    pub garage_lights: bool,
    /// Whether each garage gate is open, by node name.
    pub gates: BTreeMap<String, bool>,
    /// The lamp hooks there are, by name. The world's own, never the file's.
    pub hooks: BTreeSet<String>,
    /// Which road hazards are on the map.
    pub hazards_seen: Vec<bool>,
}

impl Default for WorldDto {
    fn default() -> Self {
        Self {
            hour: UNSAID,
            weather: None,
            wetness: 0.0,
            snow_depth: 0.0,
            van_wetness: 0.0,
            van_mud: 0.0,
            garage_lights: true,
            gates: BTreeMap::new(),
            hooks: BTreeSet::new(),
            hazards_seen: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OrdersDto {
    pub money_uah: i32,
    pub completed: u32,
    pub failed: u32,
    pub next_job_in: f32,
    /// Time left of the job in hand; the job itself follows from the two counts.
    pub time_left_s: Option<f32>,
    /// Things bought so far: the next `SpawnedId` is numbered after it.
    pub bought: u32,
}

impl Default for OrdersDto {
    fn default() -> Self {
        let born = OrdersState::default();
        Self {
            money_uah: born.money_uah,
            completed: born.completed,
            failed: born.failed,
            next_job_in: born.next_job_in,
            time_left_s: None,
            bought: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerDto {
    /// The middle of the capsule.
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub in_cab: bool,
    pub crouching: bool,
}

impl Default for PlayerDto {
    fn default() -> Self {
        Self { pos: [UNSAID; 3], yaw: 0.0, pitch: 0.0, in_cab: false, crouching: false }
    }
}

fields!(SaveV1 {
    version, saved_at as same_world, parts, bolts, loose_fasteners, wires, items, hands, fluids, puddles, tires,
    engine, cab, jacks, world, orders, player, van, body_lifted,
});
fields!(Pose { pos as point, rot as rotation });
fields!(PartDto { installed, condition, place });
fields!(BoltDto { tightness, occupied });
fields!(FastenerDto { size, count, place });
fields!(WireDto { a, b });
fields!(ItemDto { node, place, condition, fluid, tyre, slots });
fields!(HandsDto { main, off, worn });
fields!(FluidDto { kind, litres });
fields!(FluidsDto { oil_l, coolant_l, fuel_left_l, fuel_right_l, valve, boiled_off_l, waste_drum });
fields!(PuddleDto { kind, litres, aspect, pos as point, yaw as angle });
fields!(TyreDto { compound, pressure_bar, punctured, leak_rate_bar_s, tread_wear });
fields!(EngineDto {
    ignition_on, running, seized, choke, coolant_temp_c, battery_volts, headlights_on, gasket_heat_s, gear,
    lever_gap, drive_mode, handbrake, cabin_temp_c, windshield_frost,
});
fields!(CabDto {
    wiper_mode, heater_fan_on, cabin_light_on, doghouse_latched, window_crank_l_turns, window_crank_r_turns, hinges,
});
fields!(SaddleDto { at as point, rest as length });
fields!(JackDto { corner, axle, height as length, target as length, saddle });
fields!(WorldDto {
    hour, weather, wetness, snow_depth, van_wetness, van_mud, garage_lights, gates, hooks, hazards_seen,
});
fields!(OrdersDto { money_uah, completed, failed, next_job_in, time_left_s, bought });
fields!(PlayerDto { pos as point, yaw as angle, pitch as angle, in_cab, crouching });

impl Walk {
    /// Two saves of one world differ in when they were made, and in nothing else for that.
    fn same_world(&mut self, _: &mut u64, _: &u64) {}
}

impl Fields for WireEnd {
    fn walk(&mut self, other: &Self, w: &mut Walk) {
        w.exact(self, other);
    }
}

impl Fields for Place {
    fn walk(&mut self, other: &Self, w: &mut Walk) {
        match (self, other) {
            (Self::Loose { at, clear }, Self::Loose { at: other, clear: was_clear }) => {
                w.at("at", |w| at.walk(other, w));
                w.at("clear", |w| w.exact(clear, was_clear));
            }
            (Self::Stood(at), Self::Stood(other)) | (Self::Cargo(at), Self::Cargo(other)) => at.walk(other, w),
            (place, other) => {
                // Of another kind, so there is nothing to mend its numbers from but itself.
                if w.mending()
                    && let Self::Loose { at, .. } | Self::Stood(at) | Self::Cargo(at) = place
                {
                    let own = *at;
                    at.walk(&own, w);
                }
                w.exact(place, other);
            }
        }
    }
}
