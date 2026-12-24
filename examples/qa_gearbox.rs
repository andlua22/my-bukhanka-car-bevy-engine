//! Runs the real game and takes the gearbox apart with the real crosshair, clicks and wrench: first
//! gear is taken out, the box is closed without it, it is tried for, and put back.
//!
//! `cargo run --example qa_gearbox -- OUT_DIR`

use std::sync::LazyLock;

use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::window::PresentMode;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::flexible_wiring::FlexibleWiringState;
use my_golf_4_car::bukhanka::gearbox_sim::PartAssemblySocket;
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractionTarget, PhysicalItem};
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

/// Places the eye is tried from, in the van's frame: over the gearbox from the cab, then under it.
const EYES: [Vec3; 12] = [
    Vec3::new(0.45, 1.60, 0.40),
    Vec3::new(-0.45, 1.60, 0.40),
    Vec3::new(0.0, 1.70, -0.10),
    Vec3::new(0.0, 1.70, 0.90),
    Vec3::new(0.55, 1.20, 0.10),
    Vec3::new(-0.55, 1.20, 0.10),
    Vec3::new(0.85, 0.30, 0.20),
    Vec3::new(-0.85, 0.30, 0.20),
    Vec3::new(0.0, 0.10, 0.80),
    Vec3::new(0.0, 0.10, -0.40),
    Vec3::new(0.45, 0.15, 0.20),
    Vec3::new(-0.45, 0.15, 0.20),
];
/// And the places it is tried from around a thing outside the van, from that thing.
const AROUND: [Vec3; 5] = [
    Vec3::new(-0.9, 0.8, 0.0),
    Vec3::new(-0.6, 1.3, 0.3),
    Vec3::new(-0.6, 1.3, -0.3),
    Vec3::new(0.0, 1.4, 0.2),
    Vec3::new(-1.3, 0.3, 0.0),
];
const WRENCH: &str = "Tool_Wrench_13mm";
const COVER: &str = "Part_Drive_Gearbox_TopCover";
const RETAINER: &str = "Part_Drive_Gearbox_FrontRetainer";
const INPUT: &str = "Part_Drive_InputShaft";
const SYNCHRO_A: &str = "Part_Drive_Synchro_1_2";
const SYNCHRO_B: &str = "Part_Drive_Synchro_3_4";
const GEAR: &str = "Part_Drive_Gear_1st";
const GEARS: [&str; 4] = ["Part_Drive_Gear_2nd", "Part_Drive_Gear_3rd", "Part_Drive_Gear_4th", "Part_Drive_Gear_Reverse"];
const BOLTS: [&str; 10] = [
    "Socket_Bolt_M8_GBTop_01", "Socket_Bolt_M8_GBTop_02", "Socket_Bolt_M8_GBTop_03", "Socket_Bolt_M8_GBTop_04",
    "Socket_Bolt_M8_GBTop_05", "Socket_Bolt_M8_GBTop_06", "Socket_Bolt_M8_GBRet_01", "Socket_Bolt_M8_GBRet_02",
    "Socket_Bolt_M8_GBRet_03", "Socket_Bolt_M8_GBRet_04",
];

#[derive(Clone, Copy, Debug)]
enum What {
    Part(&'static str),
    Socket(&'static str),
    Tool(&'static str),
    Bolt(&'static str),
}

#[derive(Clone, Copy)]
enum Step {
    Wait(f32),
    CoverOff,
    /// Tries eye places until the crosshair names the thing, and keeps looking from there.
    Reach(What),
    Click,
    ShiftClick,
    /// Takes what is in the hand out beside the van, to this place along it, and puts it down.
    Dump(f32),
    /// Sits in the seat and presses `E`; the next `Say` gets out.
    Lever,
    /// Puts the lever back in neutral.
    Neutral,
    /// Takes a part off without the hands, to get at what is behind it.
    Lift(&'static str),
    Say(&'static str),
    Shot(&'static str),
    Exit,
}

/// Takes one part off and lays it out beside the van.
fn off(part: &'static str, z: f32) -> [Step; 5] {
    use Step::*;
    [Reach(What::Part(part)), Click, Wait(0.6), Say(part), Dump(z)]
}

/// Picks a laid-out part up and fits it.
fn on(part: &'static str) -> [Step; 7] {
    use Step::*;
    [Reach(What::Part(part)), Click, Wait(0.6), Reach(What::Socket(part)), Click, Wait(0.8), Say(part)]
}

fn script() -> Vec<Step> {
    use Step::*;
    use What::*;
    let mut s = vec![CoverOff, Wait(2.0), Lever, Say("first, box whole"), Neutral, Reach(Tool(WRENCH)), Click, Wait(0.6)];
    for bolt in BOLTS {
        s.extend([Reach(Bolt(bolt)), ShiftClick, Wait(0.3), ShiftClick, Wait(0.3), ShiftClick, Wait(0.3), ShiftClick, Wait(0.3)]);
    }
    s.extend([Say("bolts slack"), Dump(2.4)]);
    s.extend(off(COVER, -0.8));
    s.push(Shot("box_open"));
    // Out of turn: the gear cannot come out past the shafts in front of it.
    s.extend([Reach(Part(GEAR)), Click, Wait(0.6), Say("gear tried out of turn")]);
    s.extend(off(RETAINER, -0.2));
    s.extend(off(INPUT, 0.4));
    s.extend(off(SYNCHRO_A, 1.0));
    s.extend(off(SYNCHRO_B, 1.6));
    s.extend(off(GEAR, 2.2));
    s.push(Shot("gear_out"));
    s.extend(on(SYNCHRO_B));
    s.extend(on(SYNCHRO_A));
    s.extend(on(INPUT));
    s.extend(on(RETAINER));
    s.extend(on(COVER));
    // The lever goes by the missing gear: the same key again reaches second.
    s.extend([Lever, Say("first, without its gear"), Lever, Say("same key again"), Neutral]);
    s.extend(off(COVER, -0.8));
    s.extend(off(RETAINER, -0.2));
    s.extend(off(INPUT, 0.4));
    s.extend(off(SYNCHRO_A, 1.0));
    s.extend(off(SYNCHRO_B, 1.6));
    s.extend(on(GEAR));
    s.extend(on(SYNCHRO_B));
    s.extend(on(SYNCHRO_A));
    s.extend(on(INPUT));
    s.extend(on(RETAINER));
    s.extend(on(COVER));
    s.extend([Lever, Say("first, gear back"), Neutral, Shot("box_closed")]);
    // Down to the bare case, the case out, and all of it back.
    let rest = [COVER, RETAINER, INPUT, SYNCHRO_A, SYNCHRO_B, GEAR, GEARS[0], GEARS[1], GEARS[2], GEARS[3], "Part_Drive_OutputShaft", "Part_Drive_CounterShaft", "Part_Drive_Bearing_Front", "Part_Drive_Bearing_Rear", "Part_Drive_Gearbox_4Spd"];
    for (i, part) in rest.into_iter().enumerate() {
        s.extend(off(part, -3.2 + 0.6 * i as f32));
    }
    s.push(Shot("case_out"));
    for part in rest.into_iter().rev() {
        s.extend(on(part));
    }
    s.extend([Lever, Say("first, after the whole box"), Neutral]);
    // Behind the bellhousing: the throwout bearing.
    s.extend([Lift("Part_Drive_Bellhousing"), Wait(1.5), Reach(Part("Part_Drive_ThrowoutBearing")), Wait(2.0), Exit]);
    s
}

#[derive(Resource)]
struct Probe {
    script: Vec<Step>,
    step: usize,
    since: f32,
    out: String,
    view: Option<(Vec3, Vec3)>,
    trying: usize,
    click: bool,
    shift: bool,
    drop: bool,
    lever: bool,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            script: script(), step: 0, since: 0.0, out, view: None, trying: 0, click: false, shift: false, drop: false, lever: false,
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
    if std::mem::take(&mut probe.lever) {
        keys.press(KeyCode::KeyE);
    }
    if std::mem::take(&mut probe.drop) {
        keys.press(KeyCode::KeyQ);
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
    names: Query<'w, 's, &'static Name>,
    sockets: Query<'w, 's, (Entity, &'static PartAssemblySocket)>,
    items: Query<'w, 's, (Entity, &'static Name), With<PhysicalItem>>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
}

impl Game<'_, '_> {
    fn find(&self, what: What) -> Option<Entity> {
        match what {
            What::Part(name) => self.registry.parts_by_name.get(name).copied(),
            What::Socket(name) => self.sockets.iter().find(|s| s.1.part_name == name).map(|s| s.0),
            What::Tool(name) => self.items.iter().find(|i| i.1.as_str() == name).map(|i| i.0),
            What::Bolt(name) => self.registry.sockets_by_name.get(name).copied(),
        }
    }
}

/// Where on the thing the eye looks: at its origin, then around it.
const AIMS: [Vec3; 5] = [
    Vec3::ZERO,
    Vec3::new(0.0, 0.04, 0.0),
    Vec3::new(0.05, 0.02, 0.0),
    Vec3::new(-0.05, 0.02, 0.0),
    Vec3::new(0.0, 0.02, 0.07),
];

fn probe(mut probe: ResMut<Probe>, mut game: Game, time: Res<Time>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !game.registry.vehicle_ready || !game.wiring.spawned || now < 22.0 {
        probe.since = now;
        return;
    }
    let Ok(van) = game.van.single().copied() else { return };
    let waited = now - probe.since;

    match probe.script[probe.step] {
        Step::Wait(s) if waited < s => return,
        Step::Wait(_) => {}
        Step::CoverOff => {
            let cover = game.registry.parts_by_name["Part_Body_EngineDoghouse"];
            let at = Transform::from_translation(van.transform_point(Vec3::new(-4.0, 0.6, -1.0)));
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            detach_part(&mut commands, world, &game.hulls, cover, at, true);
            let_go(&mut commands, cover, at);
        }
        Step::Reach(what) => {
            let Some(entity) = game.find(what) else {
                println!("QA reach {what:?}: there is no such thing");
                probe.step += 1;
                probe.since = now;
                return;
            };
            let at = game.nodes.get(entity).unwrap().translation();
            let in_van = (at - van.translation()).xz().length() < 2.6;
            let tries = if in_van { EYES.len() * AIMS.len() } else { AROUND.len() * AIMS.len() };
            let eyes = tries / AIMS.len();
            let (eye, aim) = (probe.trying % eyes, AIMS[probe.trying / eyes]);
            let eye = if in_van { van.transform_point(EYES[eye]) } else { at + AROUND[eye] };
            probe.view = Some((eye, at + aim));
            // A few frames for the view to take and the ray to be cast.
            if waited < 0.2 {
                return;
            }
            let hit = game.target.entity == Some(entity);
            if !hit && probe.trying + 1 < tries {
                probe.trying += 1;
                probe.since = now;
                return;
            }
            println!(
                "QA reach {what:?} at {:.3}: {} (try {}, eye {:.2}) ('{}' | {})",
                van.affine().inverse().transform_point3(at),
                if hit { "yes" } else { "NO" },
                probe.trying,
                van.affine().inverse().transform_point3(eye),
                EN.format(&game.target.title),
                lines(&game.target),
            );
            probe.trying = 0;
        }
        Step::Click => probe.click = true,
        Step::ShiftClick => probe.shift = true,
        Step::Dump(z) => {
            probe.view = Some((van.transform_point(Vec3::new(-2.6, 1.5, z)), van.transform_point(Vec3::new(-3.2, 0.0, z))));
            if waited < 0.6 {
                return;
            }
            probe.drop = true;
            // Let it fall before looking away.
            let next = probe.step + 1;
            probe.script.insert(next, Step::Wait(1.0));
        }
        Step::Lever => {
            game.sim.driving_mode = true;
            if waited < 0.5 {
                return;
            }
            probe.lever = true;
            probe.view = None;
            let next = probe.step + 1;
            probe.script.insert(next, Step::Wait(0.6));
        }
        Step::Neutral => {
            game.sim.driving_mode = false;
            game.sim.gear = 0;
            game.sim.lever_gap = (-1, 1);
        }
        Step::Lift(part) => {
            let part = game.registry.parts_by_name[part];
            let at = Transform::from_translation(van.transform_point(Vec3::new(-5.0, 0.6, 0.6)));
            let world = DetachWorld { parts: &mut game.parts, detached: &mut game.detached };
            detach_part(&mut commands, world, &game.hulls, part, at, true);
            let_go(&mut commands, part, at);
        }
        Step::Say(what) => {
            println!(
                "QA {what}: gear {}, hand {}, toast '{}'",
                game.sim.gear,
                game.hands.main_hand.and_then(|e| game.names.get(e).ok()).map_or("nothing", |n| n.as_str()),
                if game.hands.toast_timer > 0.0 { en(game.hands.toast.as_ref()) } else { String::new() },
            );
            game.sim.driving_mode = false;
        }
        Step::Shot(name) => {
            if waited < 0.3 {
                let case = game.registry.parts_by_name["Part_Drive_Gearbox_4Spd"];
                let at = game.nodes.get(case).unwrap().translation();
                probe.view = Some((van.transform_point(Vec3::new(0.0, 1.70, 0.90)), at));
            }
            if waited < 0.6 {
                return;
            }
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{name}.png", probe.out)));
        }
        Step::Exit => {
            exit.write(AppExit::Success);
            return;
        }
    }
    probe.step += 1;
    probe.since = now;
}
