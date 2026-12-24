//! Runs the real game for what Phase 6 promises of fluids, with the real crosshair, clicks and keys:
//! an oil change with the pan, the funnel and the dipstick that leaves the floor clean, the same drain
//! with no pan, the parked engine's temperature, a coolant loss and a run with no oil.
//!
//! `cargo run --example qa_fluids -- OUT_DIR [reach|engine|floor|shelf]`
//!
//! With nothing after OUT_DIR it does it all. `reach` looks only for the service points, `engine`
//! runs only the heat, the coolant loss and the run with no oil, `floor` takes two pictures and
//! `shelf` shows the gasket for sale.

use std::sync::LazyLock;
use std::collections::VecDeque;

use avian3d::prelude::*;
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::window::PresentMode;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BoltSocket, BukhankaRegistry, DetachablePart, HingePart};
use my_golf_4_car::bukhanka::cab_controls::CabControlsState;
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::drivetrain::DrivetrainState;
use my_golf_4_car::bukhanka::engine_heat::CRANK_PARTS;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::flexible_wiring::FlexibleWiringState;
use my_golf_4_car::bukhanka::fluids::{
    DipstickFilm, FluidContainer, FluidDroplet, FluidServicePoint, ServicePointKind, SpillDecal, VehicleFluids,
};
use my_golf_4_car::bukhanka::gearbox_sim::{PartAssemblySocket, PartCondition};
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractionTarget, PhysicalItem};
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::shelf_items::ShopDisplay;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc, Msg};

/// The log is in English whatever the screen says.
static EN: LazyLock<Loc> = LazyLock::new(|| Loc::new(Lang::En));

/// A message in the log; nothing where there is none.
fn en(msg: Option<&Msg>) -> String {
    msg.map(|msg| EN.format(msg)).unwrap_or_default()
}

/// What the hover card says under its title.
fn lines(target: &InteractionTarget) -> String {
    target.info.iter().chain(&target.actions).map(|line| EN.format(line)).collect::<Vec<_>>().join(" | ")
}

const PAN: &str = "Tool_OilDrainPan";
const JUG: &str = "Item_Canister_MotorOil_5L";
/// Under the drain plug, on the floor of the pit.
const UNDER_PLUG: Vec3 = Vec3::new(0.045, -1.56, 0.88);
/// Directions a thing is looked at from.
const DIRECTIONS: usize = 160;
/// Where someone's eye can be to reach into the engine bay and the fillers, in the van's frame.
const EYES: [(&str, Vec3); 6] = [
    ("driver's side of the cab", Vec3::new(0.55, 1.75, 0.45)),
    ("passenger's side of the cab", Vec3::new(-0.55, 1.75, 0.45)),
    ("behind the cover", Vec3::new(0.0, 1.85, 0.2)),
    ("over the cover", Vec3::new(0.1, 1.9, 1.0)),
    ("driver's door", Vec3::new(1.35, 1.75, 1.3)),
    ("passenger's door", Vec3::new(-1.35, 1.75, 1.3)),
];

fn around(k: usize) -> Vec3 {
    let y = 1.0 - 2.0 * (k as f32 + 0.5) / DIRECTIONS as f32;
    let turn = k as f32 * 2.399_963;
    let flat = (1.0 - y * y).sqrt();
    Vec3::new(flat * turn.cos(), y, flat * turn.sin()) * if k.is_multiple_of(2) { 0.55 } else { 1.0 }
}

#[derive(Clone, Copy, Debug)]
enum What {
    Named(&'static str),
    Point(ServicePointKind),
    Socket(&'static str),
    /// The empty seat of a part that is out.
    Seat(&'static str),
    Spill,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Say(&'static str),
    Wait(f32),
    /// Finds an eye from which the crosshair names it, trying from above first.
    Reach(What, usize),
    Click,
    ShiftClick,
    Press(KeyCode),
    /// Holds the left button for so long at most, ending early when what is held is empty.
    Hold(f32),
    Report,
    /// Which of the eyes find this filler.
    Eyes(ServicePointKind, usize),
    Put(&'static str, Vec3),
    Doghouse(bool),
    Bolt(&'static str, f32),
    AwaitDrained(f32),
    DipstickReport,
    Start,
    /// Sits down behind the wheel.
    SitDown,
    /// Holds the engine at this speed for so long, printing the temperature.
    Run(f32, f32, f32),
    StopEngine,
    Detach(&'static str),
    /// Holds 2500 rpm until the head gasket goes, or so long.
    Boil(f32),
    Refill,
    NoOil(f32),
    Crank(f32),
    NewCrank,
    Shot(&'static str, Vec3, Vec3),
    ShotHere(&'static str),
    Shelf,
}

fn script() -> VecDeque<Step> {
    use ServicePointKind::*;
    use Step::*;
    use What::*;
    let mut s = vec![Wait(2.0), Say("--- start"), Report];
    // Which eyes find what, cover on and off.
    s.extend([Say("--- cover on, empty hand"), Eyes(OilFiller, 0), Eyes(OilDipstick, 0), Eyes(RadiatorCap, 0)]);
    s.extend([Doghouse(true), Wait(1.0), Say("--- cover off, empty hand"), Eyes(OilFiller, 0), Eyes(OilDipstick, 0)]);
    s.extend([Eyes(RadiatorCap, 0), Eyes(FuelFillerLeft, 0), Eyes(FuelFillerRight, 0)]);
    s.extend([Reach(Named("Item_Jerrycan_20L"), 0), Click, Wait(0.6), Say("--- cover off, a canister in hand")]);
    s.extend([Eyes(OilFiller, 0), Eyes(RadiatorCap, 0), Eyes(FuelFillerLeft, 0), Press(KeyCode::KeyQ), Wait(1.0)]);
    // The oil change.
    s.extend([Say("--- oil change: pan under the plug"), Put(PAN, UNDER_PLUG), Wait(2.0)]);
    s.extend([Reach(Named("Tool_Wrench_17mm"), 0), Click, Wait(0.6), Reach(Socket("Socket_Bolt_M10_DrainPlug"), 0)]);
    for _ in 0..4 {
        s.extend([ShiftClick, Wait(0.6)]);
    }
    s.extend([Report, AwaitDrained(0.0), Report]);
    for _ in 0..4 {
        s.extend([Reach(Socket("Socket_Bolt_M10_DrainPlug"), 0), Click, Wait(0.6)]);
    }
    s.extend([Report, Press(KeyCode::KeyQ), Wait(1.0)]);
    s.extend([Say("--- pan into the drum"), Reach(Named(PAN), 0), Click, Wait(0.8), Reach(Point(WasteDrum), 0), Hold(20.0)]);
    s.extend([ShotHere("pan_into_drum"), Report, Press(KeyCode::KeyQ), Wait(1.5)]);
    s.extend([Say("--- funnel and new oil"), Reach(Named("Item_Funnel"), 0), Click, Wait(0.6), Reach(Point(OilFiller), 0), Click, Wait(0.6)]);
    s.extend([Report, Reach(Named(JUG), 0), Click, Wait(0.6), Reach(Point(OilFiller), 0), Hold(20.0), ShotHere("pour_through_funnel"), Report]);
    s.extend([Press(KeyCode::KeyQ), Wait(1.5), Reach(Point(OilFiller), 0), Click, Wait(0.6), Press(KeyCode::KeyQ), Wait(1.0)]);
    s.extend([Say("--- dipstick"), Reach(Point(OilDipstick), 0), Click, Wait(1.0), DipstickReport, ShotHere("dipstick"), Wait(0.5)]);
    s.extend([Reach(Seat("Part_UMZ417_Dipstick"), 0), Click, Wait(0.8), DipstickReport, Report]);
    // The same drain with no pan.
    s.extend([Say("--- drain with no pan"), Put(PAN, Vec3::new(-2.5, 0.05, 0.0)), Wait(1.0), Report]);
    s.extend([Bolt("Socket_Bolt_M10_DrainPlug", 0.0), AwaitDrained(0.0), Wait(3.0), Report]);
    s.extend([Shot("floor_without_pan", Vec3::new(1.2, 0.2, 2.0), Vec3::new(0.0, -1.58, 0.88)), Wait(0.5)]);
    s.extend([Bolt("Socket_Bolt_M10_DrainPlug", 1.0)]);
    s.extend([Say("--- rag"), Reach(Named("Item_Rag"), 0), Click, Wait(0.6), Reach(Spill, 0), Hold(8.0), Report]);
    s.extend([Reach(Point(WasteDrum), 0), Hold(5.0), Report, Press(KeyCode::KeyQ), Wait(1.0)]);
    // Parked heat.
    s.extend([Say("--- parked, engine warm-up"), Refill, SitDown, Wait(0.5), Press(KeyCode::KeyI), Wait(0.5), Start, Run(730.0, 140.0, 20.0), Run(2500.0, 50.0, 10.0)]);
    s.extend([Run(3500.0, 50.0, 10.0), Report]);
    // Coolant loss: the upper hose off.
    s.extend([Say("--- upper hose off at 2500 rpm"), Detach("Part_UMZ417_RadiatorHose_Upper"), Boil(400.0), Report]);
    s.extend([Shot("boiling", Vec3::new(1.8, 2.0, 3.8), Vec3::new(0.0, 1.2, 1.7)), Wait(1.0), StopEngine, Shelf]);
    // No oil.
    s.extend([Say("--- no oil at 3000 rpm"), Refill, NewCrank, Wait(1.0), SitDown, Wait(0.5), Press(KeyCode::KeyI), Wait(0.5), Start, Run(3000.0, 4.0, 2.0), NoOil(0.0)]);
    s.extend([Crank(3.0), NewCrank, Wait(0.5), Crank(3.0), Report]);
    s.into()
}

#[derive(Resource)]
struct Probe {
    steps: VecDeque<Step>,
    since: f32,
    frames: u32,
    out: String,
    view: Option<(Vec3, Vec3)>,
    click: bool,
    press: Option<KeyCode>,
    holding: bool,
    starter: bool,
    throttle_for: Option<f32>,
    throttle: f32,
    reached: bool,
    found: Vec<&'static str>,
    next_print: f32,
    refit: Option<&'static str>,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    // "reach" looks only for what the crosshair can find.
    let mut steps = script();
    // "engine" runs only the heat, the coolant loss and the run with no oil.
    if std::env::args().nth(2).as_deref() == Some("engine") {
        let first_heat = steps.iter().position(|s| matches!(s, Step::Say(w) if w.starts_with("--- parked"))).unwrap();
        steps.drain(..first_heat);
        steps.push_front(Step::Wait(2.0));
    }
    // "shelf" shows only the gasket for sale.
    if std::env::args().nth(2).as_deref() == Some("shelf") {
        steps = VecDeque::from([Step::Wait(2.0), Step::Shelf]);
    }
    // "floor" takes the two pictures: oil drained with no pan, and the pan over the drum.
    if std::env::args().nth(2).as_deref() == Some("floor") {
        use What::{Named, Point};
        steps = VecDeque::from([
            Step::Wait(2.0),
            Step::Bolt("Socket_Bolt_M10_DrainPlug", 0.0),
            Step::Wait(45.0),
            Step::Shot("floor_without_pan", Vec3::new(0.25, -0.55, 2.1), Vec3::new(0.0, -1.58, 0.9)),
            Step::Wait(0.5),
            Step::Report,
            Step::Reach(Named(PAN), 0),
            Step::Click,
            Step::Wait(0.8),
            Step::Reach(Point(ServicePointKind::WasteDrum), 0),
            Step::ShotHere("pan_into_drum"),
            Step::Wait(0.5),
        ]);
    }
    if std::env::args().nth(2).as_deref() == Some("reach") {
        let first_change = steps.iter().position(|s| matches!(s, Step::Say(w) if w.starts_with("--- oil change"))).unwrap();
        steps.truncate(first_change);
        use ServicePointKind::{OilDipstick, OilFiller, RadiatorCap};
        let three = [OilFiller, OilDipstick, RadiatorCap];
        steps = VecDeque::from([Step::Wait(2.0), Step::Say("--- cover open"), Step::Doghouse(true), Step::Wait(2.0)]);
        steps.extend(three.map(|k| Step::Reach(What::Point(k), 0)));
        steps.extend([Step::Shot("cover_open", Vec3::new(0.55, 1.85, 0.15), Vec3::new(0.0, 1.1, 1.3)), Step::Wait(0.5)]);
        steps.extend([Step::Say("--- cover taken off"), Step::Detach("Part_Body_EngineDoghouse"), Step::Wait(3.0)]);
        steps.extend(three.map(|k| Step::Eyes(k, 0)));
        steps.extend(three.map(|k| Step::Reach(What::Point(k), 0)));
        steps.extend([Step::Shot("cover_off", Vec3::new(0.55, 1.85, 0.15), Vec3::new(0.0, 1.1, 1.3)), Step::Wait(0.5)]);
    }
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            steps,
            since: 0.0,
            frames: 0,
            out,
            view: None,
            click: false,
            press: None,
            holding: false,
            starter: false,
            throttle_for: None,
            throttle: 0.0,
            reached: false,
            found: Vec::new(),
            next_print: 0.0,
            refit: None,
        })
        // A window that is hidden gets no frame callbacks: do not wait for them.
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
            }
        })
        .add_systems(PreUpdate, keys.after(InputSystems))
        .add_systems(Update, probe)
        // The foot on the throttle, after the engine has read its keys and before the wheels turn.
        .add_systems(FixedPreUpdate, governor)
        // Twice: before culling, so the picture has what this eye sees, and last, for the crosshair.
        .add_systems(PostUpdate, hold_view.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .add_systems(Last, hold_view)
        .run();
}

fn governor(mut probe: ResMut<Probe>, drive: Res<DrivetrainState>, mut sim: ResMut<EngineSimState>) {
    let Some(want) = probe.throttle_for else { return };
    probe.throttle = (probe.throttle + (want - drive.rpm) * 0.000_02).clamp(0.0, 1.0);
    sim.throttle = (probe.throttle + (want - drive.rpm) * 0.000_3).clamp(0.0, 1.0);
}

fn hold_view(
    probe: Res<Probe>,
    mut cam: Query<(&mut Transform, &mut GlobalTransform, Option<&ChildOf>), With<PlayerCamera>>,
    parents: Query<&GlobalTransform, Without<PlayerCamera>>,
) {
    let (Some((eye, look)), Ok((mut local, mut global, parent))) = (probe.view, cam.single_mut()) else {
        return;
    };
    let dir = (look - eye).normalize_or(Vec3::NEG_Z);
    let up = if dir.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
    let view = GlobalTransform::from(Transform::from_translation(eye).looking_at(look, up));
    let parent = parent.and_then(|p| parents.get(p.parent()).ok()).copied().unwrap_or_default();
    *local = view.reparented_to(&parent);
    *global = view;
}

/// The game hears only what the probe presses.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<LookCaptureState>,
    mut probe: ResMut<Probe>,
) {
    keys.reset_all();
    capture.captured = true;
    if probe.holding {
        // Down since the first frame of the hold: one click, then held.
        mouse.clear();
        if !mouse.pressed(MouseButton::Left) {
            mouse.press(MouseButton::Left);
        }
    } else {
        mouse.reset_all();
    }
    if std::mem::take(&mut probe.click) {
        mouse.press(MouseButton::Left);
    }
    if let Some(key) = probe.press.take() {
        keys.press(key);
    }
    if probe.starter {
        keys.press(KeyCode::KeyX);
    }
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    fluids: ResMut<'w, VehicleFluids>,
    target: Res<'w, InteractionTarget>,
    hands: Res<'w, HandsState>,
    wiring: Res<'w, FlexibleWiringState>,
    drive: Res<'w, DrivetrainState>,
    nodes: Query<'w, 's, &'static GlobalTransform>,
    boxes: Query<'w, 's, &'static ColliderAabb, Without<ColliderDisabled>>,
    children: Query<'w, 's, &'static Children>,
    items: Query<'w, 's, (Entity, &'static Name, &'static PhysicalItem)>,
    containers: Query<'w, 's, (&'static Name, &'static FluidContainer)>,
    points: Query<'w, 's, (Entity, &'static FluidServicePoint)>,
    bolts: Query<'w, 's, (Entity, &'static mut BoltSocket)>,
    seats: Query<'w, 's, (Entity, &'static PartAssemblySocket)>,
    spills: Query<'w, 's, (Entity, &'static SpillDecal, &'static Transform)>,
    drops: Query<'w, 's, &'static FluidDroplet>,
    films: Query<'w, 's, &'static DipstickFilm>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    conditions: Query<'w, 's, &'static mut PartCondition>,
    hinges: Query<'w, 's, &'static mut HingePart>,
    cab: ResMut<'w, CabControlsState>,
    shelf: Query<'w, 's, (Entity, &'static ShopDisplay, &'static GlobalTransform)>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
}

impl Game<'_, '_> {
    fn named(&self, name: &str) -> Option<Entity> {
        self.registry.parts_by_name.get(name).copied().or_else(|| self.items.iter().find(|i| i.1.as_str() == name).map(|i| i.0))
    }

    fn entity(&self, what: What) -> Option<Entity> {
        match what {
            What::Named(n) => self.named(n),
            What::Point(kind) => self.points.iter().find(|p| p.1.kind == kind).map(|p| p.0),
            What::Socket(name) => self.bolts.iter().find(|b| b.1.name == name).map(|b| b.0),
            What::Seat(part) => self.seats.iter().find(|s| s.1.part_name == part).map(|s| s.0),
            // The widest one.
            What::Spill => self.spills.iter().max_by(|a, b| a.1.litres.total_cmp(&b.1.litres)).map(|s| s.0),
        }
    }

    /// The middle of what can be aimed at, under this entity.
    fn mark(&self, entity: Entity) -> Vec3 {
        if self.points.contains(entity) || self.spills.contains(entity) {
            return self.nodes.get(entity).map_or(Vec3::ZERO, GlobalTransform::translation);
        }
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            if let Ok(aabb) = self.boxes.get(e) {
                return (aabb.min + aabb.max) / 2.0;
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        self.nodes.get(entity).map_or(Vec3::ZERO, GlobalTransform::translation)
    }

    fn under(&self, entity: Entity, hit: Option<Entity>) -> bool {
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            if hit == Some(e) {
                return true;
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        false
    }

    fn held(&self) -> Option<(&str, f32)> {
        let e = self.hands.main_hand?;
        let name = self.items.get(e).map_or("a part", |i| i.1.as_str());
        Some((name, self.containers.get(e).map_or(0.0, |c| c.1.liters)))
    }

    /// Every litre in the game but what was bought full and never opened.
    fn report(&self) {
        let f = &*self.fluids;
        let of = |n: &str| self.containers.iter().find(|c| c.0.as_str() == n).map_or(0.0, |c| c.1.liters);
        let (pan, jug, drum, rag) = (of(PAN), of(JUG), of("Garage_WasteDrum"), of("Item_Rag"));
        let puddles: f32 = self.spills.iter().map(|s| s.1.litres).sum();
        let falling: f32 = self.drops.iter().map(|d| d.volume_l).sum();
        let coolant_jug = of("Item_Canister_Coolant_5L");
        let can = of("Item_Jerrycan_20L");
        let total = f.total_liters() + f.boiled_off_l + pan + jug + drum + rag + puddles + falling + coolant_jug + can;
        println!(
            "QA   van oil {:.3} coolant {:.3} fuel {:.3}+{:.3} | pan {pan:.3} jug {jug:.3} drum {drum:.3} rag {rag:.3} | \
             {} puddles {puddles:.3} falling {falling:.3} steam {:.3} | total {total:.3} L",
            f.oil_liters,
            f.coolant_liters,
            f.fuel_left_liters,
            f.fuel_right_liters,
            self.spills.iter().count(),
            f.boiled_off_l,
        );
    }
}

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !game.registry.vehicle_ready || !game.wiring.spawned || now < 22.0 {
        probe.since = now;
        return;
    }
    let waited = now - probe.since;
    probe.frames += 1;
    let Some(step) = probe.steps.pop_front() else {
        exit.write(AppExit::Success);
        return;
    };
    // `Some` keeps the step for the next frame.
    let again: Option<Step> = match step {
        Step::Say(what) => {
            println!("QA {what}   [t {now:.0} s]");
            None
        }
        Step::Wait(s) => (waited < s).then_some(Step::Wait(s)),
        Step::Reach(what, tried) => match game.entity(what) {
            None => {
                println!("QA there is no {what:?}");
                probe.reached = false;
                None
            }
            Some(entity) => {
                let mark = game.mark(entity);
                // Down on it from in front first, as someone standing by would.
                let eye = if tried == 0 { mark + Vec3::new(0.0, 0.7, 0.45) } else { mark + around(tried - 1) };
                probe.view = Some((eye, mark));
                // Two physics steps, so the ray has met the new view.
                if probe.frames < 4 || waited < 0.04 {
                    probe.steps.push_front(step);
                    return;
                }
                probe.frames = 0;
                if game.under(entity, game.target.entity) {
                    probe.reached = true;
                    println!("QA   reached {what:?} at {mark:.2} from {eye:.2}: '{}' | {}", EN.format(&game.target.title), lines(&game.target));
                    None
                } else if tried < DIRECTIONS {
                    probe.steps.push_front(Step::Reach(what, tried + 1));
                    probe.since = now;
                    return;
                } else {
                    println!("QA UNREACHABLE {what:?}: the crosshair last said '{}' | {}", EN.format(&game.target.title), lines(&game.target));
                    probe.reached = false;
                    None
                }
            }
        },
        Step::Click => {
            if probe.reached {
                probe.click = true;
            }
            None
        }
        Step::ShiftClick => {
            if probe.reached {
                probe.click = true;
                probe.press = Some(KeyCode::ShiftLeft);
            }
            None
        }
        Step::Press(key) => {
            probe.press = Some(key);
            None
        }
        Step::Hold(limit) => {
            let empty = game.held().is_some_and(|(n, l)| n != "Item_Rag" && l <= 0.001);
            if probe.reached && waited < limit && !empty {
                probe.holding = true;
                Some(step)
            } else {
                probe.holding = false;
                println!(
                    "QA   held {waited:.1} s on '{}' with {:?}; toast '{}'",
                    EN.format(&game.target.title),
                    game.held(),
                    en(game.hands.toast.as_ref())
                );
                None
            }
        }
        Step::Report => {
            game.report();
            None
        }
        Step::Eyes(kind, i) => {
            let Some(entity) = game.entity(What::Point(kind)) else {
                println!("QA there is no {kind:?}");
                return;
            };
            let mark = game.mark(entity);
            let (name, eye) = EYES[i];
            // The cab's eyes are in the van's frame, which stands at the origin facing +Z.
            let eye = match kind {
                ServicePointKind::FuelFillerLeft => mark + Vec3::new(-0.8, 0.7, (i as f32 - 2.5) * 0.25),
                ServicePointKind::FuelFillerRight => mark + Vec3::new(0.8, 0.7, (i as f32 - 2.5) * 0.25),
                _ => eye,
            };
            probe.view = Some((eye, mark));
            if probe.frames < 4 || waited < 0.04 {
                probe.steps.push_front(step);
                return;
            }
            probe.frames = 0;
            if game.target.entity == Some(entity) {
                probe.found.push(name);
            } else if i == 0 {
                println!("QA   {kind:?} from the {name}: '{}'", EN.format(&game.target.title));
            }
            if i + 1 < EYES.len() {
                probe.since = now;
                probe.steps.push_front(Step::Eyes(kind, i + 1));
                return;
            }
            println!("QA   {kind:?} at {:.3} found from {} of {}: {:?}", mark, probe.found.len(), EYES.len(), probe.found);
            probe.found.clear();
            None
        }
        Step::Put(name, at) => {
            if let Some(e) = game.named(name) {
                let_go(&mut commands, e, Transform::from_translation(at));
            }
            None
        }
        Step::Doghouse(open) => {
            // All four latches first, as the game asks.
            game.cab.doghouse_latched = [!open; 4];
            if let Some(cover) = game.named("Part_Body_EngineDoghouse")
                && let Ok(mut hinge) = game.hinges.get_mut(cover)
            {
                hinge.is_open = open;
            }
            None
        }
        Step::Bolt(name, tightness) => {
            for (_, mut bolt) in &mut game.bolts {
                if bolt.name == name {
                    bolt.tightness = tightness;
                }
            }
            None
        }
        Step::AwaitDrained(since) => {
            let since = if since == 0.0 {
                println!("QA   draining {:.3} L at {:.4} L/s", game.fluids.oil_liters, game.fluids.oil_leak_rate_lps);
                now
            } else {
                since
            };
            if game.fluids.oil_liters > 0.0005 && now - since < 120.0 {
                Some(Step::AwaitDrained(since))
            } else {
                println!("QA   drained in {:.1} s, {:.3} L left", now - since, game.fluids.oil_liters);
                probe.since = now;
                None
            }
        }
        Step::DipstickReport => {
            println!(
                "QA   dipstick: hand {:?}, {} film pieces, '{}', sump {:.2} L",
                game.held().map(|h| h.0.to_owned()),
                game.films.iter().count(),
                en(game.hands.toast.as_ref()),
                game.fluids.oil_liters
            );
            None
        }
        Step::SitDown => {
            (game.sim.driving_mode, game.sim.handbrake, game.sim.gear) = (true, true, 0);
            None
        }
        Step::Start => {
            // As in the game: from the seat, I for the ignition and X held for the starter.
            (game.sim.driving_mode, game.sim.handbrake, game.sim.gear, game.sim.choke) = (true, true, 0, 1.0);
            if waited < 3.0 {
                probe.starter = true;
                Some(step)
            } else {
                probe.starter = false;
                game.sim.choke = 0.0;
                println!("QA   started: {} at {:.0} rpm '{}'", game.sim.running, game.drive.rpm, en(game.sim.missing_reason.as_ref()));
                None
            }
        }
        Step::Run(rpm, seconds, every) => {
            probe.throttle_for = (rpm > 800.0).then_some(rpm);
            if waited >= probe.next_print || waited >= seconds {
                println!(
                    "QA   {waited:5.0} s: {:4.0} rpm, coolant {:5.1} °C, oil {:.2} bar, air {:.0} °C",
                    game.sim.rpm, game.sim.coolant_temp_c, game.sim.oil_pressure_bar, game.sim.ambient_temp_c
                );
                probe.next_print = waited + every;
            }
            if waited < seconds {
                Some(step)
            } else {
                probe.throttle_for = None;
                probe.next_print = 0.0;
                None
            }
        }
        Step::StopEngine => {
            (game.sim.ignition_on, game.sim.driving_mode) = (false, false);
            probe.throttle_for = None;
            None
        }
        Step::Detach(name) => {
            if let Some(part) = game.named(name) {
                let spot = Transform::from_xyz(-2.5, 0.3, 1.5);
                let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
                detach_part(&mut commands, world, &game.hulls, part, spot, true);
                let_go(&mut commands, part, spot);
                probe.refit = Some(name);
            }
            None
        }
        Step::Boil(limit) => {
            probe.throttle_for = Some(2500.0);
            if waited >= probe.next_print {
                println!(
                    "QA   {waited:5.0} s: coolant {:6.3} L, {:5.1} °C, over 125 for {:4.1} s, gasket blown {}",
                    game.fluids.coolant_liters, game.sim.coolant_temp_c, game.sim.gasket_heat_s, game.sim.gasket_blown
                );
                probe.next_print = waited + 10.0;
            }
            if !game.sim.gasket_blown && waited < limit {
                Some(step)
            } else {
                println!(
                    "QA   gasket blown {} after {waited:.1} s at {:.1} °C, {:.3} L of coolant left",
                    game.sim.gasket_blown, game.sim.coolant_temp_c, game.fluids.coolant_liters
                );
                probe.throttle_for = None;
                probe.next_print = 0.0;
                probe.since = now;
                None
            }
        }
        Step::Refill => {
            // Whole and full again: what was taken off is marked fitted, without the spanner work.
            if let Some(name) = probe.refit.take()
                && let Some(part) = game.named(name)
                && let Ok(mut p) = game.parts.get_mut(part)
            {
                p.installed = true;
            }
            if let Some(gasket) = game.named("Part_UMZ417_HeadGasket")
                && let Ok(mut c) = game.conditions.get_mut(gasket)
            {
                c.condition = 1.0;
            }
            game.fluids.coolant_liters = 10.6;
            game.fluids.oil_liters = 4.8;
            game.sim.coolant_temp_c = game.sim.coolant_temp_c.min(60.0);
            None
        }
        Step::NoOil(since) => {
            let since = if since == 0.0 {
                game.fluids.oil_liters = 0.0;
                now
            } else {
                since
            };
            probe.throttle_for = Some(3000.0);
            if !game.sim.seized && now - since < 60.0 {
                Some(Step::NoOil(since))
            } else {
                println!(
                    "QA   seized {} after {:.1} s; rpm {:.0}, '{}'",
                    game.sim.seized,
                    now - since,
                    game.drive.rpm,
                    en(game.sim.missing_reason.as_ref())
                );
                probe.throttle_for = None;
                None
            }
        }
        Step::Crank(seconds) => {
            (game.sim.driving_mode, game.sim.ignition_on) = (true, true);
            probe.starter = !game.sim.running && waited < seconds;
            if probe.starter {
                Some(step)
            } else {
                println!(
                    "QA   starter: seized {}, running {}, {:.0} rpm",
                    game.sim.seized, game.sim.running, game.drive.rpm
                );
                None
            }
        }
        Step::NewCrank => {
            for name in CRANK_PARTS {
                if let Some(part) = game.named(name)
                    && let Ok(mut c) = game.conditions.get_mut(part)
                {
                    c.condition = 1.0;
                }
            }
            None
        }
        Step::Shot(name, eye, look) => {
            probe.view = Some((eye, look));
            if waited < 1.0 {
                Some(step)
            } else {
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
                None
            }
        }
        Step::ShotHere(name) => {
            if waited < 0.6 {
                Some(step)
            } else {
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
                None
            }
        }
        Step::Shelf => {
            for (ent, display, at) in &game.shelf {
                if display.node.contains("Gasket") {
                    println!("QA   on the shelf: {} for {} at {:.3}", display.label, display.price, at.translation());
                    for child in game.children.get(ent).into_iter().flat_map(|c| c.iter()) {
                        println!("QA     its sheet at {:.3}", game.nodes.get(child).map_or(Vec3::ZERO, GlobalTransform::translation));
                    }
                    if let Ok(b) = game.boxes.get(ent) {
                        println!("QA     its collider from {:.3} to {:.3}", b.min, b.max);
                    }
                    probe.steps.push_front(Step::Wait(0.5));
                    probe.steps.push_front(Step::Shot(
                        "shelf_gasket",
                        at.translation() + Vec3::new(-0.8, 0.5, 0.0),
                        at.translation(),
                    ));
                }
            }
            None
        }
    };
    match again {
        Some(step) => probe.steps.push_front(step),
        None => probe.since = now,
    }
}
