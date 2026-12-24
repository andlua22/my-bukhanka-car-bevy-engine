//! Runs the real game and shops and fits with the real crosshair and clicks: what the shelf offers
//! can be reached and bought, a dirty air filter is swapped for a new one (wingnut, lid, element),
//! and a pulled plug lead takes torque.
//!
//! `cargo run --example qa_parts -- OUT_DIR`

use std::sync::LazyLock;

use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::PresentMode;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use my_golf_4_car::bukhanka::detach::{DetachWorld, HullSources, detach_part, let_go};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::flexible_wiring::FlexibleWiringState;
use my_golf_4_car::bukhanka::gearbox_sim::{PartAssemblySocket, PartCondition};
use my_golf_4_car::bukhanka::inventory::{HandsState, InteractionTarget, PhysicalItem};
use my_golf_4_car::bukhanka::messages::PartDetached;
use my_golf_4_car::bukhanka::orders::OrdersState;
use my_golf_4_car::bukhanka::player::{LookCaptureState, PlayerCamera};
use my_golf_4_car::bukhanka::shelf_items::{ShopDisplay, SpawnedId};
use my_golf_4_car::bukhanka::wear::torque_factor;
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
/// And the places it is tried from around a thing outside the van, from that thing.
const AROUND: [Vec3; 5] = [
    Vec3::new(-0.9, 0.8, 0.0),
    Vec3::new(-0.6, 1.3, 0.3),
    Vec3::new(-0.6, 1.3, -0.3),
    Vec3::new(0.0, 1.4, 0.2),
    Vec3::new(-1.3, 0.3, 0.0),
];
const WINGNUT: &str = "Part_UMZ417_AirFilter_Wingnut";
const LID: &str = "Part_UMZ417_AirFilter_Lid";
const ELEMENT: &str = "Part_UMZ417_AirFilter_Element";
const WRENCH: &str = "Tool_Wrench_10mm";
const NUT_BOLT: &str = "Socket_Bolt_M6_AirFilter_Wingnut";

#[derive(Clone, Copy, Debug)]
enum What {
    Display(&'static str),
    Part(&'static str),
    Socket(&'static str),
    Bought,
    Terminal(&'static str),
    Tool(&'static str),
    Bolt(&'static str),
}

#[derive(Clone, Copy)]
enum Step {
    Wait(f32),
    CoverOff,
    Dirty(&'static str, f32),
    /// Tries eye places until the crosshair names the thing, and keeps looking from there.
    Reach(What),
    Click,
    ShiftClick,
    /// Takes what is in the hand out beside the van, to this place along it, and puts it down.
    Dump(f32),
    Say(&'static str),
    Engine(bool),
    Shot(&'static str),
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    use What::*;
    let shelf = ["SparkPlug", "FuelFilter", "Rotor", "OilFilter", "AirFilter", "VBelt", "Piston", "ConRod", "Chains", "Tire_Summer", "Tire_Winter", "Tire_Studded"];
    let nodes = [
        "Item_Spare_SparkPlug", "Item_Spare_FuelFilter", "Item_Spare_Rotor", "Item_Spare_OilFilter",
        "Item_Spare_AirFilter", "Item_Spare_VBelt", "Item_Spare_Piston", "Item_Spare_ConRod", "Item_Spare_Chains",
        "Item_Spare_Tire_Summer", "Item_Spare_Tire_Winter", "Item_Spare_Tire_Studded",
    ];
    assert_eq!(shelf.len(), nodes.len());
    let mut s = vec![CoverOff, Dirty(ELEMENT, 0.2), Wait(2.0)];
    s.extend(nodes.map(|n| Reach(Display(n))));
    s.extend([
        Shot("shop_shelf"),
        Engine(true), Wait(2.0), Say("idling on the dirty element"),
        Reach(Display("Item_Spare_AirFilter")), Say("at the shelf"), Click, Wait(2.0), Say("bought"), Shot("shop_bought"),
        Reach(Tool(WRENCH)), Click, Wait(0.5), Say("10 mm wrench"),
        Reach(Bolt(NUT_BOLT)), ShiftClick, Wait(0.4), ShiftClick, Wait(0.4), ShiftClick, Wait(0.4), ShiftClick, Wait(0.4),
        Say("wingnut slackened"), Dump(2.0),
        Reach(Part(WINGNUT)), Click, Wait(0.5), Say("wingnut"), Dump(0.2),
        Reach(Part(LID)), Click, Wait(0.5), Say("lid"), Dump(0.8),
        Reach(Part(ELEMENT)), Click, Wait(0.5), Say("old element"), Dump(1.4),
        Say("no element"), Shot("filter_open"),
        Reach(Bought), Click, Wait(0.5), Say("new one in hand"),
        Reach(Socket(ELEMENT)), Click, Wait(1.0), Say("element fitted"),
        Reach(Part(LID)), Click, Wait(0.5), Reach(Socket(LID)), Click, Wait(1.0), Say("lid back"),
        Reach(Part(WINGNUT)), Click, Wait(0.5), Reach(Socket(WINGNUT)), Click, Wait(1.0), Say("wingnut back"),
        Reach(Tool(WRENCH)), Click, Wait(0.5),
        Reach(Bolt(NUT_BOLT)), Click, Wait(0.4), Click, Wait(0.4), Click, Wait(0.4), Click, Wait(0.4),
        Say("wingnut tightened"), Dump(2.0),
        Shot("filter_closed"),
        Say("before the lead"),
        Reach(Terminal("Conn_SparkPlug_1")), Click, Wait(0.8), Say("plug lead 1 in hand"), Dump(2.6), Wait(1.0),
        Say("plug lead 1 pulled and let go"), Shot("lead_off"),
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
    trying: usize,
    click: bool,
    shift: bool,
    drop: bool,
    engine: bool,
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Probe {
            script: script(), step: 0, since: 0.0, out, view: None, trying: 0, click: false, shift: false, drop: false, engine: false,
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
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    registry: Res<'w, BukhankaRegistry>,
    sim: ResMut<'w, EngineSimState>,
    target: Res<'w, InteractionTarget>,
    hands: Res<'w, HandsState>,
    orders: Res<'w, OrdersState>,
    wiring: Res<'w, FlexibleWiringState>,
    van: Query<'w, 's, &'static GlobalTransform, With<BukhankaRoot>>,
    nodes: Query<'w, 's, &'static GlobalTransform>,
    names: Query<'w, 's, &'static Name>,
    displays: Query<'w, 's, (Entity, &'static ShopDisplay)>,
    sockets: Query<'w, 's, (Entity, &'static PartAssemblySocket)>,
    bought: Query<'w, 's, (Entity, &'static SpawnedId)>,
    conditions: Query<'w, 's, &'static mut PartCondition>,
    items: Query<'w, 's, (Entity, &'static Name), With<PhysicalItem>>,
    parts: Query<'w, 's, &'static mut DetachablePart>,
    detached: MessageWriter<'w, PartDetached>,
    hulls: HullSources<'w, 's>,
}

impl Game<'_, '_> {
    fn find(&self, what: What) -> Option<Entity> {
        match what {
            What::Display(node) => self.displays.iter().find(|d| d.1.node == node).map(|d| d.0),
            What::Part(name) => self.registry.parts_by_name.get(name).copied(),
            What::Socket(name) => self.sockets.iter().find(|s| s.1.part_name == name).map(|s| s.0),
            What::Bought => self.bought.iter().next().map(|b| b.0),
            What::Terminal(name) => self.registry.connectors_by_name.get(name).copied(),
            What::Tool(name) => self.items.iter().find(|i| i.1.as_str() == name).map(|i| i.0),
            What::Bolt(name) => self.registry.sockets_by_name.get(name).copied(),
        }
    }

    fn name(&self, entity: Option<Entity>) -> String {
        entity.and_then(|e| self.names.get(e).ok()).map_or_else(|| "nothing".to_owned(), |n| n.to_string())
    }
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
        Step::Dirty(name, condition) => {
            let part = game.registry.parts_by_name[name];
            game.conditions.get_mut(part).unwrap().condition = condition;
        }
        Step::Reach(what) => {
            let Some(entity) = game.find(what) else {
                println!("QA reach {what:?}: there is no such thing");
                probe.step += 1;
                probe.since = now;
                return;
            };
            let at = game.nodes.get(entity).unwrap().translation();
            // In the van the eye stays in the cab; elsewhere it walks round the thing.
            let in_van = (at - van.translation()).xz().length() < 2.6;
            let (eye, tries) = if in_van {
                (van.transform_point(EYES[probe.trying]), EYES.len())
            } else {
                (at + AROUND[probe.trying], AROUND.len())
            };
            probe.view = Some((eye, at));
            // A few frames for the view to take and the ray to be cast.
            if waited < 0.3 {
                return;
            }
            let hit = game.target.entity == Some(entity);
            if !hit && probe.trying + 1 < tries {
                probe.trying += 1;
                probe.since = now;
                return;
            }
            println!(
                "QA reach {what:?}: {} ('{}' | {})",
                if hit { "yes" } else { "NO" },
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
        Step::Say(what) => {
            let element = game.registry.parts_by_name[ELEMENT];
            let fitted = game.parts.get(element).is_ok_and(|p| p.installed);
            let condition = game.conditions.get(element).map_or(0.0, |c| c.condition);
            let torque = |rpm| {
                torque_factor(game.sim.air_filter_ok, game.sim.fuel_filter_ok, rpm, game.sim.misfire_count)
            };
            println!(
                "QA {what}: hand {}, {} ₴, element {}{:.0}%, engine sees air {:.2}, torque x{:.3} at 2000 rpm, rpm {:.0}, misfires {}, sparks {}",
                game.name(game.hands.main_hand),
                game.orders.money_uah,
                if fitted { "fitted " } else { "OFF " },
                condition * 100.0,
                game.sim.air_filter_ok,
                torque(2000.0),
                game.sim.rpm,
                game.sim.misfire_count,
                game.wiring.live_sparks.len(),
            );
        }
        Step::Engine(on) => {
            probe.engine = on;
            if !on {
                game.sim.running = false;
            }
        }
        Step::Shot(name) => {
            if waited < 0.3 {
                let place = |what| game.nodes.get(game.find(what).unwrap()).unwrap().translation();
                let (eye, at) = match name {
                    "shop_shelf" => {
                        let at = place(What::Display("Item_Spare_Tire_Winter")) + Vec3::Y * 0.6;
                        (at + Vec3::new(-2.6, 0.9, 0.2), at)
                    }
                    "shop_bought" => {
                        let at = place(What::Bought);
                        (at + Vec3::new(-0.9, 1.0, 0.3), at)
                    }
                    "lead_off" => {
                        let at = place(What::Terminal("Conn_SparkPlug_1"));
                        (van.transform_point(EYES[2]), at)
                    }
                    _ => (van.transform_point(EYES[2]), place(What::Part("Part_UMZ417_AirFilter_Base"))),
                };
                probe.view = Some((eye, at));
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
