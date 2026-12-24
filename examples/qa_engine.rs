//! Runs the real game, strips the engine with the real crosshair and clicks, block and all, and
//! fits it again. It says what the crosshair could not reach and what refused to come off or go on.
//! Plug leads in the way are pulled, spark plugs and the oil filter are undone with their own tools,
//! and the leads are pushed back on at the end. Bolts are aimed at, then turned by writing their
//! tightness: the wrench has its own tests.
//!
//! `cargo run --example qa_engine -- OUT_DIR`

use std::sync::LazyLock;
use std::collections::VecDeque;

use avian3d::prelude::{ColliderAabb, ColliderDisabled};
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::window::PresentMode;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BoltSocket, BukhankaRegistry, BukhankaRoot, DetachablePart, WiringConnector};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::flexible_wiring::{CablePlug, FlexibleWiringState, Harness, HeldCable};
use my_golf_4_car::bukhanka::fluids::{FluidServicePoint, ServicePointKind};
use my_golf_4_car::bukhanka::gearbox_sim::{ENGINE_BLOCK, PartAssemblySocket, blocking_bolts_for_part, rides_on_block};
use my_golf_4_car::bukhanka::gearbox_sim::PartCondition;
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractKind, InteractionTarget, PhysicalItem};
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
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

const DIPSTICK: &str = "Part_UMZ417_Dipstick";

#[derive(Clone, Debug)]
enum What {
    Part(Entity),
    Socket(String),
    Bolt(Entity),
    Dipstick,
    Node(Entity),
}

enum Step {
    Wait(f32),
    CoverOff,
    /// Plans one round over what is still on the van.
    Round,
    Reach(What, usize),
    /// Clicks the thing looked at into the hand; `true` lays it out afterwards.
    Take(String, bool),
    /// With the tool in hand, the click undoes the part and leaves it loose.
    Unscrew(String),
    Equip(&'static str),
    Reconnect,
    /// Clicks a terminal and walks off with the end of its wire.
    Pull(&'static str),
    Leads,
    /// Takes these spark plugs out, one after the other, and fits them again in reverse.
    Plugs(&'static [u8]),
    Dump(usize),
    Put(String),
    Click,
    Tighten(String),
    Stripped,
    Start(f32),
    Shot(&'static str),
    Exit,
}

#[derive(Resource)]
struct Probe {
    steps: VecDeque<Step>,
    since: f32,
    frames: u32,
    out: String,
    view: Option<(Vec3, Vec3)>,
    click: bool,
    shift: bool,
    drop: bool,
    tap_ignition: bool,
    starter: bool,
    /// Engine parts in the order they came off.
    off: Vec<String>,
    off_at_round: usize,
    reached: bool,
    /// What the crosshair said while it was looking for something.
    seen: Vec<String>,
    /// A terminal whose wire was in the way.
    wire: Option<Entity>,
    pulled: u8,
    harness: Option<Harness>,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    // As a second argument, `leads` only pulls the ignition leads, pushes them back and starts;
    // `plugs` takes two spark plugs out, fits them again and starts.
    let steps = if std::env::args().nth(2).is_some_and(|a| a == "plugs") {
        [Step::CoverOff, Step::Wait(2.0), Step::Plugs(&[3, 4]), Step::Start(0.0), Step::Leads, Step::Exit].into()
    } else if std::env::args().nth(2).is_some_and(|a| a == "leads") {
        let mut s = vec![Step::CoverOff, Step::Wait(2.0)];
        s.extend(
            ["Conn_SparkPlug_1", "Conn_SparkPlug_2", "Conn_SparkPlug_3", "Conn_SparkPlug_4", "Conn_Dist_1", "Conn_Dist_2", "Conn_Dist_3", "Conn_Dist_4", "Conn_Dist_Center", "Conn_Coil_HV", "Conn_Coil_Low", "Conn_Alternator"]
                .map(Step::Pull),
        );
        s.extend([Step::Leads, Step::Reconnect, Step::Wait(1.0), Step::Leads, Step::Start(0.0), Step::Exit]);
        s.into()
    } else {
        [Step::Start(0.0), Step::Wait(3.0), Step::CoverOff, Step::Wait(2.0), Step::Shot("engine_built"), Step::Round].into()
    };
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
            shift: false,
            drop: false,
            tap_ignition: false,
            starter: false,
            off: Vec::new(),
            off_at_round: usize::MAX,
            reached: false,
            seen: Vec::new(),
            wire: None,
            pulled: 0,
            harness: None,
        })
        // A window that is hidden gets no frame callbacks: do not wait for them.
        .add_systems(Startup, |mut window: Query<&mut Window>| {
            for mut w in &mut window {
                w.present_mode = PresentMode::AutoNoVsync;
            }
        })
        .add_systems(PreUpdate, keys.after(InputSystems))
        .add_systems(Update, probe)
        // Twice: before culling, so the picture has what this eye sees, and last, for the crosshair.
        .add_systems(PostUpdate, hold_view.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .add_systems(Last, hold_view)
        .run();
}

/// Written last, after the player's own camera system: the local pose is what physics propagates
/// before the next `Update` and the crosshair reads; the global one is what is drawn this frame.
fn hold_view(
    probe: Res<Probe>,
    mut cam: Query<(&mut Transform, &mut GlobalTransform, Option<&ChildOf>), With<PlayerCamera>>,
    parents: Query<&GlobalTransform, Without<PlayerCamera>>,
) {
    let (Some((eye, look)), Ok((mut local, mut global, parent))) = (probe.view, cam.single_mut()) else {
        return;
    };
    let view = GlobalTransform::from(Transform::from_translation(eye).looking_at(look, Vec3::Y));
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
    mouse.reset_all();
    capture.captured = true;
    if std::mem::take(&mut probe.click) {
        mouse.press(MouseButton::Left);
    }
    if std::mem::take(&mut probe.shift) {
        keys.press(KeyCode::ShiftLeft);
        mouse.press(MouseButton::Left);
    }
    if std::mem::take(&mut probe.drop) {
        keys.press(KeyCode::KeyQ);
    }
    if std::mem::take(&mut probe.tap_ignition) {
        keys.press(KeyCode::KeyI);
    }
    if probe.starter {
        keys.press(KeyCode::KeyX);
    }
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    target: Res<'w, InteractionTarget>,
    hands: Res<'w, HandsState>,
    wiring: Res<'w, FlexibleWiringState>,
    van: Query<'w, 's, &'static GlobalTransform, With<BukhankaRoot>>,
    nodes: Query<'w, 's, &'static GlobalTransform>,
    sockets: Query<'w, 's, (Entity, &'static PartAssemblySocket)>,
    points: Query<'w, 's, (Entity, &'static FluidServicePoint)>,
    bolts: Query<'w, 's, (&'static mut BoltSocket, Option<&'static Children>)>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    boxes: Query<'w, 's, &'static ColliderAabb, Without<ColliderDisabled>>,
    children: Query<'w, 's, &'static Children>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
    items: Query<'w, 's, (Entity, &'static Name), With<PhysicalItem>>,
    harness: Res<'w, Harness>,
    conditions: Query<'w, 's, &'static PartCondition>,
    plugs: Query<'w, 's, (Entity, &'static CablePlug)>,
    off_colliders: Query<'w, 's, (), With<ColliderDisabled>>,
    held: Res<'w, HeldCable>,
    conns: Query<'w, 's, &'static WiringConnector>,
}

impl Game<'_, '_> {
    fn part(&self, name: &str) -> Entity {
        self.registry.parts_by_name[name]
    }

    fn installed(&self, name: &str) -> bool {
        self.parts.get(self.part(name)).is_ok_and(|p| p.installed)
    }

    fn entity(&self, what: &What) -> Option<Entity> {
        match what {
            What::Part(e) | What::Bolt(e) | What::Node(e) => Some(*e),
            What::Socket(name) => self.sockets.iter().find(|s| &s.1.part_name == name).map(|s| s.0),
            What::Dipstick => {
                self.points.iter().find(|p| p.1.kind == ServicePointKind::OilDipstick).map(|p| p.0)
            }
        }
    }

    /// Where on a thing to look: the middles of what the ray can meet of it, then its origin.
    fn marks(&self, entity: Entity) -> Vec<Vec3> {
        let mut marks = Vec::new();
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            if let Ok(aabb) = self.boxes.get(e) {
                marks.push((aabb.min + aabb.max) / 2.0);
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        marks.truncate(3);
        marks.extend(self.nodes.get(entity).map(GlobalTransform::translation));
        marks
    }

    fn engine_on_van(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .registry
            .parts_by_name
            .keys()
            .filter(|n| {
                // The flywheel is inside the bellhousing, so that and the clutch come off as well.
                let around = n.starts_with("Part_Drive_") && ["Clutch", "Bellhousing"].iter().any(|k| n.contains(k));
                (rides_on_block(n) || *n == ENGINE_BLOCK || around) && self.installed(n)
            })
            .cloned()
            .collect();
        names.sort();
        // The block last in each round: it goes when the rest is gone.
        names.sort_by_key(|n| n == ENGINE_BLOCK);
        names
    }

    fn holding(&self, part: &str) -> bool {
        self.hands.main_hand == Some(self.part(part))
    }
}

/// Ways to look at a mark, in the van's frame: from above and the sides, then from below.
/// Directions of the second search, evenly over a sphere, at arm's and at body's length.
const DENSE: usize = 60;
fn dense(k: usize) -> Vec3 {
    let y = 1.0 - 2.0 * (k as f32 + 0.5) / DENSE as f32;
    let turn = k as f32 * 2.399_963;
    let flat = (1.0 - y * y).sqrt();
    Vec3::new(flat * turn.cos(), y, flat * turn.sin()) * if k.is_multiple_of(2) { 0.45 } else { 0.95 }
}

const EYES: [Vec3; 14] = [
    Vec3::new(0.0, 0.8, 0.05),
    Vec3::new(0.55, 0.6, 0.0),
    Vec3::new(-0.55, 0.6, 0.0),
    Vec3::new(0.0, 0.6, 0.55),
    Vec3::new(0.0, 0.6, -0.55),
    Vec3::new(0.4, 0.5, 0.45),
    Vec3::new(-0.4, 0.5, -0.45),
    Vec3::new(0.9, 0.15, 0.0),
    Vec3::new(-0.9, 0.15, 0.0),
    Vec3::new(0.0, 0.2, 1.0),
    Vec3::new(0.0, -0.6, 0.05),
    Vec3::new(0.55, -0.45, 0.0),
    Vec3::new(-0.55, -0.45, 0.0),
    Vec3::new(0.0, -0.45, 0.6),
];

/// Where the taken-off parts are laid out, in the van's frame.
fn spot(n: usize) -> Vec3 {
    Vec3::new(-2.0 - 0.5 * (n % 4) as f32, 0.0, -1.8 + 0.5 * (n / 4) as f32)
}

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !game.registry.vehicle_ready || !game.wiring.spawned || now < 22.0 {
        probe.since = now;
        return;
    }
    let Ok(van) = game.van.single().copied() else { return };
    let waited = now - probe.since;
    probe.frames += 1;
    if probe.harness.is_none() {
        probe.harness = Some(game.harness.clone());
    }
    let Some(step) = probe.steps.pop_front() else {
        exit.write(AppExit::Success);
        return;
    };
    // `Some` keeps the step for the next frame.
    let again: Option<Step> = match step {
        Step::Wait(s) => (waited < s).then_some(Step::Wait(s)),
        Step::CoverOff => {
            let cover = game.part("Part_Body_EngineDoghouse");
            let at = Transform::from_translation(van.transform_point(Vec3::new(3.2, 0.6, 1.0)));
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            detach_part(&mut commands, world, &game.hulls, cover, at, true);
            let_go(&mut commands, cover, at);
            None
        }
        Step::Round => {
            let left = game.engine_on_van();
            if left.is_empty() || probe.off.len() == probe.off_at_round {
                if left.is_empty() {
                    println!("QA strip: all {} engine parts are off", probe.off.len());
                } else {
                    println!("QA strip STUCK with {} on: {left:?}", left.len());
                }
                probe.steps.push_back(Step::Stripped);
            } else {
                probe.off_at_round = probe.off.len();
                for name in left {
                    let part = game.part(&name);
                    if name == DIPSTICK {
                        probe.steps.push_back(Step::Reach(What::Dipstick, 0));
                    } else {
                        let required = game.parts.get(part).map(|p| p.required_bolts.clone()).unwrap_or_default();
                        let bolts = blocking_bolts_for_part(&name, &required, &game.bolts.as_readonly(), &game.registry);
                        for bolt in bolts {
                            probe.steps.push_back(Step::Reach(What::Bolt(bolt), 0));
                        }
                        probe.steps.push_back(Step::Reach(What::Part(part), 0));
                    }
                    let tool = if name.contains("SparkPlug_") {
                        Some("Tool_SparkPlugWrench")
                    } else {
                        (name == "Part_UMZ417_OilFilter_Cartridge").then_some("Tool_OilFilterWrench")
                    };
                    if let Some(tool) = tool {
                        probe.steps.push_back(Step::Equip(tool));
                        probe.steps.push_back(Step::Reach(What::Part(part), 0));
                        probe.steps.push_back(Step::Unscrew(name.clone()));
                        probe.steps.push_back(Step::Reach(What::Part(part), 0));
                    }
                    probe.steps.push_back(Step::Take(name, true));
                }
                probe.steps.push_back(Step::Round);
            }
            None
        }
        Step::Reach(what, tried) => {
            let Some(entity) = game.entity(&what) else {
                println!("QA reach {what:?}: there is no such thing");
                probe.reached = false;
                return;
            };
            let marks = game.marks(entity);
            let near = EYES.len() * marks.len();
            let tries = near + DENSE * marks.len();
            if tried == 0 {
                probe.seen.clear();
                probe.wire = None;
            }
            if tried >= tries && matches!(what, What::Part(_)) && probe.wire.is_some() && probe.pulled < 8 {
                // A lead is in the way: pull it, lay it down and look again.
                let wire = probe.wire.take().unwrap();
                println!("QA pulling a wire to get at {what:?}");
                probe.pulled += 1;
                for step in [Step::Reach(what.clone(), 0), Step::Dump(56), Step::Click, Step::Reach(What::Node(wire), 0)] {
                    probe.steps.push_front(step);
                }
                None
            } else if tried >= tries {
                probe.pulled = 0;
                let (mut on, mut off) = (0, 0);
                let mut stack = vec![entity];
                while let Some(e) = stack.pop() {
                    on += usize::from(game.boxes.get(e).is_ok());
                    off += usize::from(game.off_colliders.get(e).is_ok());
                    stack.extend(game.children.get(e).into_iter().flat_map(|c| c.iter()));
                }
                println!("QA   it has {on} colliders on, {off} off; the crosshair said: {:?}", probe.seen);
                let name = match &what {
                    What::Part(_) | What::Dipstick | What::Node(_) => "part".to_owned(),
                    What::Socket(n) => format!("socket of {n}"),
                    What::Bolt(b) => game.bolts.get(*b).map_or_else(|_| "bolt".to_owned(), |(b, _)| b.name.clone()),
                };
                println!(
                    "QA UNREACHABLE {name} {:?}: the crosshair last said '{}' | {}",
                    what, EN.format(&game.target.title), lines(&game.target)
                );
                probe.reached = false;
                None
            } else {
                // The handful of natural viewpoints first, then every direction.
                let (mark, offset) = if tried < near {
                    (marks[tried / EYES.len()], EYES[tried % EYES.len()])
                } else {
                    let k = (tried - near) % DENSE;
                    (marks[(tried - near) / DENSE], dense(k))
                };
                let eye = mark + van.rotation() * offset;
                probe.view = Some((eye, mark));
                // Two physics steps, so the ray has met the new view.
                if probe.frames < 4 || waited < 0.035 {
                    probe.steps.push_front(Step::Reach(what, tried));
                    return;
                }
                probe.frames = 0;
                if !probe.seen.contains(&EN.format(&game.target.title)) {
                    let title = EN.format(&game.target.title);
                    probe.seen.push(title);
                }
                let one_wire = game.held.held.is_none()
                    && game.target.kind == InteractKind::Connector
                    && game.target.entity.and_then(|e| game.conns.get(e).ok()).is_some_and(|c| game.harness.ends_at(&c.name).count() == 1);
                if one_wire && probe.wire.is_none() {
                    probe.wire = game.target.entity;
                }
                if game.target.entity == Some(entity) {
                    if tried >= near {
                        println!("QA   found {what:?} only from offset {offset:.2} of mark {mark:.2}");
                    }
                    probe.reached = true;
                    if matches!(what, What::Part(_)) {
                        probe.pulled = 0;
                    }
                    // A bolt that was found is slackened here.
                    if let What::Bolt(b) = what
                        && let Ok((mut bolt, _)) = game.bolts.get_mut(b)
                    {
                        bolt.tightness = 0.0;
                    }
                    None
                } else {
                    probe.steps.push_front(Step::Reach(what, tried + 1));
                    probe.since = now;
                    return;
                }
            }
        }
        Step::Take(name, lay_out) => {
            if waited < 0.05 {
                Some(Step::Take(name, lay_out))
            } else if waited < 0.1 && probe.reached && !game.holding(&name) {
                if name == DIPSTICK {
                    probe.shift = true;
                } else {
                    probe.click = true;
                }
                probe.since = now - 0.1;
                Some(Step::Take(name, lay_out))
            } else if waited < 0.6 {
                Some(Step::Take(name, lay_out))
            } else {
                if game.holding(&name) {
                    if lay_out {
                        println!("QA took {name}");
                        probe.off.push(name);
                        let n = probe.off.len() - 1;
                        probe.steps.push_front(Step::Dump(n));
                    }
                } else {
                    println!("QA refused {name} (reached {}): {}", probe.reached, en(game.hands.toast.as_ref()));
                }
                None
            }
        }
        Step::Unscrew(name) => {
            if waited < 0.05 {
                probe.click = probe.reached;
                probe.since = now - 0.05;
                Some(Step::Unscrew(name))
            } else if waited < 0.8 {
                Some(Step::Unscrew(name))
            } else {
                println!("QA unscrewed {name}: off {}, {}", !game.installed(&name), en(game.hands.toast.as_ref()));
                // The tool goes down before the part is picked up.
                if game.hands.main_hand.is_some() && !game.holding(&name) {
                    probe.steps.push_front(Step::Dump(60));
                }
                None
            }
        }
        Step::Equip(tool) => {
            let found = game.items.iter().find(|i| i.1.as_str() == tool).map(|i| i.0);
            match found {
                Some(e) => {
                    probe.steps.push_front(Step::Click);
                    probe.steps.push_front(Step::Reach(What::Node(e), 0));
                }
                None => println!("QA there is no {tool}"),
            }
            None
        }
        Step::Reconnect => {
            let was = probe.harness.clone().unwrap_or_default();
            for (plug, at) in game.plugs.iter() {
                let loose = game.harness.at(at.cable, at.end).is_none();
                if let (true, Some(terminal)) = (loose, was.at(at.cable, at.end))
                    && let Some(&node) = game.registry.connectors_by_name.get(terminal)
                {
                    for step in [Step::Leads, Step::Click, Step::Reach(What::Node(node), 0), Step::Wait(0.5), Step::Click, Step::Reach(What::Node(plug), 0)] {
                        probe.steps.push_front(step);
                    }
                }
            }
            let loose = game
                .plugs
                .iter()
                .filter(|(_, p)| game.harness.at(p.cable, p.end).is_none() && was.at(p.cable, p.end).is_some())
                .count();
            println!("QA {loose} lead ends to push back on");
            None
        }
        Step::Pull(terminal) => {
            match game.registry.connectors_by_name.get(terminal) {
                Some(&node) => {
                    for step in [Step::Dump(56), Step::Click, Step::Reach(What::Node(node), 0)] {
                        probe.steps.push_front(step);
                    }
                }
                None => println!("QA there is no {terminal}"),
            }
            None
        }
        Step::Plugs(plugs) => {
            let mut steps = Vec::new();
            let name = |i: u8| format!("Part_UMZ417_SparkPlug_{i}");
            for &i in plugs {
                let part = game.part(&name(i));
                steps.push(Step::Pull(if i == 3 { "Conn_SparkPlug_3" } else { "Conn_SparkPlug_4" }));
                steps.extend([Step::Reach(What::Part(part), 0), Step::Equip("Tool_SparkPlugWrench")]);
                steps.extend([Step::Reach(What::Part(part), 0), Step::Unscrew(name(i)), Step::Reach(What::Part(part), 0)]);
                steps.push(Step::Take(name(i), true));
            }
            steps.push(Step::Leads);
            for &i in plugs.iter().rev() {
                let part = game.part(&name(i));
                steps.extend([Step::Reach(What::Part(part), 0), Step::Take(name(i), false)]);
                steps.extend([Step::Put(name(i)), Step::Tighten(name(i)), Step::Leads]);
            }
            steps.extend([Step::Reconnect, Step::Wait(1.0), Step::Leads]);
            for step in steps.into_iter().rev() {
                probe.steps.push_front(step);
            }
            None
        }
        Step::Leads => {
            let was = probe.harness.clone().unwrap_or_default();
            let mut loose: Vec<String> = game
                .plugs
                .iter()
                .filter(|(_, p)| game.harness.at(p.cable, p.end).is_none())
                .filter_map(|(_, p)| was.at(p.cable, p.end).map(str::to_owned))
                .collect();
            loose.sort();
            println!(
                "QA leads: {} ends off {loose:?}, {} cylinders without spark, air filter {:.2}, '{}'",
                loose.len(),
                game.sim.misfire_count,
                game.sim.air_filter_ok,
                en(game.hands.toast.as_ref())
            );
            for i in 1..=4 {
                let part = game.part(&format!("Part_UMZ417_SparkPlug_{i}"));
                let fitted = game.parts.get(part).is_ok_and(|p| p.installed);
                let condition = game.conditions.get(part).map(|c| c.condition);
                let lead = game.harness.made(&format!("Conn_Dist_{i}"), &format!("Conn_SparkPlug_{i}"));
                println!("QA   cylinder {i}: plug fitted {fitted}, condition {condition:?}, lead {lead}");
            }
            let moved: Vec<String> = game
                .plugs
                .iter()
                .filter_map(|(_, p)| {
                    let (now, then) = (game.harness.at(p.cable, p.end)?, was.at(p.cable, p.end));
                    (Some(now) != then).then(|| format!("{then:?} -> {now}"))
                })
                .collect();
            println!("QA   ends on another terminal: {moved:?}");
            None
        }
        Step::Dump(n) => {
            let at = van.transform_point(spot(n));
            probe.view = Some((at + Vec3::Y * 1.5 + van.rotation() * Vec3::new(0.35, 0.0, 0.0), at));
            if waited < 0.6 {
                Some(Step::Dump(n))
            } else {
                probe.drop = true;
                probe.steps.push_front(Step::Wait(0.8));
                None
            }
        }
        Step::Stripped => {
            probe.steps.push_back(Step::Wait(1.0));
            probe.steps.push_back(Step::Shot("engine_stripped"));
            // The picture is taken as the next frame is drawn: keep looking at it until then.
            probe.steps.push_back(Step::Wait(0.5));
            probe.steps.push_back(Step::Shot("parts_laid_out"));
            probe.steps.push_back(Step::Wait(0.5));
            for name in probe.off.clone().into_iter().rev() {
                let part = game.part(&name);
                probe.steps.push_back(Step::Reach(What::Part(part), 0));
                probe.steps.push_back(Step::Take(name.clone(), false));
                probe.steps.push_back(Step::Put(name.clone()));
                probe.steps.push_back(Step::Tighten(name));
            }
            probe.steps.push_back(Step::Reconnect);
            probe.steps.push_back(Step::Wait(1.0));
            probe.steps.push_back(Step::Leads);
            probe.steps.push_back(Step::Shot("engine_refitted"));
            probe.steps.push_back(Step::Start(0.0));
            probe.steps.push_back(Step::Exit);
            None
        }
        Step::Put(name) => {
            let what = What::Socket(name.clone());
            if !game.holding(&name) {
                println!("QA cannot fit {name}: not in the hand");
                None
            } else {
                probe.steps.push_front(Step::Click);
                probe.steps.push_front(Step::Reach(what, 0));
                None
            }
        }
        Step::Click => {
            if waited < 0.05 {
                probe.click = probe.reached;
                probe.since = now - 0.05;
                Some(Step::Click)
            } else {
                (waited < 0.4).then_some(Step::Click)
            }
        }
        Step::Tighten(name) => {
            if waited < 0.5 {
                Some(Step::Tighten(name))
            } else {
                if game.installed(&name) {
                    let required = game.parts.get(game.part(&name)).map(|p| p.required_bolts.clone()).unwrap_or_default();
                    for b in required {
                        if let Ok((mut bolt, _)) = game.bolts.get_mut(b) {
                            (bolt.occupied, bolt.tightness) = (true, 1.0);
                        }
                    }
                    println!("QA fitted {name}: {}", en(game.hands.toast.as_ref()));
                } else {
                    println!("QA NOT fitted {name}: {}", en(game.hands.toast.as_ref()));
                    if game.holding(&name) {
                        probe.steps.push_front(Step::Dump(48));
                    }
                }
                None
            }
        }
        Step::Start(since) => {
            // As in the game: from the seat, I for the ignition and X held for the starter.
            let first = since == 0.0;
            let since = if first { now } else { since };
            game.sim.driving_mode = true;
            game.sim.choke = 1.0;
            let t = now - since;
            if !first && !game.sim.ignition_on && t < 0.3 {
                probe.tap_ignition = true;
            }
            probe.starter = (0.5..3.5).contains(&t);
            if t.floor() != (t - time.delta_secs()).floor() {
                println!(
                    "QA   starting {t:.0} s: running {}, rpm {:.0}, ignition {}, blocker '{}'",
                    game.sim.running, game.sim.rpm, game.sim.ignition_on, en(game.sim.missing_reason.as_ref())
                );
            }
            if t < 6.0 {
                Some(Step::Start(since))
            } else {
                println!(
                    "QA start: running {}, rpm {:.0}, blocker '{}', battery {:.1} V",
                    game.sim.running, game.sim.rpm, en(game.sim.missing_reason.as_ref()), game.sim.battery_volts
                );
                probe.starter = false;
                probe.tap_ignition = true;
                game.sim.driving_mode = false;
                None
            }
        }
        Step::Shot(name) => {
            if waited < 0.3 {
                let (eye, at) = if name == "parts_laid_out" {
                    (van.transform_point(Vec3::new(0.4, 3.0, 0.0)), van.transform_point(Vec3::new(-2.8, 0.0, -0.6)))
                } else {
                    (van.transform_point(Vec3::new(-0.75, 1.95, 0.55)), van.transform_point(Vec3::new(0.0, 0.75, 1.15)))
                };
                probe.view = Some((eye, at));
            }
            if waited < 0.6 {
                Some(Step::Shot(name))
            } else {
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
                None
            }
        }
        Step::Exit => {
            exit.write(AppExit::Success);
            return;
        }
    };
    match again {
        Some(step) => probe.steps.push_front(step),
        None => {
            probe.since = now;
            probe.frames = 0;
        }
    }
}
