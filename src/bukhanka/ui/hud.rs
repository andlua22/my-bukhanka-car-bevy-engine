//! What is on the screen while the game is played. One system gathers what there is to show into
//! [`HudModel`] once a frame; the widgets read that and nothing else.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui::{UiScale, UiSystems};
use bevy::window::PrimaryWindow;

use super::icons::ToolIcons;
use super::main_menu::SaveSlot;
use super::theme::{
    ALERT, AMBER, BORDER, DrawTexts, Fonts, GAP, MUTED, RADIUS, SAGE, TEXT, Tr, bold, panel, text, text_in,
};
use crate::bukhanka::assets::BukhankaRegistry;
use crate::bukhanka::cab_controls::{CabControlsState, WiperMode};
use crate::bukhanka::climate::FROST_WARNING;
use crate::bukhanka::drivetrain::{DrivetrainState, REDLINE_RPM};
use crate::bukhanka::engine_heat::MIN_PRESSURE_BAR;
use crate::bukhanka::engine_sim::EngineSimState;
use crate::bukhanka::fluids::{FuelTankSelect, VehicleFluids};
use crate::bukhanka::hands::{CarryClass, TWO_HANDS_KG, carry};
use crate::bukhanka::i18n::{Arg, LocKey, Msg};
use crate::bukhanka::inventory::{
    HandsState, InteractKind, InteractionTarget, PhysicalItem, StorageContainer, ToolReq, item_name,
};
use crate::bukhanka::orders::{OrdersState, order_status_line};
use crate::bukhanka::player::FirstPersonPlayer;
use crate::bukhanka::save::goes_unsaved;
use crate::bukhanka::save::io::SaveWriter;
use crate::bukhanka::state::PlayState;
use crate::bukhanka::tire_physics::VehicleTiresState;

/// Past this the load is told in amber.
const HEAVY_KG: f32 = 30.0;
/// The compass shows this far to either side of where the player looks.
const TAPE_HALF_DEG: f32 = 90.0;
/// Nearer the ends than this a letter or a mark would be cut in two.
const TAPE_MARGIN_DEG: f32 = 7.0;
const CLUSTER_PX: f32 = 350.0;
const GARAGE: Vec2 = Vec2::ZERO;
const HILL: Vec2 = Vec2::new(0.0, 44.0);

/// Everything the HUD says, rounded to what it shows, so that it changes only when the screen does.
#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct HudModel {
    pub aim: Aim,
    /// What the crosshair is on, without the entity.
    pub card: Option<InteractionTarget>,
    pub toast: Option<Msg>,
    pub compass: Compass,
    /// Only at the wheel.
    pub cluster: Option<Cluster>,
    pub load: Load,
    /// Ice on the windscreen as seen from the seat, per cent.
    pub frost: u8,
    /// No save will be made of this game.
    pub unsaved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aim {
    #[default]
    Nothing,
    Thing,
    /// What the hands hold cannot go there.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compass {
    /// Degrees: 0 is north (−Z), 90 east (+X).
    pub heading: u16,
    /// The order's drop point, the van and the garage.
    pub marks: [Option<Mark>; 3],
    pub order: Msg,
    pub money: i32,
    pub hill_m: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// Degrees right of the heading, −180 to 180.
    pub off_deg: i16,
    pub metres: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cluster {
    pub gear: i8,
    pub kmh: u32,
    pub rpm: u32,
    pub mode: LocKey,
    pub surface: LocKey,
    pub outside_c: i32,
    pub cabin_c: i32,
    /// Litres in the tank on the van's left and on its right.
    pub tanks: [u32; 2],
    pub tank_max: u32,
    /// Which of the two feeds the engine.
    pub open: Option<usize>,
    /// Handbrake, lights, wipers, oil, temperature, charge.
    pub lamps: [bool; 6],
    /// What to do next, or what is wrong.
    pub advice: Msg,
    pub warning: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Load {
    /// Hands and backpack together, tenths of a kilogram.
    pub carried: u32,
    pub hands: [Option<Msg>; 2],
    /// Kilograms and litres in the worn backpack, in tenths, and what it takes.
    pub pack: Option<[u32; 4]>,
    pub holding: bool,
}

/// Degrees clockwise from north (−Z) through east (+X) from `from` to the ground point `to`.
pub fn bearing(from: Vec3, to: Vec2) -> f32 {
    (to.x - from.x).atan2(from.z - to.y).to_degrees().rem_euclid(360.0)
}

/// How far right of `heading` a bearing is, −180 to 180.
pub fn right_of(heading: f32, bearing: f32) -> f32 {
    (bearing - heading + 180.0).rem_euclid(360.0) - 180.0
}

/// The one thing the driver most needs to hear, and whether it is something wrong.
fn advice(sim: &EngineSimState, drive: &DrivetrainState, wipers: bool, punctured: bool) -> (Msg, bool) {
    // The commonest reasons for a van that will not move come first: dead engine, handbrake, neutral.
    if !sim.running {
        return match &sim.missing_reason {
            Some(reason) => (reason.clone(), true),
            None if sim.starter_cranking => (LocKey::HudCranking.into(), false),
            None => (LocKey::HudIgnitionHint.into(), false),
        };
    }
    if sim.handbrake {
        return (LocKey::HudHandbrake.into(), true);
    }
    // Frozen glass is a danger before anything else, even in neutral.
    if sim.windshield_frost > FROST_WARNING {
        let frost = format!("{:.0}", sim.windshield_frost * 100.0);
        return (LocKey::HudFrozen.with(frost), true);
    }
    if sim.gear == 0 {
        let gear = |gear: i8| match gear {
            -1 => LocKey::HudGearReverse,
            1 => LocKey::HudGearFirst,
            2 => LocKey::HudGearSecond,
            3 => LocKey::HudGearThird,
            _ => LocKey::HudGearFourth,
        };
        let (below, above) = sim.lever_gap;
        return (LocKey::HudNeutral.with(gear(above)).with(gear(below)), false);
    }
    // Otherwise "the engine revs but the van crawls" looks like broken physics.
    if sim.clutch > 0.5 {
        return (LocKey::HudClutchHeld.into(), false);
    }
    if drive.engaged && drive.clutch_slip.abs() > 25.0 && sim.throttle > 0.15 {
        let rpm = format!("{:.0}", drive.clutch_slip.abs() * 9.5493);
        return (LocKey::HudClutchSlip.with(rpm), true);
    }
    let tags: Vec<Arg> = [
        (sim.headlights_on, LocKey::HudTagLights),
        (wipers, LocKey::HudTagWipers),
        (punctured, LocKey::HudTagFlat),
        (sim.overheating, LocKey::HudTagOverheat),
        (sim.oil_knocking, LocKey::HudTagLowOil),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, key)| key.into())
    .collect();
    let warning = punctured || sim.overheating || sim.oil_knocking;
    let msg = if tags.is_empty() { LocKey::HudKeys.into() } else { LocKey::HudKeysTagged.with(Arg::List(tags)) };
    (msg, warning)
}

fn cluster(sim: &EngineSimState, drive: &DrivetrainState, fluids: &VehicleFluids, wipers: bool, punctured: bool) -> Cluster {
    let (advice, warning) = advice(sim, drive, wipers, punctured);
    let on = sim.ignition_on;
    Cluster {
        gear: sim.gear,
        kmh: (sim.veh_speed.abs() * 3.6).round() as u32,
        rpm: (sim.rpm / 50.0).round() as u32 * 50,
        mode: sim.drive_mode.key(),
        surface: sim.surface.key(),
        outside_c: sim.ambient_temp_c.round() as i32,
        cabin_c: sim.cabin_temp_c.round() as i32,
        // The tank named left stands at −X, which is the van's right.
        tanks: [fluids.fuel_right_liters.round() as u32, fluids.fuel_left_liters.round() as u32],
        tank_max: fluids.fuel_tank_max.round() as u32,
        open: match fluids.fuel_valve {
            FuelTankSelect::Right => Some(0),
            FuelTankSelect::Left => Some(1),
            FuelTankSelect::Off => None,
        },
        lamps: [
            sim.handbrake,
            sim.headlights_on,
            wipers,
            on && (!sim.running || sim.oil_knocking || sim.oil_pressure_bar < MIN_PRESSURE_BAR),
            on && sim.overheating,
            on && !(sim.running && sim.charging),
        ],
        advice,
        warning,
    }
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    target: Res<'w, InteractionTarget>,
    hands: Res<'w, HandsState>,
    sim: Res<'w, EngineSimState>,
    drive: Res<'w, DrivetrainState>,
    cab: Res<'w, CabControlsState>,
    tires: Res<'w, VehicleTiresState>,
    fluids: Res<'w, VehicleFluids>,
    orders: Res<'w, OrdersState>,
    player: Query<'w, 's, (&'static FirstPersonPlayer, &'static GlobalTransform)>,
    items: Query<'w, 's, &'static PhysicalItem>,
    stores: Query<'w, 's, &'static StorageContainer>,
    slot: Option<Res<'w, SaveSlot>>,
    writer: Option<Res<'w, SaveWriter>>,
    registry: Option<Res<'w, BukhankaRegistry>>,
}

impl Game<'_, '_> {
    fn model(&self) -> HudModel {
        let target = &*self.target;
        let aimed = target.kind != InteractKind::None;
        let hands = &*self.hands;
        let sim = &*self.sim;
        HudModel {
            aim: match (aimed, target.valid) {
                (false, _) => Aim::Nothing,
                (true, true) => Aim::Thing,
                (true, false) => Aim::Refused,
            },
            card: aimed.then(|| InteractionTarget {
                entity: None,
                condition: target.condition.map(|c| (c * 100.0).round() / 100.0),
                pressure_bar: target.pressure_bar.map(|bar| (bar * 10.0).round() / 10.0),
                ..target.clone()
            }),
            toast: hands.toast.clone().filter(|_| hands.toast_timer > 0.0),
            compass: self.compass(),
            cluster: sim.driving_mode.then(|| {
                let wipers = self.cab.wiper_mode != WiperMode::Off;
                cluster(sim, &self.drive, &self.fluids, wipers, self.tires.any_punctured())
            }),
            load: self.load(),
            unsaved: self
                .slot
                .as_deref()
                .zip(self.writer.as_deref())
                .is_some_and(|(slot, writer)| goes_unsaved(slot, writer, self.registry.as_deref())),
            frost: if sim.driving_mode { (sim.windshield_frost.clamp(0.0, 1.0) * 100.0).round() as u8 } else { 0 },
        }
    }

    fn compass(&self) -> Compass {
        let Ok((player, body)) = self.player.single() else { return Compass::default() };
        let at = body.translation();
        let heading = (-player.yaw).to_degrees().rem_euclid(360.0).round() % 360.0;
        let mark = |to: Vec2| Mark {
            off_deg: right_of(heading, bearing(at, to)).round() as i16,
            metres: at.xz().distance(to).round() as u32,
        };
        let van = self.sim.veh_pos.xz();
        // The mark's distance is from the player, the order's from the van: the line says whose.
        let mut order = order_status_line(&self.orders, self.sim.veh_pos);
        if order.key == LocKey::OrderStatus {
            order.key = LocKey::OrderStatusHud;
        }
        Compass {
            heading: heading as u16,
            marks: [
                self.orders.active.as_ref().map(|order| mark(order.drop_xz)),
                // At the wheel the van is where one is.
                (!self.sim.driving_mode).then(|| mark(van)),
                Some(mark(GARAGE)),
            ],
            order,
            money: self.orders.money_uah,
            hill_m: at.xz().distance(HILL).round() as u32,
        }
    }

    fn load(&self) -> Load {
        let hands = &*self.hands;
        let tenths = |kg: f32| (kg * 10.0).round() as u32;
        let held = |e: Option<Entity>| {
            let item = self.items.get(e?).ok()?;
            let kg = format!("{:.1}", item.weight_kg);
            Some((LocKey::HudHeld.with(item_name(&item.label)).with(kg), item.weight_kg))
        };
        let (main, off) = (held(hands.main_hand), held(hands.off_hand));
        let dragged = held(hands.dragging);
        let holding = main.is_some() || off.is_some() || dragged.is_some();
        let side = |key: LocKey, what: Option<(Msg, f32)>| {
            key.with(what.map_or_else(|| Arg::from(LocKey::HudHandEmpty), |(msg, _)| msg.into()))
        };
        let lines = if let Some((msg, _)) = dragged {
            [Some(LocKey::HudDragging.with(msg)), None]
        } else if let Some((msg, kg)) = main.clone()
            && carry(kg) != CarryClass::OneHand
        {
            [Some(LocKey::HudBothHands.with(msg)), None]
        } else {
            [Some(side(LocKey::HudRightHand, main)), Some(side(LocKey::HudLeftHand, off))]
        };
        Load {
            carried: tenths(hands.carried_weight_kg),
            hands: lines,
            pack: hands.worn_backpack.and_then(|bag| self.stores.get(bag).ok()).map(|bag| {
                [
                    tenths(bag.current_kg(&self.items)),
                    bag.max_kg.round() as u32,
                    tenths(bag.current_volume(&self.items)),
                    bag.max_volume_l.round() as u32,
                ]
            }),
            holding,
        }
    }
}

fn fill_model(game: Game, mut model: ResMut<HudModel>) {
    model.set_if_neq(game.model());
}

/// A text of the HUD, by what it says.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
enum Word {
    Toast,
    Unsaved,
    Heading,
    Order,
    Money,
    Mark(usize),
    Carry,
    Hand(usize),
    Pack,
    Hint,
    Gear,
    Speed,
    Mode,
    Rpm,
    Tank(usize),
    Climate,
    Advice,
}

impl HudModel {
    /// What a text says and in what colour; `None` where there is nothing to say.
    fn says(&self, word: Word) -> Option<(Msg, Color)> {
        let plain = |text: String| LocKey::Plain.with(text);
        let tenth = |n: u32| format!("{:.1}", n as f32 / 10.0);
        let compass = &self.compass;
        let drive = || self.cluster.as_ref();
        Some(match word {
            Word::Toast => (self.toast.clone()?, AMBER),
            Word::Unsaved => (self.unsaved.then(|| LocKey::HudNotSaved.into())?, ALERT),
            Word::Heading => {
                const SECTORS: [LocKey; 8] = [
                    LocKey::HudNorth,
                    LocKey::HudNorthEast,
                    LocKey::HudEast,
                    LocKey::HudSouthEast,
                    LocKey::HudSouth,
                    LocKey::HudSouthWest,
                    LocKey::HudWest,
                    LocKey::HudNorthWest,
                ];
                let sector = SECTORS[usize::from((compass.heading + 22) / 45 % 8)];
                (LocKey::HudHeading.with(format!("{:03}", compass.heading)).with(sector), AMBER)
            }
            Word::Order => (compass.order.clone(), TEXT),
            Word::Money => (LocKey::HudMoneyHill.with(compass.money).with(compass.hill_m), MUTED),
            Word::Mark(i) => {
                let key = [LocKey::HudMarkOrder, LocKey::HudMarkVan, LocKey::HudMarkGarage][i];
                (key.with(compass.marks[i]?.metres), TEXT)
            }
            Word::Carry => {
                let color = if self.load.carried as f32 > HEAVY_KG * 10.0 { AMBER } else { TEXT };
                (LocKey::HudCarry.with(tenth(self.load.carried)).with(format!("{TWO_HANDS_KG:.0}")), color)
            }
            Word::Hand(i) => (self.load.hands[i].clone()?, TEXT),
            Word::Pack => {
                let [kg, max_kg, litres, max_l] = self.load.pack?;
                (LocKey::HudBackpack.with(tenth(kg)).with(max_kg).with(tenth(litres)).with(max_l), MUTED)
            }
            Word::Hint => {
                let key = if self.load.holding { LocKey::HudKeyDrop } else { LocKey::HudKeyMenu };
                (key.into(), MUTED)
            }
            Word::Gear => {
                let gear = match drive()?.gear {
                    -1 => "R".to_owned(),
                    0 => "N".to_owned(),
                    n => n.to_string(),
                };
                (plain(gear), AMBER)
            }
            Word::Speed => (LocKey::HudSpeed.with(drive()?.kmh), TEXT),
            Word::Mode => (drive()?.mode.into(), AMBER),
            Word::Rpm => (LocKey::HudRpm.with(drive()?.rpm), MUTED),
            Word::Tank(i) => {
                let c = drive()?;
                let key = [LocKey::HudTankLeft, LocKey::HudTankRight][i];
                (key.with(c.tanks[i]), if c.open == Some(i) { AMBER } else { MUTED })
            }
            Word::Climate => {
                let c = drive()?;
                (LocKey::HudClimate.with(c.surface).with(c.outside_c).with(c.cabin_c), MUTED)
            }
            Word::Advice => {
                let c = drive()?;
                (c.advice.clone(), if c.warning { AMBER } else { TEXT })
            }
        })
    }
}

fn write_words(model: Res<HudModel>, mut words: Query<(&Word, &mut Tr, &mut TextColor, &mut Node)>) {
    for (word, mut tr, mut color, mut node) in &mut words {
        let said = model.says(*word);
        show(&mut node, said.is_some());
        if let Some((msg, tint)) = said {
            tr.set_if_neq(Tr(msg));
            color.set_if_neq(TextColor(tint));
        }
    }
}

fn show(node: &mut Mut<Node>, on: bool) {
    let want = if on { Display::Flex } else { Display::None };
    if node.display != want {
        node.display = want;
    }
}

/// A box that is there only while it has something to hold.
#[derive(Component, Debug, Clone, Copy)]
enum Boxed {
    Toast,
    Unsaved,
    Cluster,
    Pack,
    /// A mark's line in the legend under the compass.
    Legend(usize),
}

fn show_boxes(model: Res<HudModel>, mut boxes: Query<(&Boxed, &mut Node)>) {
    for (which, mut node) in &mut boxes {
        let on = match *which {
            Boxed::Toast => model.toast.is_some(),
            Boxed::Unsaved => model.unsaved,
            Boxed::Cluster => model.cluster.is_some(),
            Boxed::Pack => model.load.pack.is_some(),
            Boxed::Legend(i) => model.compass.marks[i].is_some(),
        };
        show(&mut node, on);
    }
}

/// The filled part of a bar.
#[derive(Component, Debug, Clone, Copy)]
enum Bar {
    Rpm,
    Tank(usize),
    Carry,
    PackKg,
    PackLitres,
}

fn fill_bars(model: Res<HudModel>, mut bars: Query<(&Bar, &mut Node, &mut BackgroundColor)>) {
    let share = |part: u32, of: u32| part as f32 / of.max(1) as f32;
    for (bar, mut node, mut fill) in &mut bars {
        let cluster = model.cluster.as_ref();
        let pack = model.load.pack;
        let (full, color) = match *bar {
            Bar::Rpm => {
                let full = cluster.map_or(0.0, |c| c.rpm as f32 / REDLINE_RPM);
                (full, if full > 0.9 { ALERT } else { AMBER })
            }
            Bar::Tank(i) => (cluster.map_or(0.0, |c| share(c.tanks[i], c.tank_max)), SAGE),
            Bar::Carry => {
                let kg = model.load.carried as f32 / 10.0;
                (kg / TWO_HANDS_KG, if kg > HEAVY_KG { AMBER } else { SAGE })
            }
            Bar::PackKg => (pack.map_or(0.0, |[kg, max, ..]| share(kg, max * 10)), SAGE),
            Bar::PackLitres => (pack.map_or(0.0, |[.., litres, max]| share(litres, max * 10)), MUTED),
        };
        let width = percent(full.clamp(0.0, 1.0) * 100.0);
        if node.width != width {
            node.width = width;
        }
        fill.set_if_neq(BackgroundColor(color));
    }
}

/// A warning lamp of the cluster.
#[derive(Component, Debug, Clone, Copy)]
struct Lamp(usize);

fn light_lamps(
    model: Res<HudModel>,
    mut lamps: Query<(&Lamp, &mut BackgroundColor, &mut BorderColor, &Children)>,
    mut words: Query<&mut TextColor, Without<Word>>,
) {
    for (lamp, mut fill, mut border, children) in &mut lamps {
        let lit = model.cluster.as_ref().is_some_and(|c| c.lamps[lamp.0]);
        // Lights and wipers are only on; the rest are warnings.
        let color = if matches!(lamp.0, 1 | 2) { SAGE } else { ALERT };
        fill.set_if_neq(BackgroundColor(if lit { color } else { Color::NONE }));
        border.set_if_neq(BorderColor::all(if lit { color } else { BORDER }));
        let mut on_it = words.iter_many_mut(children);
        while let Some(Ok(mut text)) = on_it.fetch_next() {
            text.set_if_neq(TextColor(if lit { TEXT } else { MUTED }));
        }
    }
}

/// Something that slides along the compass tape.
#[derive(Component, Debug, Clone, Copy)]
enum OnTape {
    /// Degrees from north.
    Bearing(u16),
    Mark(usize),
}

fn slide_tape(model: Res<HudModel>, mut things: Query<(&OnTape, &mut Node)>) {
    let heading = f32::from(model.compass.heading);
    for (thing, mut node) in &mut things {
        let off = match *thing {
            OnTape::Bearing(deg) => {
                Some(right_of(heading, f32::from(deg))).filter(|off| off.abs() <= TAPE_HALF_DEG - TAPE_MARGIN_DEG)
            }
            // One that is behind waits at the end of the tape on its side.
            OnTape::Mark(i) => model.compass.marks[i].map(|m| {
                let end = TAPE_HALF_DEG - TAPE_MARGIN_DEG;
                f32::from(m.off_deg).clamp(-end, end)
            }),
        };
        show(&mut node, off.is_some());
        if let Some(off) = off {
            let left = percent(50.0 + off / TAPE_HALF_DEG * 50.0);
            if node.left != left {
                node.left = left;
            }
        }
    }
}

#[derive(Component)]
struct ReticleRing;

#[derive(Component)]
struct ReticleDot;

fn draw_reticle(
    model: Res<HudModel>,
    mut ring: Query<&mut BorderColor, With<ReticleRing>>,
    mut dot: Query<&mut BackgroundColor, With<ReticleDot>>,
) {
    let (around, middle) = match model.aim {
        Aim::Nothing => (Color::NONE, TEXT.with_alpha(0.75)),
        Aim::Thing => (AMBER, TEXT),
        Aim::Refused => (ALERT, ALERT),
    };
    for mut border in &mut ring {
        border.set_if_neq(BorderColor::all(around));
    }
    for mut fill in &mut dot {
        fill.set_if_neq(BackgroundColor(middle));
    }
}

/// Where the hover card goes, and what it was last built from.
#[derive(Component, Default)]
struct CardSlot(Option<InteractionTarget>);

fn draw_card(
    mut commands: Commands,
    model: Res<HudModel>,
    fonts: Res<Fonts>,
    icons: Res<ToolIcons>,
    mut slots: Query<(Entity, &mut CardSlot, &mut Node)>,
) {
    for (slot, mut drawn, mut node) in &mut slots {
        // At the wheel the card stays clear of the instruments, however narrow the window.
        let clear = if model.cluster.is_some() { px(CLUSTER_PX + 24.0) } else { px(0) };
        let padding = UiRect::horizontal(clear);
        if node.padding != padding {
            node.padding = padding;
        }
        if drawn.0 == model.card {
            continue;
        }
        drawn.0.clone_from(&model.card);
        let mut slot = commands.entity(slot);
        slot.despawn_related::<Children>();
        if let Some(card) = &model.card {
            slot.with_children(|root| spawn_card(root, &fonts, &icons, card));
        }
    }
}

/// The name of a tool as the card's chip says it.
fn tool_name(tool: ToolReq) -> Msg {
    let node = match tool {
        ToolReq::Wrench(mm) => return LocKey::HudMillimetres.with(mm),
        ToolReq::LugWrench => "Tool_LugWrench_Cross",
        ToolReq::Screwdriver => "Tool_Screwdriver_Flat",
        ToolReq::OilFilterWrench => "Tool_OilFilterWrench",
        ToolReq::SparkPlugWrench => "Tool_SparkPlugWrench",
        ToolReq::FootPump => "Item_FootPump",
        ToolReq::Rag => "Item_Rag",
    };
    LocKey::Plain.with(Arg::name(node))
}

fn row(gap: f32) -> (Node, Pickable) {
    (Node { align_items: AlignItems::Center, column_gap: px(gap), ..default() }, Pickable::IGNORE)
}

fn column(gap: f32) -> (Node, Pickable) {
    (Node { flex_direction: FlexDirection::Column, row_gap: px(gap), ..default() }, Pickable::IGNORE)
}

/// A bar's trough with its filled part.
fn trough(width: Val, height: f32, fill: impl Bundle) -> impl Bundle {
    (
        Node { width, height: px(height), flex_shrink: 0.0, ..default() },
        BackgroundColor(BORDER),
        Pickable::IGNORE,
        children![(Node { width: percent(0), height: percent(100), ..default() }, fill, Pickable::IGNORE)],
    )
}

fn spawn_card(root: &mut ChildSpawnerCommands, fonts: &Fonts, icons: &ToolIcons, card: &InteractionTarget) {
    let edge = if card.valid { BORDER } else { ALERT };
    let frame = panel(Node {
        min_width: px(260),
        max_width: px(440),
        padding: UiRect::axes(px(14), px(10)),
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        ..default()
    });
    let mut frame = root.spawn(frame);
    frame.insert(BorderColor::all(edge));
    frame.with_children(|panel| {
        panel
            .spawn((
                // A long tool goes under a long title rather than squeeze it.
                Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(16),
                    row_gap: px(4),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|head| {
                head.spawn(bold(fonts, card.title.clone(), 15.0, TEXT));
                if let Some(tool) = card.tool {
                    head.spawn((
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: px(6),
                            padding: UiRect::axes(px(6), px(2)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(RADIUS)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BorderColor::all(AMBER),
                        Pickable::IGNORE,
                        children![
                            (
                                ImageNode::new(icons.of(tool)).with_color(AMBER),
                                Node { width: px(22), height: px(22), ..default() },
                                Pickable::IGNORE,
                            ),
                            text_in(&fonts.mono, tool_name(tool), 11.0, AMBER),
                        ],
                    ));
                }
            });
        if let Some(condition) = card.condition {
            let color = match condition {
                c if c < 0.3 => ALERT,
                c if c < 0.6 => AMBER,
                _ => SAGE,
            };
            panel.spawn(row(GAP)).with_children(|line| {
                line.spawn(text(fonts, LocKey::HudCondition, 12.0, MUTED));
                line.spawn((
                    Node { flex_grow: 1.0, height: px(6), ..default() },
                    BackgroundColor(BORDER),
                    Pickable::IGNORE,
                    children![(
                        Node { width: percent(condition * 100.0), height: percent(100), ..default() },
                        BackgroundColor(color),
                        Pickable::IGNORE,
                    )],
                ));
                let pct = LocKey::HudPercent.with(format!("{:.0}", condition * 100.0));
                line.spawn(text_in(&fonts.mono, pct, 12.0, TEXT));
            });
        }
        if card.bolts.is_some() || card.pressure_bar.is_some() {
            panel.spawn(row(16.0)).with_children(|line| {
                if let Some((tight, all)) = card.bolts {
                    line.spawn(text_in(&fonts.mono, LocKey::HudBolts.with(tight).with(all), 12.0, TEXT));
                }
                if let Some(bar) = card.pressure_bar {
                    line.spawn(text_in(&fonts.mono, LocKey::HudPressure.with(format!("{bar:.1}")), 12.0, TEXT));
                }
            });
        }
        if card.leak {
            panel.spawn(bold(fonts, LocKey::HudLeak, 13.0, ALERT));
        }
        for line in &card.info {
            panel.spawn(text(fonts, line.clone(), 12.0, if card.valid { MUTED } else { TEXT }));
        }
        if !card.actions.is_empty() {
            panel.spawn((
                Node { height: px(1), margin: UiRect::vertical(px(2)), ..default() },
                BackgroundColor(BORDER),
                Pickable::IGNORE,
            ));
            for action in card.actions.iter().take(3) {
                panel.spawn(text(fonts, action.clone(), 12.5, TEXT));
            }
        }
    });
}

#[derive(Component)]
struct FrostVeil;

#[derive(Component)]
struct FrostEdge;

/// Ice on the windscreen reads as a cold veil with a frosted rim.
fn draw_frost(
    model: Res<HudModel>,
    mut veil: Query<&mut BackgroundColor, With<FrostVeil>>,
    mut edge: Query<&mut BorderColor, With<FrostEdge>>,
) {
    let f = f32::from(model.frost) / 100.0;
    for mut fill in &mut veil {
        fill.set_if_neq(BackgroundColor(Color::srgba(0.88, 0.93, 0.98, f * 0.30)));
    }
    for mut border in &mut edge {
        border.set_if_neq(BorderColor::all(Color::srgba(0.95, 0.98, 1.0, f * 0.95)));
    }
}

/// A root of the HUD: there only while the game runs, and never in the pointer's way.
fn root(name: &'static str, node: Node) -> impl Bundle {
    (Name::new(name), DespawnOnExit(PlayState::Running), node, GlobalZIndex(0), Pickable::IGNORE)
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>, mut model: ResMut<HudModel>) {
    // The new widgets are empty: have them written even if nothing has changed meanwhile.
    model.set_changed();
    spawn_frost(&mut commands);
    spawn_reticle(&mut commands);
    spawn_top(&mut commands, &fonts);
    commands.spawn((
        root("Hud_Card", Node {
            position_type: PositionType::Absolute,
            bottom: px(20),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        }),
        CardSlot::default(),
    ));
    spawn_load(&mut commands, &fonts);
    spawn_cluster(&mut commands, &fonts);
}

fn spawn_frost(commands: &mut Commands) {
    let full = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    commands.spawn((
        Name::new("Hud_Frost"),
        DespawnOnExit(PlayState::Running),
        full.clone(),
        // The ice is on the glass: the instruments are this side of it.
        GlobalZIndex(-1),
        Pickable::IGNORE,
        FrostVeil,
        BackgroundColor(Color::NONE),
        children![(
            FrostEdge,
            Node { border: UiRect::all(px(34)), ..full },
            BorderColor::all(Color::NONE),
            Pickable::IGNORE,
        )],
    ));
}

fn spawn_reticle(commands: &mut Commands) {
    commands.spawn((
        root("Hud_Reticle", Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(18),
            height: px(18),
            margin: UiRect { left: px(-9), top: px(-9), ..default() },
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        }),
        children![
            (
                ReticleRing,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    border: UiRect::all(px(1.5)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(Color::NONE),
                Pickable::IGNORE,
            ),
            (
                ReticleDot,
                Node { width: px(4), height: px(4), border_radius: BorderRadius::MAX, ..default() },
                BackgroundColor(TEXT),
                Outline { width: px(1), offset: px(0), color: Color::srgba(0.0, 0.0, 0.0, 0.5) },
                Pickable::IGNORE,
            ),
        ],
    ));
}

/// The compass, what stays said under it, and the toast.
fn spawn_top(commands: &mut Commands, fonts: &Fonts) {
    commands
        .spawn(root("Hud_Top", Node {
            position_type: PositionType::Absolute,
            top: px(10),
            width: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(GAP),
            ..default()
        }))
        .with_children(|top| {
            top.spawn(panel(Node {
                width: px(460),
                padding: UiRect::axes(px(12), px(6)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(3),
                ..default()
            }))
            .with_children(|compass| {
                compass.spawn((Word::Heading, text_in(&fonts.mono, LocKey::Empty, 14.0, AMBER)));
                spawn_tape(compass, fonts);
                compass.spawn(row(14.0)).with_children(|legend| {
                    for i in 0..3 {
                        legend.spawn((Boxed::Legend(i), row(5.0))).with_children(|entry| {
                            entry.spawn(mark_shape(i));
                            entry.spawn((Word::Mark(i), text(fonts, LocKey::Empty, 11.0, TEXT)));
                        });
                    }
                });
                compass.spawn((Word::Order, text(fonts, LocKey::Empty, 11.0, TEXT)));
                compass.spawn((Word::Money, text(fonts, LocKey::Empty, 11.0, MUTED)));
            });
            let unsaved = panel(Node { padding: UiRect::axes(px(12), px(4)), ..default() });
            top.spawn((Boxed::Unsaved, unsaved))
                .insert(BorderColor::all(ALERT))
                .with_children(|line| {
                    line.spawn((Word::Unsaved, text_in(&fonts.mono, LocKey::Empty, 12.0, ALERT)));
                });
            let toast = panel(Node { max_width: px(620), padding: UiRect::axes(px(14), px(6)), ..default() });
            top.spawn((Boxed::Toast, toast))
                .insert(BorderColor::all(AMBER))
                .with_children(|toast| {
                    toast.spawn((Word::Toast, text_in(&fonts.mono, LocKey::Empty, 12.5, AMBER)));
                });
        });
}

/// The order is a round amber mark, the van a sage square, the garage a hollow one.
fn mark_shape(i: usize) -> impl Bundle {
    let size = [8.0, 8.0, 12.0][i];
    (
        Node {
            width: px(size),
            height: px(size),
            border: UiRect::all(px(if i == 2 { 2.0 } else { 0.0 })),
            border_radius: if i == 0 { BorderRadius::MAX } else { BorderRadius::ZERO },
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor([AMBER, SAGE, Color::NONE][i]),
        BorderColor::all(TEXT),
        Pickable::IGNORE,
    )
}

fn spawn_tape(compass: &mut ChildSpawnerCommands, fonts: &Fonts) {
    let tape = Node { width: percent(92), height: px(32), overflow: Overflow::clip_x(), ..default() };
    compass.spawn((tape, Pickable::IGNORE)).with_children(|tape| {
        let at = |top: f32, width: f32, height: f32| Node {
            position_type: PositionType::Absolute,
            top: px(top),
            width: px(width),
            height: px(height),
            margin: UiRect::left(px(-width / 2.0)),
            justify_content: JustifyContent::Center,
            ..default()
        };
        const LETTERS: [LocKey; 8] = [
            LocKey::HudNorth,
            LocKey::HudNorthEast,
            LocKey::HudEast,
            LocKey::HudSouthEast,
            LocKey::HudSouth,
            LocKey::HudSouthWest,
            LocKey::HudWest,
            LocKey::HudNorthWest,
        ];
        for deg in (0..360).step_by(15) {
            let on_point = deg % 45 == 0;
            let (height, color) = if on_point { (6.0, TEXT) } else { (4.0, MUTED) };
            tape.spawn((OnTape::Bearing(deg), at(0.0, 1.0, height), BackgroundColor(color), Pickable::IGNORE));
            if on_point {
                let size = if deg % 90 == 0 { 11.0 } else { 9.0 };
                tape.spawn((OnTape::Bearing(deg), at(6.0, 40.0, 14.0), Pickable::IGNORE))
                    .with_children(|letter| {
                        letter.spawn(bold(fonts, LETTERS[usize::from(deg / 45)], size, color));
                    });
            }
        }
        // Where the player looks.
        tape.spawn((
            Node { position_type: PositionType::Absolute, left: percent(50), width: px(2), height: px(8), margin: UiRect::left(px(-1)), ..default() },
            BackgroundColor(AMBER),
            Pickable::IGNORE,
        ));
        // The widest first, so that marks on one bearing all show.
        for i in [2, 1, 0] {
            let size = [8.0, 8.0, 12.0][i];
            tape.spawn((OnTape::Mark(i), at(26.0 - size / 2.0, size, size), Pickable::IGNORE))
                .with_children(|mark| {
                    mark.spawn(mark_shape(i));
                });
        }
    });
}

/// What is carried, bottom left.
fn spawn_load(commands: &mut Commands, fonts: &Fonts) {
    commands
        .spawn(root("Hud_Load", Node { position_type: PositionType::Absolute, left: px(16), bottom: px(16), ..default() }))
        .with_children(|root| {
            root.spawn(panel(Node {
                width: px(250),
                padding: UiRect::axes(px(12), px(8)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            }))
            .with_children(|load| {
                load.spawn((Word::Carry, text_in(&fonts.mono, LocKey::Empty, 13.0, TEXT)));
                load.spawn(trough(percent(100), 4.0, (Bar::Carry, BackgroundColor(SAGE))));
                for i in 0..2 {
                    load.spawn((Word::Hand(i), text(fonts, LocKey::Empty, 12.0, TEXT)));
                }
                load.spawn((Boxed::Pack, column(3.0))).with_children(|pack| {
                    pack.spawn((Word::Pack, text(fonts, LocKey::Empty, 11.0, MUTED)));
                    pack.spawn(trough(percent(100), 3.0, (Bar::PackKg, BackgroundColor(SAGE))));
                    pack.spawn(trough(percent(100), 3.0, (Bar::PackLitres, BackgroundColor(MUTED))));
                });
                load.spawn((Word::Hint, text(fonts, LocKey::Empty, 10.5, MUTED)));
            });
        });
}

/// The instruments, bottom right.
fn spawn_cluster(commands: &mut Commands, fonts: &Fonts) {
    let place = Node { position_type: PositionType::Absolute, right: px(16), bottom: px(16), ..default() };
    commands.spawn(root("Hud_Cluster", place)).with_children(|root| {
        let frame = panel(Node {
            width: px(CLUSTER_PX),
            padding: UiRect::axes(px(12), px(8)),
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            ..default()
        });
        root.spawn((Boxed::Cluster, frame)).with_children(|cluster| {
            cluster.spawn(row(12.0)).with_children(|line| {
                line.spawn((Node { width: px(28), justify_content: JustifyContent::Center, ..default() }, Pickable::IGNORE))
                    .with_children(|gear| {
                        gear.spawn((Word::Gear, text_in(&fonts.mono, LocKey::Empty, 36.0, AMBER)));
                    });
                line.spawn((Word::Speed, text_in(&fonts.mono, LocKey::Empty, 22.0, TEXT)));
                line.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
                line.spawn((Word::Mode, text(fonts, LocKey::Empty, 12.0, AMBER)));
            });
            cluster.spawn(row(GAP)).with_children(|line| {
                line.spawn(trough(px(214), 8.0, (Bar::Rpm, BackgroundColor(AMBER))));
                line.spawn((Word::Rpm, text_in(&fonts.mono, LocKey::Empty, 11.0, MUTED)));
            });
            cluster.spawn(row(12.0)).with_children(|tanks| {
                for i in 0..2 {
                    tanks.spawn((Node { flex_grow: 1.0, flex_basis: px(0), flex_direction: FlexDirection::Column, row_gap: px(2), ..default() }, Pickable::IGNORE))
                        .with_children(|tank| {
                            tank.spawn((Word::Tank(i), text_in(&fonts.mono, LocKey::Empty, 11.0, MUTED)));
                            tank.spawn(trough(percent(100), 4.0, (Bar::Tank(i), BackgroundColor(SAGE))));
                        });
                }
            });
            let wrap = Node { column_gap: px(4), row_gap: px(4), flex_wrap: FlexWrap::Wrap, ..default() };
            cluster.spawn((wrap, Pickable::IGNORE)).with_children(|lamps| {
                let names = [
                    LocKey::HudLampHandbrake,
                    LocKey::HudLampLights,
                    LocKey::HudLampWipers,
                    LocKey::HudLampOil,
                    LocKey::HudLampHeat,
                    LocKey::HudLampCharge,
                ];
                for (i, name) in names.into_iter().enumerate() {
                    lamps.spawn((
                        Lamp(i),
                        Node {
                            padding: UiRect::axes(px(5), px(1)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(RADIUS)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(BORDER),
                        Pickable::IGNORE,
                        children![bold(fonts, name, 10.0, MUTED)],
                    ));
                }
            });
            cluster.spawn((Word::Climate, text(fonts, LocKey::Empty, 11.0, MUTED)));
            cluster.spawn((Word::Advice, text(fonts, LocKey::Empty, 12.0, TEXT)));
        });
    });
}

/// The HUD is authored for a window 720 pixels high, and the menus with it.
fn scale_to_window(window: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let Ok(window) = window.single() else { return };
    // The width counts where the window is narrower than 16:9, or the tabs have no room.
    let want = (window.height() / 720.0).min(window.width() / 1280.0).clamp(0.9, 1.65);
    if (scale.0 - want).abs() > 0.005 {
        scale.0 = want;
    }
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudModel>()
            .init_resource::<ToolIcons>()
            .add_systems(OnEnter(PlayState::Running), spawn)
            .add_systems(Update, scale_to_window)
            // After everything that moves the game on, before the texts are laid out.
            .add_systems(
                PostUpdate,
                (
                    fill_model,
                    (write_words, show_boxes, fill_bars, light_lamps, slide_tape, draw_reticle, draw_card, draw_frost)
                        .run_if(resource_changed::<HudModel>),
                )
                    .chain()
                    .before(DrawTexts)
                    .before(UiSystems::Prepare)
                    .run_if(in_state(PlayState::Running)),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn north_is_minus_z_and_east_is_plus_x() {
        let at = Vec3::new(2.0, 1.0, 3.0);
        assert_eq!(bearing(at, Vec2::new(2.0, -7.0)), 0.0);
        assert_eq!(bearing(at, Vec2::new(12.0, 3.0)), 90.0);
        assert_eq!(bearing(at, Vec2::new(2.0, 13.0)), 180.0);
        assert_eq!(bearing(at, Vec2::new(-8.0, 3.0)), 270.0);
        assert_eq!(right_of(350.0, 10.0), 20.0);
        assert_eq!(right_of(10.0, 350.0), -20.0);
    }

    #[test]
    fn each_tank_is_shown_on_the_side_it_is_on() {
        let fluids = VehicleFluids { fuel_left_liters: 34.0, fuel_right_liters: 16.0, ..default() };
        let drive = DrivetrainState::default();
        let shown = cluster(&EngineSimState::default(), &drive, &fluids, false, false);
        // `Left` is the tank at −X, on the van's right.
        assert_eq!(fluids.fuel_valve, FuelTankSelect::Left);
        assert_eq!((shown.tanks, shown.open), ([16, 34], Some(1)));
    }

    #[test]
    fn the_driver_hears_the_most_pressing_thing_first() {
        let drive = DrivetrainState::default();
        let mut sim = EngineSimState { handbrake: true, windshield_frost: 0.9, ..default() };
        let key = |sim: &EngineSimState| advice(sim, &drive, false, false).0.key;
        assert_eq!(key(&sim), LocKey::HudIgnitionHint);
        sim.starter_cranking = true;
        assert_eq!(key(&sim), LocKey::HudCranking);
        sim.missing_reason = Some(LocKey::EngNoThrowoutBearing.into());
        assert_eq!(key(&sim), LocKey::EngNoThrowoutBearing);
        sim.running = true;
        assert_eq!(key(&sim), LocKey::HudHandbrake);
        sim.handbrake = false;
        assert_eq!(key(&sim), LocKey::HudFrozen);
        sim.windshield_frost = 0.0;
        assert_eq!(key(&sim), LocKey::HudNeutral);
        (sim.gear, sim.clutch) = (1, 1.0);
        assert_eq!(key(&sim), LocKey::HudClutchHeld);
        sim.clutch = 0.0;
        assert_eq!(key(&sim), LocKey::HudKeys);
        let (msg, warning) = advice(&sim, &drive, true, true);
        assert_eq!((msg.key, warning), (LocKey::HudKeysTagged, true));
    }

    #[test]
    fn the_warning_lamps_wait_for_the_ignition() {
        let drive = DrivetrainState::default();
        let fluids = VehicleFluids::default();
        let lamps = |sim: &EngineSimState| cluster(sim, &drive, &fluids, false, false).lamps;
        let mut sim = EngineSimState::default();
        assert_eq!(lamps(&sim), [false; 6]);
        // Key on, engine stopped: oil and charge, as on the van.
        sim.ignition_on = true;
        assert_eq!(lamps(&sim), [false, false, false, true, false, true]);
        (sim.running, sim.oil_pressure_bar) = (true, 2.0);
        assert_eq!(lamps(&sim), [false; 6]);
    }
}
