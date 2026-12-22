//! Cabin climate: how cold it is inside the van and how fast the windscreen ices over.
//!
//! Kept separate from the engine so the behaviour is testable without a window: the garage
//! counts as heated, the heater fan only helps once the coolant is actually warm, and the
//! windscreen only frosts when the van sits out in sub-zero air with no warm air blowing on it.

/// Temperatures in °C and frost in 0..1.
#[derive(Debug, Clone, Copy)]
pub struct CabinClimate {
    pub ambient_c: f32,
    pub cabin_c: f32,
    pub windshield_frost: f32,
}

impl CabinClimate {
    pub fn new(ambient_c: f32, cabin_c: f32, windshield_frost: f32) -> Self {
        Self {
            ambient_c,
            cabin_c,
            windshield_frost: windshield_frost.clamp(0.0, 1.0),
        }
    }

    /// Heat the heater can actually deliver right now, in °C above ambient.
    pub fn heater_heat(&self, heater_on: bool, engine_running: bool, coolant_c: f32) -> f32 {
        if heater_on && engine_running {
            ((coolant_c - 30.0) / 60.0).clamp(0.0, 1.0) * 45.0
        } else {
            0.0
        }
    }

    pub fn step(&mut self, input: ClimateInput) {
        let dt = input.dt.max(0.0);
        let heater_heat = self.heater_heat(input.heater_on, input.engine_running, input.coolant_c);

        let base = if input.in_garage {
            GARAGE_CABIN_TARGET_C
        } else {
            self.ambient_c
        };
        let target = base + heater_heat;
        self.cabin_c += (target - self.cabin_c) * (dt * CABIN_RATE_PER_S).min(1.0);

        let frosting = !input.in_garage && self.ambient_c < 0.0 && heater_heat < DEFROST_HEAT_C;
        let rate = if frosting { FROST_GROW_PER_S } else { FROST_MELT_PER_S };
        self.windshield_frost = (self.windshield_frost + rate * dt).clamp(0.0, 1.0);

        if input.wipers_on {
            self.windshield_frost = (self.windshield_frost - WIPER_CLEAR_PER_S * dt).max(0.0);
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ClimateInput {
    pub in_garage: bool,
    pub heater_on: bool,
    pub engine_running: bool,
    pub coolant_c: f32,
    pub wipers_on: bool,
    pub dt: f32,
}

/// The garage is heated to about +8 °C, so the van never freezes while it is parked inside.
pub const GARAGE_CABIN_TARGET_C: f32 = 8.0;
const CABIN_RATE_PER_S: f32 = 0.06;
/// Above this much delivered heat the windscreen no longer ices.
const DEFROST_HEAT_C: f32 = 12.0;
const FROST_GROW_PER_S: f32 = 0.010;
const FROST_MELT_PER_S: f32 = -0.030;
const WIPER_CLEAR_PER_S: f32 = 0.045;

/// Frost level at which the cab cluster warns the driver.
pub const FROST_WARNING: f32 = 0.55;
