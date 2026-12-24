//! Runs the real game and handles the wires with the real crosshair and clicks: which terminals can
//! be reached with the engine cover off, a plug lead pulled, dropped, picked up and pushed back.
//!
//! `cargo run --example qa_cables -- OUT_DIR`

use std::sync::LazyLock;

use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::window::PresentMode;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart, WiringConnector};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::flexible_wiring::{
    CableEnd, CablePlug, FlexibleWiringState, Harness, HeldCable, cable_label,
};
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::inventory::InteractionTarget;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::i18n::{Lang, Loc};

/// The log is in English whatever the screen says.
static EN: LazyLock<Loc> = LazyLock::new(|| Loc::new(Lang::En));

/// What the hover card says under its title.
fn lines(target: &InteractionTarget) -> String {
    target.info.iter().chain(&target.actions).map(|line| EN.format(line)).collect::<Vec<_>>().join(" | ")
}

/// Places the eye is tried from, in the van's frame: over the engine from the cab.
const EYES: [Vec3; 6] = [
    Vec3::new(0.62, 1.62, 1.10),
    Vec3::new(-0.55, 1.62, 1.10),
    Vec3::new(0.45, 1.70, 0.55),
    Vec3::new(-0.35, 1.70, 0.55),
    Vec3::new(0.55, 1.45, 1.45),
    Vec3::new(0.0, 1.75, 0.80),
];
const ENGINE_TERMINALS: [&str; 14] = [
    "Conn_SparkPlug_1", "Conn_SparkPlug_2", "Conn_SparkPlug_3", "Conn_SparkPlug_4", "Conn_Dist_1",
    "Conn_Dist_2", "Conn_Dist_3", "Conn_Dist_4", "Conn_Dist_Center", "Conn_Coil_HV", "Conn_Coil_Low",
    "Conn_Alternator", "Conn_Starter", "Conn_Battery_Pos",
];

#[derive(Clone, Copy)]
enum Step {
    Wait(f32),
    CoverOff,
    /// Tries every eye place on one terminal and keeps the first that finds it.
    Reach(&'static str),
    /// Looks at a terminal from the eye place that found it.
    Aim(&'static str),
    /// Looks at the hanging boot of a wire.
    AimPlug(&'static str),
    AimAway,
    Click,
    Say(&'static str),
    Engine(bool),
    Shot(&'static str),
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    let mut s = vec![CoverOff, Wait(2.0)];
    s.extend(ENGINE_TERMINALS.map(Reach));
    s.extend([
        Shot("wires_built"),
        Aim("Conn_SparkPlug_1"), Wait(0.3), Say("aiming at plug 1"), Click, Wait(0.6), Say("after the click"),
        AimAway, Wait(1.0), Shot("wire_in_hand"), Click, Wait(2.0), Say("let go"),
        Engine(true), Wait(2.0), Say("engine idling, lead 1 hanging"), Shot("wire_hanging"),
        AimPlug("HV Spark 1"), Wait(0.5), Say("aiming at the hanging boot"), Click, Wait(0.6), Say("after the click"),
        Aim("Conn_SparkPlug_1"), Wait(0.3), Say("aiming at the bare terminal with the lead in hand"), Click, Wait(1.0), Say("after the click"),
        Engine(false), Wait(1.0), Exit,
    ]);
    s
}

#[derive(Resource)]
struct Probe {
    script: Vec<Step>,
    step: usize,
    since: f32,
    out: String,
    view: Option<(Vec3, Vec3)>,
    /// Vehicle-local eye that found each terminal.
    found: Vec<(&'static str, Vec3)>,
    trying: usize,
    click: bool,
    engine: bool,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            script: script(), step: 0, since: 0.0, out, view: None, found: Vec::new(), trying: 0,
            click: false, engine: false,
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
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    target: Res<'w, InteractionTarget>,
    harness: Res<'w, Harness>,
    held: Res<'w, HeldCable>,
    wiring: Res<'w, FlexibleWiringState>,
    van: Query<'w, 's, &'static GlobalTransform, With<BukhankaRoot>>,
    nodes: Query<'w, 's, &'static GlobalTransform>,
    conns: Query<'w, 's, &'static WiringConnector>,
    plugs: Query<'w, 's, (Entity, &'static CablePlug)>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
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
    if probe.engine {
        game.sim.ignition_on = true;
        game.sim.running = true;
    }
    let terminal = |game: &Game, name: &str| {
        let e = game.registry.connectors_by_name[name];
        game.nodes.get(e).unwrap().translation()
    };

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
        Step::Reach(name) => {
            let eye = EYES[probe.trying];
            probe.view = Some((van.transform_point(eye), terminal(&game, name)));
            // A few frames for the view to take and the ray to be cast.
            if waited < 0.25 {
                return;
            }
            let hit = game.target.entity == Some(game.registry.connectors_by_name[name]);
            if hit {
                probe.found.push((name, eye));
                println!("QA reach {name}: yes, from {eye}");
            } else if probe.trying + 1 < EYES.len() {
                probe.trying += 1;
                probe.since = now;
                return;
            } else {
                let got = game.target.entity.and_then(|e| game.conns.get(e).ok()).map_or_else(
                    || EN.format(&game.target.title),
                    |c| c.name.clone(),
                );
                println!("QA reach {name}: NO from any of {} places (last saw '{got}')", EYES.len());
            }
            probe.trying = 0;
        }
        Step::Aim(name) => {
            let eye = probe.found.iter().find(|f| f.0 == name).map_or(EYES[0], |f| f.1);
            probe.view = Some((van.transform_point(eye), terminal(&game, name)));
        }
        Step::AimPlug(wire) => {
            let found = game.plugs.iter().find(|(_, p)| {
                cable_label(p.cable) == wire && game.harness.at(p.cable, p.end).is_none()
            });
            if let Some((entity, plug)) = found {
                let at = game.nodes.get(entity).unwrap().translation();
                let eye = EYES[probe.trying];
                probe.view = Some((van.transform_point(eye), at));
                if waited < 0.25 {
                    return;
                }
                if game.target.entity != Some(entity) && probe.trying + 1 < EYES.len() {
                    probe.trying += 1;
                    probe.since = now;
                    return;
                }
                println!(
                    "QA boot of {wire} {}: {} from {eye}, hanging at {:.3}",
                    if plug.end == CableEnd::A { "A" } else { "B" },
                    if game.target.entity == Some(entity) { "reached" } else { "NOT reached" },
                    van.affine().inverse().transform_point3(at),
                );
                probe.trying = 0;
            } else {
                println!("QA boot of {wire}: nothing hangs");
            }
        }
        Step::AimAway => probe.view = Some((van.transform_point(EYES[0]), van.transform_point(Vec3::new(2.5, 1.4, 1.0)))),
        Step::Click => probe.click = true,
        Step::Say(what) => println!(
            "QA {what}: target '{}' ({}), holding {}, loose {}, misfires {}, rpm {:.0}, sparks {}",
            EN.format(&game.target.title),
            lines(&game.target),
            game.held.held.map_or_else(|| "nothing".to_owned(), |h| cable_label(h.cable)),
            game.harness.loose_count(),
            game.sim.misfire_count,
            game.sim.rpm,
            game.wiring.live_sparks.len(),
        ),
        Step::Engine(on) => {
            probe.engine = on;
            if !on {
                game.sim.running = false;
            }
        }
        Step::Shot(name) => {
            if waited < 0.3 {
                probe.view = Some((van.transform_point(Vec3::new(0.05, 1.62, 0.85)), van.transform_point(Vec3::new(0.15, 1.02, 1.12))));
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
