//! Runs the real game for what Phase 5 promises of hands and storage, with the real crosshair, clicks
//! and keys: a 13 mm wrench slips on a 17 mm bolt, a toolbox full of tools rides in the van over the
//! road, nothing packed takes the crosshair, and what is held or set down does not pass a wall.
//!
//! `cargo run --example qa_storage -- OUT_DIR`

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
use my_golf_4_car::bukhanka::assets::{BoltSocket, BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::cargo::CargoLocked;
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::drivetrain::DrivetrainState;
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::environment::terrain_height_at;
use my_golf_4_car::bukhanka::flexible_wiring::FlexibleWiringState;
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractionTarget, PhysicalItem, SimLayer, StorageContainer};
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

const TOOLBOX: &str = "Tool_Toolbox_Metal";
const BAG: &str = "Item_Backpack_Canvas";
/// The four lanes and the four places of the tray.
const PACKED: [&str; 8] = [
    "Tool_Wrench_10mm",
    "Tool_Wrench_13mm",
    "Tool_Wrench_17mm",
    "Tool_Wrench_19mm",
    "Tool_Socket_10mm",
    "Tool_Socket_13mm",
    "Tool_Socket_17mm",
    "Tool_Socket_19mm",
];
/// Things taken up to a wall: the longest and the bulkiest there are to hold.
const AT_THE_WALL: [&str; 4] = ["Item_Jerrycan_20L", "Tool_FloorJack_Trolley", "Part_Drive_RearDriveshaft", "Part_Body_Door_FR"];
/// Directions a thing is looked at from.
const DIRECTIONS: usize = 120;

fn around(k: usize) -> Vec3 {
    let y = 1.0 - 2.0 * (k as f32 + 0.5) / DIRECTIONS as f32;
    let turn = k as f32 * 2.399_963;
    let flat = (1.0 - y * y).sqrt();
    Vec3::new(flat * turn.cos(), y, flat * turn.sin()) * if k.is_multiple_of(2) { 0.55 } else { 1.0 }
}

#[derive(Clone, Copy, Debug)]
enum What {
    /// An item by node name, or a part by name.
    Named(&'static str),
    /// The lid of a container.
    Lid(&'static str),
    Entity(Entity),
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Wait(f32),
    CoverOff,
    Reach(What, usize),
    Click,
    Press(KeyCode),
    FindBolt(usize),
    Slip(Entity, f32),
    Stored(&'static str),
    /// Looks at a container from every side and counts what the crosshair names.
    Sweep(&'static str, usize, usize),
    IntoBay(&'static str),
    AwaitLock(&'static str, f32),
    ToRoad,
    Drive(f32),
    Rode(&'static str),
    Detach(&'static str),
    /// At the wall, turned this many degrees off it, the eye this far from its face.
    FaceWall(f32, f32),
    /// In the cargo bay, looking aslant and down.
    InVan,
    /// How high what is held or set down in the van reaches over its ceiling.
    Under(&'static str, &'static str),
    Clear(&'static str, &'static str),
    Worn(&'static str),
    Shot(&'static str),
    Exit,
}

fn script() -> VecDeque<Step> {
    use Step::*;
    use What::*;
    let mut s = vec![CoverOff, Wait(2.0), Reach(Named("Tool_Wrench_13mm"), 0), Click, Wait(0.6), FindBolt(0)];
    s.extend([Press(KeyCode::KeyQ), Wait(1.0)]);
    s.extend([Reach(Lid(TOOLBOX), 0), Click, Wait(1.0), Stored(TOOLBOX)]);
    for tool in PACKED {
        s.extend([Reach(Named(tool), 0), Click, Wait(0.4), Reach(Named(TOOLBOX), 0), Press(KeyCode::KeyF), Wait(0.6)]);
    }
    s.extend([Stored(TOOLBOX), Shot("toolbox_full"), Sweep(TOOLBOX, 0, 0)]);
    s.extend([Reach(Lid(TOOLBOX), 0), Click, Wait(1.0), Sweep(TOOLBOX, 0, 0)]);
    s.extend([IntoBay(TOOLBOX), AwaitLock(TOOLBOX, 0.0), Shot("toolbox_in_bay"), Wait(0.5), ToRoad, Wait(4.0), Drive(0.0), Rode(TOOLBOX)]);
    // The backpack: two things in, on the back, off again.
    s.extend([Reach(Lid(BAG), 0), Click, Wait(1.0)]);
    for thing in ["Tool_Pliers", "Item_Rag"] {
        s.extend([Reach(Named(thing), 0), Click, Wait(0.4), Reach(Named(BAG), 0), Press(KeyCode::KeyF), Wait(0.6)]);
    }
    s.extend([Stored(BAG), Shot("backpack_full"), Reach(Named(BAG), 0), Press(KeyCode::KeyB), Wait(1.0), Worn(BAG)]);
    s.extend([Press(KeyCode::KeyB), Wait(1.5), Worn(BAG), Stored(BAG)]);
    // Walls.
    s.extend([Press(KeyCode::KeyQ), Wait(1.0)]);
    for thing in AT_THE_WALL {
        if thing.starts_with("Part_") {
            s.extend([Detach(thing), Wait(3.0)]);
        }
        s.extend([Reach(Named(thing), 0), Click, Wait(0.6), FaceWall(0.0, 0.45), Wait(1.0), Clear(thing, "held")]);
        s.extend([FaceWall(35.0, 0.5), Wait(1.0), Clear(thing, "held aslant"), Shot("at_the_wall"), Wait(0.5)]);
        s.extend([FaceWall(0.0, 0.45), Wait(0.5), Press(KeyCode::KeyQ), Wait(2.5), Clear(thing, "set down")]);
    }
    for thing in ["Part_Drive_RearDriveshaft", "Item_Jerrycan_20L", "Part_Body_Door_FR", "Part_Body_Bumper_Front"] {
        if thing == "Part_Body_Bumper_Front" {
            s.extend([Detach(thing), Wait(3.0)]);
        }
        s.extend([Reach(Named(thing), 0), Click, Wait(0.6), InVan, Wait(1.0), Under(thing, "held"), Shot("held_in_van"), Wait(0.5)]);
        s.extend([Press(KeyCode::KeyQ), Wait(2.5), Under(thing, "set down")]);
    }
    s.push(Exit);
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
    reached: bool,
    driving: bool,
    carried: Vec3,
    /// The wall's face and the way into it.
    wall: (Vec3, Dir3),
    top_speed: f32,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            steps: script(),
            since: 0.0,
            frames: 0,
            out,
            view: None,
            click: false,
            press: None,
            reached: false,
            driving: false,
            carried: Vec3::ZERO,
            wall: (Vec3::ZERO, Dir3::X),
            top_speed: 0.0,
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

/// The road's centre line, as in `terrain_height_at`.
fn road(z: f32) -> f32 {
    ((z - 12.0) * 0.055).sin() * 6.5
}

/// The game hears only what the probe presses.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<LookCaptureState>,
    mut probe: ResMut<Probe>,
    drive: Res<DrivetrainState>,
    van: Query<(&Position, &Rotation, &LinearVelocity), With<BukhankaRoot>>,
) {
    keys.reset_all();
    mouse.reset_all();
    capture.captured = true;
    if std::mem::take(&mut probe.click) {
        mouse.press(MouseButton::Left);
    }
    if let Some(key) = probe.press.take() {
        keys.press(key);
    }
    if !probe.driving {
        return;
    }
    let Ok((at, turn, linear)) = van.single() else { return };
    // Off the throttle as soon as the wheels run ahead of the van.
    let spin = drive.wheels.iter().map(|w| w.omega.abs() * 0.372).fold(0.0, f32::max) - linear.0.length();
    if spin < 1.2 {
        keys.press(KeyCode::KeyW);
    }
    let ahead = Vec3::new(road(at.0.z + 6.0), at.0.y, at.0.z + 6.0);
    let off = (turn.0.inverse() * (ahead - at.0)).x;
    if off > 0.3 {
        keys.press(KeyCode::KeyA);
    } else if off < -0.3 {
        keys.press(KeyCode::KeyD);
    }
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    target: Res<'w, InteractionTarget>,
    hands: Res<'w, HandsState>,
    wiring: Res<'w, FlexibleWiringState>,
    spatial: SpatialQuery<'w, 's>,
    van: Query<'w, 's, (Entity, &'static Position, &'static Rotation, &'static LinearVelocity), With<BukhankaRoot>>,
    nodes: Query<'w, 's, &'static GlobalTransform>,
    boxes: Query<'w, 's, &'static ColliderAabb, Without<ColliderDisabled>>,
    shapes: Query<'w, 's, &'static Collider>,
    off: Query<'w, 's, (), With<ColliderDisabled>>,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    items: Query<'w, 's, (Entity, &'static Name, &'static PhysicalItem)>,
    stores: Query<'w, 's, &'static StorageContainer>,
    locked: Query<'w, 's, &'static CargoLocked>,
    bolts: Query<'w, 's, (Entity, &'static BoltSocket)>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    state: Query<
        'w,
        's,
        (
            Option<&'static RigidBody>,
            Option<&'static LinearVelocity>,
            Has<Sensor>,
            Has<Mass>,
            Has<CenterOfMass>,
            Has<AngularInertia>,
            Has<Sleeping>,
        ),
    >,
    hulls: HullSources<'w, 's>,
}

impl Game<'_, '_> {
    fn named(&self, name: &str) -> Option<Entity> {
        self.registry.parts_by_name.get(name).copied().or_else(|| self.items.iter().find(|i| i.1.as_str() == name).map(|i| i.0))
    }

    fn lid(&self, container: &str) -> Option<Entity> {
        let mut stack = vec![self.named(container)?];
        while let Some(e) = stack.pop() {
            if self.names.get(e).is_ok_and(|n| n.ends_with("_Lid") || n.ends_with("_Flap")) {
                return Some(e);
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        None
    }

    fn entity(&self, what: What) -> Option<Entity> {
        match what {
            What::Named(n) => self.named(n),
            What::Lid(n) => self.lid(n),
            What::Entity(e) => Some(e),
        }
    }

    /// The middle of what can be aimed at, under this entity.
    fn mark(&self, entity: Entity) -> Vec3 {
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            if let Ok(aabb) = self.boxes.get(e) {
                return (aabb.min + aabb.max) / 2.0;
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        self.nodes.get(entity).map_or(Vec3::ZERO, GlobalTransform::translation)
    }

    fn name(&self, entity: Option<Entity>) -> String {
        entity.and_then(|e| self.names.get(e).ok()).map_or_else(|| "nothing".to_owned(), |n| n.to_string())
    }

    /// How far a thing reaches past a wall's face along `into`, from the colliders it has.
    fn past(&self, entity: Entity, face: Vec3, into: Dir3) -> f32 {
        let mut far = f32::NEG_INFINITY;
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            // Proxies under it that are switched off are not what is drawn.
            let solid = e == entity || self.off.get(e).is_err();
            if solid && let (Ok(shape), Ok(at)) = (self.shapes.get(e), self.nodes.get(e)) {
                let at = at.compute_transform();
                let aabb = shape.aabb(at.translation, at.rotation, 0.0);
                let corner = Vec3::select(into.cmpgt(Vec3::ZERO), aabb.max, aabb.min);
                let reach = (corner - face).dot(*into);
                if reach > -0.05 {
                    println!("QA   collider of {} reaches {reach:+.3}", self.name(Some(e)));
                }
                far = far.max(reach);
            }
            stack.extend(self.children.get(e).into_iter().flat_map(|c| c.iter()));
        }
        far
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
        Step::Wait(s) => (waited < s).then_some(Step::Wait(s)),
        Step::CoverOff => {
            let Ok((_, at, turn, _)) = game.van.single() else { return };
            let cover = game.registry.parts_by_name["Part_Body_EngineDoghouse"];
            let spot = Transform::from_translation(at.0 + turn.0 * Vec3::new(-4.0, 0.6, -1.0));
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            detach_part(&mut commands, world, &game.hulls, cover, spot, true);
            let_go(&mut commands, cover, spot);
            None
        }
        Step::Reach(what, tried) => match game.entity(what) {
            None => {
                println!("QA there is no {what:?}");
                probe.reached = false;
                None
            }
            Some(entity) => {
                let mark = game.mark(entity);
                // Down on it from in front first, as someone standing by would.
                let eye = if tried == 0 { mark + Vec3::new(0.0, 0.6, 0.45) } else { mark + around(tried - 1) };
                probe.view = Some((eye, mark));
                // Two physics steps, so the ray has met the new view.
                if probe.frames < 4 || waited < 0.035 {
                    probe.steps.push_front(step);
                    return;
                }
                probe.frames = 0;
                // Any part of a container counts for it: its lid, its body.
                let mut hit = game.target.entity == Some(entity);
                let mut stack = vec![entity];
                while let Some(e) = stack.pop() {
                    hit |= game.target.entity == Some(e);
                    stack.extend(game.children.get(e).into_iter().flat_map(|c| c.iter()));
                }
                // A click on the lid opens it; packing wants the lid or the body, taking up wants the body.
                if hit {
                    probe.reached = true;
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
        Step::Press(key) => {
            probe.press = Some(key);
            None
        }
        Step::FindBolt(n) => {
            let mut bolts: Vec<(String, Entity)> =
                game.bolts.iter().filter(|b| b.1.wrench_mm == 17 && b.1.is_wheel_lug.is_none()).map(|b| (b.1.name.clone(), b.0)).collect();
            bolts.sort();
            match bolts.get(n) {
                Some(&(_, bolt)) if game.off.get(bolt).is_err() => {
                    for next in [Step::Slip(bolt, 0.0), Step::Reach(What::Entity(bolt), 0)] {
                        probe.steps.push_front(next);
                    }
                }
                Some(_) => probe.steps.push_front(Step::FindBolt(n + 1)),
                None => println!("QA slip: no 17 mm bolt could be reached"),
            }
            None
        }
        Step::Slip(bolt, before) => {
            let tightness = game.bolts.get(bolt).map_or(0.0, |b| b.1.tightness);
            if !probe.reached {
                let mut names: Vec<(String, Entity)> =
                    game.bolts.iter().filter(|b| b.1.wrench_mm == 17 && b.1.is_wheel_lug.is_none()).map(|b| (b.1.name.clone(), b.0)).collect();
                names.sort();
                let n = names.iter().position(|b| b.1 == bolt).unwrap_or(0);
                probe.steps.push_front(Step::FindBolt(n + 1));
                None
            } else if before == 0.0 {
                probe.click = true;
                Some(Step::Slip(bolt, tightness.max(0.001)))
            } else if waited < 0.5 {
                Some(Step::Slip(bolt, before))
            } else {
                println!(
                    "QA slip: {} in hand on {}: '{}', tightness {before:.2} -> {tightness:.2}",
                    game.name(game.hands.main_hand),
                    game.bolts.get(bolt).map_or("?", |b| b.1.name.as_str()),
                    en(game.hands.toast.as_ref())
                );
                None
            }
        }
        Step::Stored(container) => {
            let held = game.name(game.hands.main_hand);
            match game.named(container).and_then(|e| game.stores.get(e).ok()) {
                Some(store) => {
                    let inside: Vec<String> = store.stored_items.iter().map(|&e| game.name(Some(e))).collect();
                    let live = store.stored_items.iter().filter(|&&e| game.off.get(e).is_err()).count();
                    println!(
                        "QA {container}: {} inside ({live} with live colliders), hand {held}, '{}': {inside:?}",
                        inside.len(),
                        en(game.hands.toast.as_ref())
                    );
                }
                None => println!("QA there is no {container}"),
            }
            None
        }
        Step::Sweep(container, k, packed) => {
            let Some(entity) = game.named(container) else { return };
            let store = game.stores.get(entity).map(|s| s.stored_items.clone()).unwrap_or_default();
            let mark = game.mark(entity);
            probe.view = Some((mark + around(k), mark));
            if probe.frames < 4 || waited < 0.035 {
                probe.steps.push_front(step);
                return;
            }
            probe.frames = 0;
            let hit = usize::from(game.target.entity.is_some_and(|t| store.contains(&t)));
            if k + 1 < DIRECTIONS {
                probe.since = now;
                probe.steps.push_front(Step::Sweep(container, k + 1, packed + hit));
                return;
            }
            println!("QA sweep of {container}: {} of {DIRECTIONS} views named a packed thing", packed + hit);
            None
        }
        Step::IntoBay(container) => {
            let Ok((_, at, turn, _)) = game.van.single() else { return };
            let spot = Transform::from_translation(at.0 + turn.0 * Vec3::new(0.40, 0.95, -1.2)).with_rotation(turn.0);
            if let Some(e) = game.named(container) {
                let_go(&mut commands, e, spot);
            }
            None
        }
        Step::AwaitLock(container, since) => {
            let since = if since == 0.0 { now } else { since };
            // From inside the van, down on it.
            if let (Some(e), Ok((_, at, turn, _))) = (game.named(container), game.van.single()) {
                probe.view = Some((at.0 + turn.0 * Vec3::new(-0.2, 1.75, -0.35), game.mark(e)));
            }
            // How still it lies, and what it lies against, once a second.
            if (now - since).floor() != (now - since - time.delta_secs()).floor()
                && let Some(e) = game.named(container)
                && let (Ok((_, velocity, ..)), Ok(at), Ok((_, van_at, turn, van_v))) =
                    (game.state.get(e), game.nodes.get(e), game.van.single())
            {
                println!(
                    "QA   {:.0} s: y {:.4}, v {:.3}, van v {:.3}, van y {:.4}",
                    now - since,
                    (turn.0.inverse() * (at.translation() - van_at.0)).y,
                    velocity.map_or(Vec3::ZERO, |v| v.0),
                    van_v.0,
                    van_at.0.y
                );
            }
            match game.named(container).and_then(|e| game.locked.get(e).ok()) {
                Some(locked) => {
                    println!("QA {container} locked in the bay {:.1} s after release, at {:.3}", now - since, locked.local.translation);
                    probe.carried = locked.local.translation;
                    None
                }
                None if now - since < 8.0 => Some(Step::AwaitLock(container, since)),
                None => {
                    if let (Some(e), Ok((_, at, turn, _))) = (game.named(container), game.van.single())
                        && let Ok(thing) = game.nodes.get(e)
                    {
                        println!("QA   it lies at {:.3} in the van", turn.0.inverse() * (thing.translation() - at.0));
                        if let Ok((body, velocity, sensor, mass, com, inertia, asleep)) = game.state.get(e) {
                            println!(
                                "QA   body {body:?}, velocity {:?}, sensor {sensor}, mass {mass} {com} {inertia}, asleep {asleep}",
                                velocity.map(|v| v.0)
                            );
                        }
                    }
                    println!("QA FAIL {container} never locked");
                    None
                }
            }
        }
        Step::ToRoad => {
            let Ok((root, ..)) = game.van.single() else { return };
            commands.entity(root).insert((
                Position(Vec3::new(road(28.0), terrain_height_at(road(28.0), 28.0) + 0.15, 28.0)),
                Rotation(Quat::from_rotation_y((road(28.5) - road(27.5)).atan())),
                LinearVelocity(Vec3::ZERO),
                AngularVelocity(Vec3::ZERO),
            ));
            game.sim.handbrake = true;
            None
        }
        Step::Drive(since) => {
            let first = since == 0.0;
            let since = if first { now } else { since };
            let Ok((root, _, turn, linear)) = game.van.single() else { return };
            let linear = *linear;
            if first {
                game.sim.gear = 1;
                game.sim.handbrake = false;
                commands.entity(root).insert(LinearVelocity(turn.0 * Vec3::Z * 6.0));
            }
            game.sim.driving_mode = true;
            game.sim.ignition_on = true;
            if !game.sim.running {
                game.sim.running = true;
                game.sim.rpm = 900.0;
            }
            probe.driving = true;
            probe.top_speed = probe.top_speed.max(linear.0.length());
            if now - since < 10.0 {
                Some(Step::Drive(since))
            } else {
                probe.driving = false;
                game.sim.driving_mode = false;
                game.sim.handbrake = true;
                None
            }
        }
        Step::Rode(container) => {
            let Ok((_, at, ..)) = game.van.single() else { return };
            println!("QA drove: van now at z {:.1}, top speed {:.1} m/s", at.0.z, probe.top_speed);
            match game.named(container).and_then(|e| Some((game.locked.get(e).ok()?, game.stores.get(e).ok()?))) {
                Some((locked, store)) => println!(
                    "QA {container} rode along: moved {:.4} m in the van, {} things still in it",
                    (locked.local.translation - probe.carried).length(),
                    store.stored_items.len()
                ),
                None => println!("QA FAIL {container} came loose"),
            }
            None
        }
        Step::Detach(name) => {
            let Some(part) = game.registry.parts_by_name.get(name).copied() else { return };
            // Onto the garage floor, clear of everything.
            let spot = Transform::from_xyz(3.5, 0.4, -2.0);
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            detach_part(&mut commands, world, &game.hulls, part, spot, true);
            let_go(&mut commands, part, spot);
            None
        }
        Step::InVan => {
            let Ok((_, at, rot, ..)) = game.van.single() else { return };
            let eye = at.0 + rot.0 * Vec3::new(0.15, 1.9, -0.9);
            probe.view = Some((eye, eye + rot.0 * Vec3::new(0.5, -0.35, -0.8)));
            None
        }
        Step::Under(thing, how) => {
            let Ok((_, at, rot, ..)) = game.van.single() else { return };
            let (ceiling, up) = (at.0 + rot.0 * Vec3::Y * 1.91, Dir3::new(rot.0 * Vec3::Y).unwrap());
            if let Some(entity) = game.named(thing)
                && let (Ok(shape), Ok(node)) = (game.shapes.get(entity), game.nodes.get(entity))
            {
                let node = node.compute_transform();
                let middle = shape.aabb(node.translation, node.rotation, 0.0).center();
                let local = shape.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
                println!("QA   {thing} {how}: middle in the van {:.2}, size {:.2}", rot.0.inverse() * (middle - at.0), local.max - local.min);
            }
            match game.named(thing) {
                Some(entity) => println!(
                    "QA in van, {thing} {how}: reaches {:+.3} m over the ceiling, hand {}",
                    game.past(entity, ceiling, up),
                    game.name(game.hands.main_hand)
                ),
                None => println!("QA there is no {thing}"),
            }
            None
        }
        Step::FaceWall(off, away) => {
            let from = Vec3::new(2.0, 1.55, -3.0);
            let filter = SpatialQueryFilter::from_mask(SimLayer::World);
            match game.spatial.cast_ray(from, Dir3::X, 20.0, true, &filter) {
                Some(hit) => {
                    let face = from + Vec3::X * hit.distance;
                    println!("QA wall at x {:.2}", face.x);
                    probe.wall = (face, Dir3::X);
                    // Nose to the wall, looking a little down.
                    let eye = face - Vec3::X * away;
                    probe.view = Some((eye, eye + Quat::from_rotation_y(off.to_radians()) * Vec3::X * away - Vec3::Y * 0.2));
                }
                None => println!("QA FAIL found no wall"),
            }
            None
        }
        Step::Clear(thing, how) => {
            if let (Some(entity), Some((eye, target))) = (game.named(thing), probe.view)
                && let (Ok(shape), Ok(at)) = (game.shapes.get(entity), game.nodes.get(entity))
            {
                let at = at.compute_transform();
                let middle = shape.aabb(at.translation, at.rotation, 0.0).center();
                println!("QA   {thing} {how}: its middle is {:+.2} m ahead of the eye", (middle - eye).dot((target - eye).normalize()));
            }
            match game.named(thing) {
                Some(entity) => println!(
                    "QA wall, {thing} {how}: reaches {:+.3} m past the face, hand {}",
                    game.past(entity, probe.wall.0, probe.wall.1),
                    game.name(game.hands.main_hand)
                ),
                None => println!("QA there is no {thing}"),
            }
            None
        }
        Step::Worn(container) => {
            let Some(entity) = game.named(container) else { return };
            let worn = game.hands.worn_backpack == Some(entity);
            let inside = game.stores.get(entity).map(|s| s.stored_items.clone()).unwrap_or_default();
            let live = inside.iter().chain([&entity]).filter(|&&e| game.off.get(e).is_err()).count();
            println!("QA backpack {}: {} inside, {live} live colliders among it and them", if worn { "worn" } else { "off" }, inside.len());
            None
        }
        Step::Shot(name) => {
            if waited < 0.5 {
                Some(Step::Shot(name))
            } else {
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
                None
            }
        }
        Step::Exit => (waited < 1.0).then_some(Step::Exit).or_else(|| {
            exit.write(AppExit::Success);
            None
        }),
    };
    match again {
        Some(step) => probe.steps.push_front(step),
        None => probe.since = now,
    }
}
