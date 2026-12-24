use bevy::prelude::*;

use super::input::{Action, Actions};
use super::assets::{
    BukhankaRegistry, BukhankaRoot, DetachablePart, HingeKind, HingePart, VehicleHeadlightSpot,
};
use super::engine_sim::EngineSimState;
use super::flexible_wiring::Harness;
use super::fluids::VehicleFluids;
use super::i18n::LocKey;
use super::inventory::{HandsState, MechanicSfx};

/// 3-position ignition cylinder state turned via `Part_Switch_IgnitionKey`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IgnitionPos {
    #[default]
    Off,
    Acc,
    Start,
}

/// Time from the start of one intermittent stroke to the start of the next.
const WIPER_INTERVAL_S: f32 = 4.0;

/// 4-step windshield wiper switch state toggled via `Part_Switch_Wipers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum WiperMode {
    #[default]
    Off,
    Intermittent,
    Slow,
    Fast,
}

impl WiperMode {
    pub fn key(self) -> LocKey {
        match self {
            Self::Off => LocKey::CabWiperOff,
            Self::Intermittent => LocKey::CabWiperIntermittent,
            Self::Slow => LocKey::CabWiperSlow,
            Self::Fast => LocKey::CabWiperFast,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Intermittent,
            Self::Intermittent => Self::Slow,
            Self::Slow => Self::Fast,
            Self::Fast => Self::Off,
        }
    }

    /// Strokes a minute, there and back, while one is under way.
    pub fn strokes_per_min(self) -> f32 {
        match self {
            Self::Fast => 65.0,
            _ => 45.0,
        }
    }
}

impl CabControlsState {
    /// Moves the wiper motor. A stroke once begun is finished, so switching off parks the blades.
    pub fn run_wipers(&mut self, dt: f32) {
        self.wiper_wait_s = (self.wiper_wait_s - dt).max(0.0);
        // A phase of exactly zero is parked.
        if self.wiper_phase == 0.0 {
            let start = match self.wiper_mode {
                WiperMode::Off => false,
                WiperMode::Intermittent => self.wiper_wait_s <= 0.0,
                WiperMode::Slow | WiperMode::Fast => true,
            };
            if !start {
                return;
            }
            self.wiper_wait_s = WIPER_INTERVAL_S;
        }
        self.wiper_phase += dt * self.wiper_mode.strokes_per_min() * std::f32::consts::TAU / 60.0;
        if self.wiper_phase >= std::f32::consts::TAU {
            self.wiper_phase = match self.wiper_mode {
                WiperMode::Slow | WiperMode::Fast => self.wiper_phase - std::f32::consts::TAU,
                WiperMode::Off | WiperMode::Intermittent => 0.0,
            };
        }
        self.wiper_angle = super::body_layout::WIPER_SWEEP * 0.5 * (1.0 - self.wiper_phase.cos());
    }
}

/// Interactive cab switch, pull knob, valve lever, latch, or window crank marker.
#[derive(Component, Debug, Clone, Copy)]
pub struct CabControl {
    pub kind: CabControlKind,
    pub rest_pos: Vec3,
    pub rest_rot: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CabControlKind {
    IgnitionKey,
    HeadlightsSwitch,
    WipersSwitch,
    HeaterFanSwitch,
    CabinLightSwitch,
    ChokeLever,
    FuelTankSelector,
    WindowCrankL,
    WindowCrankR,
    DoghouseLatch(u8), // 1..=4
}

impl CabControlKind {
    pub fn key(self) -> LocKey {
        match self {
            Self::IgnitionKey => LocKey::CabIgnitionKey,
            Self::HeadlightsSwitch => LocKey::CabHeadlightsSwitch,
            Self::WipersSwitch => LocKey::CabWipersSwitch,
            Self::HeaterFanSwitch => LocKey::CabHeaterFanSwitch,
            Self::CabinLightSwitch => LocKey::CabCabinLightSwitch,
            Self::ChokeLever => LocKey::CabChokeKnob,
            Self::FuelTankSelector => LocKey::CabFuelTankSelector,
            Self::WindowCrankL => LocKey::CabWindowCrankDriver,
            Self::WindowCrankR => LocKey::CabWindowCrankPassenger,
            Self::DoghouseLatch(i) => match i {
                1 => LocKey::CabDoghouseLatchFl,
                2 => LocKey::CabDoghouseLatchRl,
                3 => LocKey::CabDoghouseLatchFr,
                _ => LocKey::CabDoghouseLatchRr,
            },
        }
    }
}

/// Animated windshield wiper arm & blade pivoted at its base shaft.
#[derive(Component, Debug, Clone, Copy)]
pub struct AnimWiper {
    pub is_left: bool,
    pub rest_rotation: Quat,
}

/// Animated hanging pedal pivoted at the firewall clevis bracket.
#[derive(Component, Debug, Clone, Copy)]
pub struct AnimPedal {
    pub kind: PedalKind,
    pub rest_rotation: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PedalKind {
    Clutch,
    Brake,
    Gas,
}

#[derive(Component)]
pub struct CabinCeilingLight;

/// Soft always-on bounce inside the cab so the dashboard, seats and door cards never read as
/// flat black silhouettes while the player sits inside.
#[derive(Component)]
pub struct InteriorFillLight;

#[derive(Component)]
pub struct DashBacklightLight;

#[derive(Component)]
pub struct VehicleTaillightPoint;

/// Shared state for all interactive interior controls, wipers, lights, and doghouse latches.
#[derive(Resource, Debug, Clone)]
pub struct CabControlsState {
    pub ignition_pos: IgnitionPos,
    pub key_hold_start: bool,
    pub wiper_mode: WiperMode,
    pub wiper_phase: f32,
    pub wiper_angle: f32,
    /// Until the next intermittent stroke.
    pub wiper_wait_s: f32,
    pub heater_fan_on: bool,
    pub cabin_light_on: bool,
    pub doghouse_latched: [bool; 4],
    pub window_crank_l_turns: f32,
    pub window_crank_r_turns: f32,
    pub lights_spawned: bool,
}

impl Default for CabControlsState {
    fn default() -> Self {
        Self {
            ignition_pos: IgnitionPos::Off,
            key_hold_start: false,
            wiper_mode: WiperMode::Off,
            wiper_phase: 0.0,
            wiper_angle: 0.0,
            wiper_wait_s: 0.0,
            heater_fan_on: false,
            cabin_light_on: false,
            doghouse_latched: [true; 4],
            window_crank_l_turns: 0.0,
            window_crank_r_turns: 0.0,
            lights_spawned: false,
        }
    }
}

impl CabControlsState {
    pub fn all_doghouse_unlatched(&self) -> bool {
        self.doghouse_latched.iter().all(|&l| !l)
    }

    pub fn latched_count(&self) -> usize {
        self.doghouse_latched.iter().filter(|&&l| l).count()
    }
}

/// Interactive cab switches, key ignition, wipers, taillights, dome/dash lighting,
/// pedal kinematics, window cranks, and doghouse latch interlocks.
pub struct CabControlsPlugin;

impl Plugin for CabControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CabControlsState>().init_resource::<Harness>().add_systems(
            Update,
            (
                spawn_cab_and_rear_lights,
                spawn_rear_dome_light,
                sync_ignition_key_state.after(super::engine_sim::handle_driving_inputs),
                animate_cab_controls_and_wipers,
                slide_door_glass,
                animate_pedals,
                sync_cab_and_tail_lights,
            )
                .chain(),
        );
    }
}

/// A click on the body of a hinged panel opens or shuts it. `Err(n)`: `n` latches still hold it.
pub fn work_hinge(h: &mut HingePart, cab: &CabControlsState) -> Result<(), usize> {
    if h.kind == HingeKind::EngineDoghouse && !h.is_open && !cab.all_doghouse_unlatched() {
        return Err(cab.latched_count());
    }
    h.is_open = !h.is_open;
    Ok(())
}

/// Crank turns that take a door window from closed to fully down.
pub const WINDOW_CRANK_TURNS: f32 = 5.0;

/// `(glass, anchor at its lowest position, whether the left crank drives it)`. `_L` cranks sit on
/// the +X (driver) side, which is where `_FR` doors and panes are.
pub const DOOR_WINDOWS: [(&str, &str, bool); 2] = [
    ("Part_Door_Glass_FR", "Anchor_GlassDown_FR", true),
    ("Part_Door_Glass_FL", "Anchor_GlassDown_FL", false),
];

/// Translation of a door pane in its door after `turns` of its crank. `rest` is the closed pose of
/// the pane, `anchor` the `Anchor_GlassDown_*` empty in the pane's own space.
pub fn glass_translation(rest: &Transform, anchor: Vec3, turns: f32) -> Vec3 {
    let travel = rest.rotation * (rest.scale * anchor);
    rest.translation + travel * (turns / WINDOW_CRANK_TURNS).clamp(0.0, 1.0)
}

/// Called by `inventory.rs` when the player clicks/presses `E` on a `CabControl`.
pub fn trigger_cab_control(
    kind: CabControlKind,
    cab: &mut CabControlsState,
    sim: &mut EngineSimState,
    fluids: &mut VehicleFluids,
    hands: &mut HandsState,
    shift_held: bool,
) {
    match kind {
        CabControlKind::IgnitionKey => {
            if shift_held {
                cab.ignition_pos = IgnitionPos::Off;
                sim.ignition_on = false;
                sim.running = false;
                cab.key_hold_start = false;
                hands.notify(LocKey::CabKeyOff);
            } else {
                match cab.ignition_pos {
                    IgnitionPos::Off => {
                        cab.ignition_pos = IgnitionPos::Acc;
                        sim.ignition_on = true;
                        hands.notify(LocKey::CabKeyAcc);
                    }
                    // Held there only while the button is: `handle_driving_inputs` cranks.
                    IgnitionPos::Acc | IgnitionPos::Start => {
                        cab.key_hold_start = true;
                        sim.ignition_on = true;
                        hands.notify(if sim.running { LocKey::CabKeyAlreadyRunning } else { LocKey::CabKeyStart });
                    }
                }
            }
            hands.push_sfx(MechanicSfx::SwitchClick);
        }
        CabControlKind::HeadlightsSwitch => {
            sim.headlights_on = !sim.headlights_on;
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(if sim.headlights_on { LocKey::CabLightsOn } else { LocKey::CabLightsOff });
        }
        CabControlKind::WipersSwitch => {
            cab.wiper_mode = cab.wiper_mode.next();
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(LocKey::CabWipersSet.with(cab.wiper_mode.key()));
        }
        CabControlKind::HeaterFanSwitch => {
            cab.heater_fan_on = !cab.heater_fan_on;
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(if cab.heater_fan_on { LocKey::CabHeaterFanOn } else { LocKey::CabHeaterFanOff });
        }
        CabControlKind::CabinLightSwitch => {
            cab.cabin_light_on = !cab.cabin_light_on;
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(if cab.cabin_light_on { LocKey::CabDomeLightOn } else { LocKey::CabDomeLightOff });
        }
        CabControlKind::ChokeLever => {
            let delta = if shift_held { -0.25 } else { 0.25 };
            // All the way out, the next click pushes it home.
            sim.choke = if !shift_held && sim.choke >= 0.99 { 0.0 } else { (sim.choke + delta).clamp(0.0, 1.0) };
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(LocKey::CabChokeSet.with(format!("{:.0}", sim.choke * 100.0)));
        }
        CabControlKind::FuelTankSelector => {
            fluids.fuel_valve = fluids.fuel_valve.next();
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(LocKey::CabFuelValveSet.with(fluids.fuel_valve.key()));
        }
        CabControlKind::WindowCrankL => {
            cab.window_crank_l_turns = (cab.window_crank_l_turns + if shift_held { -0.5 } else { 0.5 }).clamp(0.0, WINDOW_CRANK_TURNS);
            hands.push_sfx(MechanicSfx::RatchetClick);
            hands.notify(LocKey::CabWindowDriverOpen.with(format!("{:.0}", cab.window_crank_l_turns / WINDOW_CRANK_TURNS * 100.0)));
        }
        CabControlKind::WindowCrankR => {
            cab.window_crank_r_turns = (cab.window_crank_r_turns + if shift_held { -0.5 } else { 0.5 }).clamp(0.0, WINDOW_CRANK_TURNS);
            hands.push_sfx(MechanicSfx::RatchetClick);
            hands.notify(LocKey::CabWindowPassengerOpen.with(format!("{:.0}", cab.window_crank_r_turns / WINDOW_CRANK_TURNS * 100.0)));
        }
        CabControlKind::DoghouseLatch(i) => {
            let idx = (i.saturating_sub(1) as usize).min(3);
            cab.doghouse_latched[idx] = !cab.doghouse_latched[idx];
            hands.push_sfx(MechanicSfx::SwitchClick);
            let rem = cab.latched_count();
            hands.notify(if cab.doghouse_latched[idx] {
                LocKey::CabLatchLatched.with(i).with(rem)
            } else if rem == 0 {
                LocKey::CabLatchCoverFree.with(i)
            } else {
                LocKey::CabLatchOpen.with(i).with(rem)
            });
        }
    }
}

fn spawn_cab_and_rear_lights(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut cab: ResMut<CabControlsState>,
    root_q: Query<Entity, With<BukhankaRoot>>,
) {
    if cab.lights_spawned {
        return;
    }
    let Some(root_ent) = registry.root.or_else(|| root_q.single().ok()) else {
        return;
    };
    cab.lights_spawned = true;

    // Interior ceiling dome light aligned under `Part_Elec_CabinLamp` (Blender (0, -0.45, 2.06) -> Bevy (0, 2.02, 0.45)).
    let dome = commands
        .spawn((
            Name::new("Cabin_Ceiling_PointLight"),
            CabinCeilingLight,
            dome_light(),
            Transform::from_xyz(0.0, 1.965, 0.45),
        ))
        .id();
    commands.entity(root_ent).add_child(dome);

    // Permanent, very soft interior bounce (warm daylight leaking through glass + dome spill).
    // Range is short so it never lights the outside of the body or the garage floor.
    let fill = commands
        .spawn((
            Name::new("Cabin_Interior_FillLight"),
            InteriorFillLight,
            PointLight {
                color: Color::srgb(1.0, 0.93, 0.82),
                intensity: 2_600.0,
                range: 2.4,
                radius: 0.35,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(0.15, 1.62, 0.95),
        ))
        .id();
    commands.entity(root_ent).add_child(fill);

    // Subtle warm Soviet green/amber dashboard gauge backlight over driver instruments.
    let dash_glow = commands
        .spawn((
            Name::new("Dash_Backlight_PointLight"),
            DashBacklightLight,
            PointLight {
                color: Color::srgb(0.62, 0.96, 0.68),
                intensity: 0.0,
                range: 1.0,
                radius: 0.06,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(0.60, 1.32, 1.66),
        ))
        .id();
    commands.entity(root_ent).add_child(dash_glow);

    // Two rear red taillight glow points mounted at the rear corners.
    for (nm, at) in ["Taillight_Point_Driver", "Taillight_Point_Passenger"]
        .into_iter()
        .zip(super::body_layout::TAIL_LAMPS)
    {
        let tl = commands
            .spawn((
                Name::new(nm),
                VehicleTaillightPoint,
                PointLight {
                    color: Color::srgb(1.0, 0.12, 0.06),
                    intensity: 0.0,
                    range: 4.5,
                    radius: 0.07,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(at),
            ))
            .id();
        commands.entity(root_ent).add_child(tl);
    }
}

/// Second dome light under the rear lamp, once the body with that lamp is loaded.
fn spawn_rear_dome_light(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    let Some(root) = registry.root else {
        return;
    };
    *done = true;
    // A body exported without the lamp gets no second light.
    let Some(&lamp) = registry.part_centers.get("Part_Elec_CabinLamp_Rear") else {
        return;
    };
    commands.spawn((
        Name::new("Cabin_Ceiling_PointLight_Rear"),
        CabinCeilingLight,
        dome_light(),
        Transform::from_translation(lamp - Vec3::Y * 0.06),
        ChildOf(root),
    ));
}

/// Both dome lamps, dark until `sync_cab_and_tail_lights` switches them.
fn dome_light() -> PointLight {
    PointLight {
        color: Color::srgb(1.0, 0.88, 0.65),
        intensity: 0.0,
        range: 6.0,
        radius: 0.08,
        shadow_maps_enabled: false,
        ..default()
    }
}

/// Moves each door pane down its door as its crank is wound. A pane that was pried out is left alone.
fn slide_door_glass(
    time: Res<Time>,
    cab: Res<CabControlsState>,
    registry: Res<BukhankaRegistry>,
    mut panes_q: Query<(&DetachablePart, &mut Transform)>,
) {
    let t = (time.delta_secs() * 12.0).min(1.0);
    for (glass, anchor, left) in DOOR_WINDOWS {
        let (Some(&pane), Some(anchor)) = (registry.parts_by_name.get(glass), registry.anchors_by_name.get(anchor)) else {
            continue;
        };
        let Ok((part, mut tf)) = panes_q.get_mut(pane) else {
            continue;
        };
        if !part.installed {
            continue;
        }
        let turns = if left { cab.window_crank_l_turns } else { cab.window_crank_r_turns };
        let target = glass_translation(&part.mount_local_tf, anchor.local, turns);
        if tf.translation.distance_squared(target) > 1e-10 {
            tf.translation = tf.translation.lerp(target, t);
        }
    }
}

/// The key stands where the ignition and the starter are.
pub fn sync_ignition_key_state(mut cab: ResMut<CabControlsState>, sim: Res<EngineSimState>) {
    let pos = if sim.starter_cranking {
        IgnitionPos::Start
    } else if sim.ignition_on {
        IgnitionPos::Acc
    } else {
        IgnitionPos::Off
    };
    if cab.ignition_pos != pos {
        cab.ignition_pos = pos;
    }
}

pub(crate) fn animate_cab_controls_and_wipers(
    time: Res<Time>,
    mut cab: ResMut<CabControlsState>,
    sim: Res<EngineSimState>,
    fluids: Res<VehicleFluids>,
    mut ctrl_q: Query<(&CabControl, &mut Transform, Option<&DetachablePart>)>,
    mut wiper_q: Query<(&AnimWiper, &mut Transform, Option<&DetachablePart>), Without<CabControl>>,
    // A cover lying loose is not held down by the latches left on the van.
    mut hinge_q: Query<(&mut HingePart, &Transform, Option<&DetachablePart>), (Without<CabControl>, Without<AnimWiper>)>,
) {
    let dt = time.delta_secs();
    let powered = sim.battery_volts > 9.0 && cab.ignition_pos != IgnitionPos::Off;

    // Enforce doghouse latch interlock cleanly: if any latch is still closed, keep cover latched down!
    if !cab.all_doghouse_unlatched() {
        for (mut h, _, part) in &mut hinge_q {
            if h.kind == HingeKind::EngineDoghouse && h.is_open && part.is_none_or(|p| p.installed) {
                h.is_open = false;
            }
        }
    }

    // Without power the motor stops where it is.
    if powered {
        cab.run_wipers(dt);
    }

    // The spindle axes are in vehicle space, so they go on the left of the rest rotation.
    for (w, mut tf, part) in &mut wiper_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        let (axis, sign) = (super::body_layout::wiper_axis(w.is_left), super::body_layout::wiper_sign(w.is_left));
        tf.rotation = Quat::from_axis_angle(axis, sign * cab.wiper_angle) * w.rest_rotation;
    }

    // Animate every interactive cab switch, key, choke, valve lever, window crank & latch clip!
    for (ctrl, mut tf, part) in &mut ctrl_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        let (target_pos, target_rot) = match ctrl.kind {
            CabControlKind::IgnitionKey => {
                let ang = match cab.ignition_pos {
                    IgnitionPos::Off => 0.0,
                    IgnitionPos::Acc => -0.78,
                    IgnitionPos::Start => -1.42,
                };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_z(ang))
            }
            CabControlKind::HeadlightsSwitch => {
                let pull = if sim.headlights_on { -0.024 } else { 0.0 };
                (ctrl.rest_pos + Vec3::new(0.0, 0.0, pull), ctrl.rest_rot)
            }
            CabControlKind::WipersSwitch => {
                let ang = match cab.wiper_mode {
                    WiperMode::Off => 0.32,
                    WiperMode::Intermittent => 0.11,
                    WiperMode::Slow => -0.11,
                    WiperMode::Fast => -0.34,
                };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_x(ang))
            }
            CabControlKind::HeaterFanSwitch => {
                let ang = if cab.heater_fan_on { -0.34 } else { 0.30 };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_x(ang))
            }
            CabControlKind::CabinLightSwitch => {
                let ang = if cab.cabin_light_on { -0.34 } else { 0.30 };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_x(ang))
            }
            CabControlKind::ChokeLever => {
                let pull = -sim.choke * 0.042;
                (ctrl.rest_pos + Vec3::new(0.0, 0.0, pull), ctrl.rest_rot)
            }
            CabControlKind::FuelTankSelector => {
                let ang = match fluids.fuel_valve {
                    super::fluids::FuelTankSelect::Left => 0.45,
                    super::fluids::FuelTankSelect::Off => 0.0,
                    super::fluids::FuelTankSelect::Right => -0.45,
                };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_y(ang))
            }
            CabControlKind::WindowCrankL => (
                ctrl.rest_pos,
                ctrl.rest_rot * Quat::from_rotation_x(cab.window_crank_l_turns * std::f32::consts::TAU),
            ),
            CabControlKind::WindowCrankR => (
                ctrl.rest_pos,
                ctrl.rest_rot * Quat::from_rotation_x(-cab.window_crank_r_turns * std::f32::consts::TAU),
            ),
            CabControlKind::DoghouseLatch(i) => {
                let idx = (i.saturating_sub(1) as usize).min(3);
                let unlatched = !cab.doghouse_latched[idx];
                let side_sign = if i <= 2 { -1.0 } else { 1.0 };
                let ang = if unlatched { side_sign * 1.15 } else { 0.0 };
                (ctrl.rest_pos, ctrl.rest_rot * Quat::from_rotation_z(ang))
            }
        };
        tf.translation = tf.translation.lerp(target_pos, (dt * 12.0).min(1.0));
        tf.rotation = tf.rotation.slerp(target_rot, (dt * 12.0).min(1.0));
    }
}

fn animate_pedals(
    time: Res<Time>,
    actions: Actions,
    sim: Res<EngineSimState>,
    // A pedal in the hand or on the floor is not moved by the driver's feet.
    mut pedals_q: Query<(&AnimPedal, &mut Transform, Option<&DetachablePart>)>,
) {
    let dt = time.delta_secs();
    let braking = if sim.driving_mode { actions.value(Action::Brake) } else { 0.0 };
    for (p, mut tf, part) in &mut pedals_q {
        if part.is_some_and(|p| !p.installed) {
            continue;
        }
        let press = match p.kind {
            PedalKind::Clutch => sim.clutch,
            PedalKind::Brake => braking,
            PedalKind::Gas => sim.throttle,
        };
        let target = p.rest_rotation * Quat::from_rotation_x(-press * 0.34);
        tf.rotation = tf.rotation.slerp(target, (dt * 16.0).min(1.0));
    }
}

fn sync_cab_and_tail_lights(
    cab: Res<CabControlsState>,
    sim: Res<EngineSimState>,
    harness: Res<Harness>,
    fitted: Option<Res<super::gearbox_sim::GearboxState>>,
    mut cabin_q: Query<(&mut PointLight, &Transform), (With<CabinCeilingLight>, Without<DashBacklightLight>, Without<VehicleTaillightPoint>)>,
    mut dash_q: Query<&mut PointLight, (With<DashBacklightLight>, Without<CabinCeilingLight>, Without<VehicleTaillightPoint>)>,
    mut tail_q: Query<(&mut PointLight, &Transform), (With<VehicleTaillightPoint>, Without<CabinCeilingLight>, Without<DashBacklightLight>)>,
    mut spots_q: Query<(&mut SpotLight, &Transform), With<VehicleHeadlightSpot>>,
) {
    let has_12v = sim.battery_volts > 9.2;
    let cabin_on = has_12v && cab.cabin_light_on && (cab.ignition_pos != IgnitionPos::Off || true);
    let lights_on = has_12v && sim.headlights_on;

    // A lamp taken off the van gives no light.
    let off = |part: &str| fitted.as_ref().is_some_and(|f| f.missing(part));
    for (mut l, at) in &mut cabin_q {
        let lamp = if at.translation.z > -0.5 { "Part_Elec_CabinLamp" } else { "Part_Elec_CabinLamp_Rear" };
        l.intensity = if cabin_on && !off(lamp) { 180_000.0 } else { 0.0 };
    }
    // Gauge cluster glows as soon as the key is turned to ACC/ON (dim) and goes full with headlights.
    let ignition_live = has_12v && cab.ignition_pos != IgnitionPos::Off;
    for mut l in &mut dash_q {
        l.intensity = if lights_on && ignition_live {
            1_400.0
        } else if ignition_live {
            300.0
        } else {
            0.0
        };
    }
    // A lamp burns when the wire of its own side reaches it: the headlight wire "L" runs to +X,
    // the tail lamp wire "L" to -X.
    let wired = |plug: &str| harness.made("Conn_FuseBox", plug);
    for (mut l, at) in &mut tail_q {
        let (plug, lamp) = if at.translation.x < 0.0 {
            ("Conn_Taillight_L", "Part_Body_Taillight_L")
        } else {
            ("Conn_Taillight_R", "Part_Body_Taillight_R")
        };
        l.intensity = if lights_on && wired(plug) && !off(lamp) { 55_000.0 } else { 0.0 };
    }
    // Keep SpotLight synced cleanly when battery voltage sags or ignition cuts out.
    for (mut s, at) in &mut spots_q {
        let (plug, side) = if at.translation.x > 0.0 { ("Conn_Headlight_L", "L") } else { ("Conn_Headlight_R", "R") };
        let dark = off(&format!("Part_Body_Headlight_{side}")) || off(&format!("Part_UMZ417_HeadlightBulb_{side}"));
        s.intensity = if lights_on && wired(plug) && !dark { 420_000.0 } else { 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_crank_turns_lower_the_glass_all_the_way() {
        let rest = Transform::from_xyz(0.1, 0.6, -0.4);
        let down = Vec3::new(0.02, -0.36, 0.0);
        assert_eq!(glass_translation(&rest, down, 0.0), rest.translation);
        assert!(glass_translation(&rest, down, 2.5).abs_diff_eq(rest.translation + down * 0.5, 1e-6));
        assert!(glass_translation(&rest, down, WINDOW_CRANK_TURNS).abs_diff_eq(rest.translation + down, 1e-6));
    }

    #[test]
    fn each_crank_stops_at_both_ends() {
        let mut cab = CabControlsState::default();
        let (mut sim, mut fluids, mut hands) = (EngineSimState::default(), VehicleFluids::default(), HandsState::default());
        let mut wind = |cab: &mut CabControlsState, n: usize, back: bool| {
            for _ in 0..n {
                trigger_cab_control(CabControlKind::WindowCrankL, cab, &mut sim, &mut fluids, &mut hands, back);
            }
        };
        wind(&mut cab, 1, false);
        assert_eq!((cab.window_crank_l_turns, cab.window_crank_r_turns), (0.5, 0.0));
        wind(&mut cab, 20, false);
        assert_eq!(cab.window_crank_l_turns, 5.0);
        wind(&mut cab, 20, true);
        assert_eq!(cab.window_crank_l_turns, 0.0);
    }

    /// The pane the driver's crank moves follows the crank, and a pried one stays where it is.
    #[test]
    fn the_driver_crank_moves_the_driver_pane() {
        use crate::bukhanka::assets::{VehicleAnchor, VehicleModule};
        use bevy::time::TimeUpdateStrategy;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(100)))
            .init_resource::<BukhankaRegistry>()
            .init_resource::<CabControlsState>()
            .add_systems(Update, slide_door_glass);
        let rest = Transform::from_xyz(0.0, 0.5, -0.4);
        let panes = DOOR_WINDOWS.map(|(glass, anchor, _)| {
            let part = DetachablePart {
                name: glass.to_owned(),
                module: VehicleModule::BodyBukhanka,
                installed: true,
                required_bolts: Vec::new(),
                mass_kg: 3.0,
                mount_parent: None,
                mount_local_tf: rest,
            };
            let ent = app.world_mut().spawn((part, rest)).id();
            let down = Vec3::new(0.0, -0.36, 0.0);
            let mut reg = app.world_mut().resource_mut::<BukhankaRegistry>();
            reg.parts_by_name.insert(glass.to_owned(), ent);
            reg.anchors_by_name.insert(anchor.to_owned(), VehicleAnchor { entity: ent, local: down, vehicle: down });
            ent
        });
        let [driver, passenger] = panes;
        app.world_mut().resource_mut::<CabControlsState>().window_crank_l_turns = 5.0;
        for _ in 0..30 {
            app.update();
        }
        let y = |app: &App, e: Entity| app.world().get::<Transform>(e).unwrap().translation.y;
        assert!((y(&app, driver) - 0.14).abs() < 1e-4, "{}", y(&app, driver));
        assert_eq!(y(&app, passenger), 0.5);
        app.world_mut().get_mut::<DetachablePart>(driver).unwrap().installed = false;
        app.world_mut().resource_mut::<CabControlsState>().window_crank_l_turns = 0.0;
        app.update();
        assert!((y(&app, driver) - 0.14).abs() < 1e-4, "a loose pane followed the crank");
    }
}

#[cfg(test)]
mod wiper_tests {
    use super::*;
    use super::super::body_layout::WIPER_SWEEP;

    const DT: f32 = 1.0 / 60.0;

    /// Runs `seconds` and returns when each stroke left the park, and the widest angle.
    fn run(cab: &mut CabControlsState, seconds: f32) -> (Vec<f32>, f32) {
        let (mut starts, mut widest) = (Vec::new(), 0.0_f32);
        for tick in 0..(seconds / DT) as u32 {
            let was = cab.wiper_angle;
            cab.run_wipers(DT);
            // Nothing jumps: the fastest the blade goes is about 0.1 rad a tick.
            assert!((cab.wiper_angle - was).abs() < 0.11, "{was} to {}", cab.wiper_angle);
            if was < 0.01 && cab.wiper_angle >= 0.01 {
                starts.push(tick as f32 * DT);
            }
            widest = widest.max(cab.wiper_angle);
        }
        (starts, widest)
    }

    #[test]
    fn slow_and_fast_wipe_forty_five_and_sixty_five_times_a_minute() {
        for (mode, want) in [(WiperMode::Slow, 45), (WiperMode::Fast, 65)] {
            let mut cab = CabControlsState { wiper_mode: mode, ..default() };
            let (mut peaks, mut was, mut rising) = (0, 0.0, true);
            for _ in 0..3600 {
                cab.run_wipers(DT);
                if rising && cab.wiper_angle < was {
                    peaks += 1;
                }
                (rising, was) = (cab.wiper_angle >= was, cab.wiper_angle);
                assert!(was <= WIPER_SWEEP + 1e-5, "{was}");
            }
            assert!((peaks - want as i32).abs() <= 1, "{mode:?}: {peaks}");
        }
    }

    #[test]
    fn intermittent_wipes_once_every_four_seconds_and_rests_parked() {
        let mut cab = CabControlsState { wiper_mode: WiperMode::Intermittent, ..default() };
        let (starts, widest) = run(&mut cab, 13.0);
        assert_eq!(starts.len(), 4, "{starts:?}");
        assert!(starts.windows(2).all(|w| (w[1] - w[0] - 4.0).abs() < 0.05), "{starts:?}");
        assert!(widest > WIPER_SWEEP - 0.01, "{widest}");
        run(&mut cab, 2.0);
        assert!(cab.wiper_angle < 0.01 && cab.wiper_phase == 0.0, "{}", cab.wiper_angle);
    }

    #[test]
    fn switching_off_mid_stroke_finishes_it_and_parks() {
        let mut cab = CabControlsState { wiper_mode: WiperMode::Slow, ..default() };
        run(&mut cab, 0.5);
        assert!(cab.wiper_angle > 0.3, "{}", cab.wiper_angle);
        cab.wiper_mode = WiperMode::Off;
        let (starts, _) = run(&mut cab, 3.0);
        assert!(starts.is_empty() && cab.wiper_phase == 0.0 && cab.wiper_angle < 0.01);
    }
}

#[cfg(test)]
mod hinge_tests {
    use super::*;

    fn panel(kind: HingeKind) -> HingePart {
        HingePart {
            kind,
            progress: 0.0,
            is_open: false,
            axis: Vec3::X,
            open_angle_rad: 1.0,
            closed_rotation: Quat::IDENTITY,
        }
    }

    #[test]
    fn a_click_shuts_what_it_opened_and_latches_hold_the_cover() {
        let mut cab = CabControlsState { doghouse_latched: [true; 4], ..default() };
        let mut cover = panel(HingeKind::EngineDoghouse);
        assert_eq!(work_hinge(&mut cover, &cab), Err(4));
        assert!(!cover.is_open);
        cab.doghouse_latched = [false; 4];
        for kind in [HingeKind::EngineDoghouse, HingeKind::DoorFL, HingeKind::GloveboxLid] {
            let mut h = panel(kind);
            assert_eq!(work_hinge(&mut h, &cab), Ok(()));
            assert!(h.is_open);
            assert_eq!(work_hinge(&mut h, &cab), Ok(()));
            assert!(!h.is_open);
        }
    }
}
