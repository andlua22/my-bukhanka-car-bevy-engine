//! The HUD part of `qa_ui`: stands the player in front of things, sits him at the wheel, and reads
//! back what is on the screen.

use avian3d::prelude::{LinearVelocity, Position};
use bevy::camera::primitives::Aabb;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::picking::Pickable;
use bevy::prelude::*;
use my_golf_4_car::bukhanka::assets::BukhankaRegistry;
use my_golf_4_car::bukhanka::cab_controls::{CabControlsState, WiperMode};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::i18n::{Lang, Loc};
use my_golf_4_car::bukhanka::inventory::{HandsState, PhysicalItem};
use my_golf_4_car::bukhanka::player::{FirstPersonPlayer, PlayerCamera};
use my_golf_4_car::bukhanka::tire_physics::TireState;
use my_golf_4_car::bukhanka::ui::hud::{Aim, HudModel};

use super::{Sent, Step, act, check, key, pictures, resize, shot, speak};

/// What the probe wants to look at.
#[derive(Resource, Default)]
pub struct Aimed(Option<Vec3>);

pub fn plugin(app: &mut App) {
    app.init_resource::<Aimed>();
}

#[derive(Clone, Copy)]
pub enum Thing {
    Part(&'static str),
    /// The first item whose label has this in it.
    Item(&'static str),
}

pub fn roots(world: &mut World) -> Vec<(Entity, String)> {
    world
        .query_filtered::<(Entity, &Name), Without<ChildOf>>()
        .iter(world)
        .filter(|(_, name)| name.as_str().starts_with("Hud_"))
        .map(|(e, name)| (e, name.to_string()))
        .collect()
}

/// The words on screen under an entity, in tree order.
fn words(world: &World, at: Entity, out: &mut Vec<String>) {
    let entity = world.entity(at);
    if entity.get::<Node>().is_some_and(|n| n.display == Display::None) {
        return;
    }
    if let Some(text) = entity.get::<Text>()
        && !text.0.is_empty()
    {
        out.push(text.0.clone());
    }
    for child in entity.get::<Children>().into_iter().flat_map(|c| c.iter()) {
        words(world, child, out);
    }
}

fn read_out(label: &'static str) -> Step {
    act(move |world| {
        for (root, name) in roots(world) {
            let mut said = Vec::new();
            words(world, root, &mut said);
            if !said.is_empty() {
                println!("QA {label} {name}: {}", said.join(" | "));
            }
        }
    })
}

/// No part of the HUD takes the pointer, and each root says where it lies.
fn out_of_the_way() -> Step {
    act(|world| {
        let mut stack: Vec<Entity> = Vec::new();
        for (root, name) in roots(world) {
            let z = world.get::<GlobalZIndex>(root).map(|z| z.0);
            let want = if name == "Hud_Frost" { -1 } else { 0 };
            check(world, z == Some(want), format!("{name} lies at {z:?}"));
            stack.push(root);
        }
        let mut blocking = 0;
        let mut nodes = 0;
        while let Some(at) = stack.pop() {
            let entity = world.entity(at);
            if entity.contains::<Node>() {
                nodes += 1;
                blocking += usize::from(entity.get::<Pickable>() != Some(&Pickable::IGNORE));
            }
            stack.extend(entity.get::<Children>().into_iter().flat_map(|c| c.iter()));
        }
        check(world, blocking == 0, format!("{blocking} of {nodes} HUD nodes take the pointer"));
    })
}

/// The panels along the bottom do not lie on one another.
fn apart() -> Step {
    act(|world| {
        let mut panels: Vec<(String, Rect)> = Vec::new();
        for (root, name) in roots(world) {
            if !matches!(name.as_str(), "Hud_Card" | "Hud_Load" | "Hud_Cluster") {
                continue;
            }
            let Some(panel) = world.get::<Children>(root).and_then(|c| c.first().copied()) else { continue };
            if let (Some(node), Some(at)) = (world.get::<ComputedNode>(panel), world.get::<UiGlobalTransform>(panel)) {
                panels.push((name, Rect::from_center_size(at.translation, node.size())));
            }
        }
        let lying: Vec<String> = panels
            .iter()
            .enumerate()
            .flat_map(|(i, (a, r))| panels[..i].iter().filter(|(_, q)| !r.intersect(*q).is_empty()).map(move |(b, _)| format!("{a} on {b}")))
            .collect();
        check(world, lying.is_empty(), format!("{} bottom panels, lying on one another: {lying:?}", panels.len()));
    })
}

/// The middle of everything drawn under an entity.
fn middle(world: &World, at: Entity) -> Vec3 {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut stack = vec![at];
    while let Some(e) = stack.pop() {
        let entity = world.entity(e);
        if let (Some(aabb), Some(place)) = (entity.get::<Aabb>(), entity.get::<GlobalTransform>()) {
            let centre = place.transform_point(aabb.center.into());
            (low, high) = (low.min(centre), high.max(centre));
        }
        stack.extend(entity.get::<Children>().into_iter().flat_map(|c| c.iter()));
    }
    if low.is_finite() { (low + high) / 2.0 } else { world.get::<GlobalTransform>(at).map_or(Vec3::ZERO, GlobalTransform::translation) }
}

pub fn find(world: &mut World, thing: Thing) -> Option<Entity> {
    match thing {
        Thing::Part(name) => world.resource::<BukhankaRegistry>().parts_by_name.get(name).copied(),
        Thing::Item(label) => {
            world.query::<(Entity, &PhysicalItem)>().iter(world).find(|(_, i)| i.label.contains(label)).map(|(e, _)| e)
        }
    }
}

pub fn teleport(world: &mut World, spot: Vec2) {
    let at = Vec3::new(spot.x, 0.97, spot.y);
    let mut player = world.query_filtered::<(&mut Transform, &mut Position, &mut LinearVelocity), With<FirstPersonPlayer>>();
    if let Ok((mut place, mut body, mut speed)) = player.single_mut(world) {
        (place.translation, body.0, speed.0) = (at, at, Vec3::ZERO);
    }
}

/// Turns the head to what was aimed at.
pub fn turn() -> Step {
    act(|world| {
        let Some(at) = world.resource::<Aimed>().0 else { return };
        let Ok(eye) = world.query_filtered::<&GlobalTransform, With<PlayerCamera>>().single(world).map(|t| t.translation())
        else {
            return;
        };
        let way = (at - eye).normalize_or_zero();
        if let Ok(mut player) = world.query::<&mut FirstPersonPlayer>().single_mut(world) {
            player.yaw = (-way.x).atan2(-way.z);
            player.pitch = way.y.asin();
        }
    })
}

/// Stands `back` metres from the thing, to the side `from` points to, and looks at its middle, or
/// `off` from there.
pub fn aim(thing: Thing, from: Vec2, back: f32, off: Vec3) -> Vec<Step> {
    vec![
        act(move |world| {
            let Some(found) = find(world, thing) else {
                check(world, false, "the thing to aim at is there");
                return;
            };
            let at = middle(world, found) + off;
            world.resource_mut::<Aimed>().0 = Some(at);
            teleport(world, at.xz() + from.normalize() * back);
        }),
        Step::Seconds(1.0),
        turn(),
        Step::Seconds(0.4),
        turn(),
        Step::Seconds(0.3),
        act(|world| {
            let card = world.resource::<HudModel>().card.clone();
            let loc = world.resource::<Loc>();
            let title = card.as_ref().map(|c| loc.format(&c.title));
            println!(
                "QA aimed at {:?}: {title:?}, tool {:?}, bolts {:?}, condition {:?}, pressure {:?}, leak {:?}",
                world.resource::<Aimed>().0,
                card.as_ref().and_then(|c| c.tool),
                card.as_ref().and_then(|c| c.bolts),
                card.as_ref().and_then(|c| c.condition),
                card.as_ref().and_then(|c| c.pressure_bar),
                card.as_ref().map(|c| c.leak),
            );
        }),
    ]
}

/// The toast on screen stays for the pictures.
fn keep_toast() -> Step {
    act(|world| {
        let mut hands = world.resource_mut::<HandsState>();
        if hands.toast.is_some() {
            hands.toast_timer = 30.0;
        }
    })
}

fn sim(f: impl Fn(&mut EngineSimState) + Send + Sync + 'static) -> Step {
    act(move |world| f(&mut world.resource_mut::<EngineSimState>()))
}

fn expect(what: &'static str, ok: impl Fn(&HudModel) -> bool + Send + Sync + 'static) -> Step {
    act(move |world| {
        let good = ok(world.resource::<HudModel>());
        check(world, good, what);
    })
}

fn hold(code: KeyCode, down: bool) -> Step {
    act(move |world| {
        let window = super::window_of(world);
        let state = if down { ButtonState::Pressed } else { ButtonState::Released };
        world.resource_mut::<Sent>().keys.push(KeyboardInput {
            key_code: code,
            logical_key: Key::Dead(None),
            state,
            text: None,
            repeat: false,
            window,
        });
    })
}

/// One picture in each language at 1280x720.
fn both(name: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for (lang, tag) in [(Lang::En, "en"), (Lang::Uk, "uk")] {
        steps.extend([speak(lang), keep_toast(), Step::Seconds(0.4)]);
        steps.extend(shot(format!("{name}_{tag}")));
    }
    steps
}

pub fn script() -> Vec<Step> {
    let rim = Thing::Part("Part_Wheel_Rim_RR");
    let mut s = vec![resize(1280, 720), speak(Lang::Uk), Step::Seconds(1.0), out_of_the_way()];
    let door = Thing::Part("Part_Body_Door_FR");

    // Nothing in front: the dot alone.
    s.extend([
        act(|world| teleport(world, Vec2::new(3.2, -1.0))),
        Step::Seconds(1.0),
        act(|world| {
            if let Ok(mut player) = world.query::<&mut FirstPersonPlayer>().single_mut(world) {
                (player.yaw, player.pitch) = (-2.4, 0.45);
            }
        }),
        Step::Seconds(0.5),
        expect("nothing aimed at, no card", |m| m.aim == Aim::Nothing && m.card.is_none() && m.cluster.is_none()),
        read_out("idle"),
    ]);
    s.extend(both("hud_idle"));

    s.push(hold(KeyCode::KeyC, true));
    s.extend(aim(rim, Vec2::X, 1.6, Vec3::new(0.0, -0.05, 0.0)));
    s.extend([keep_toast(), read_out("wheel nut")]);
    s.extend(both("hud_bolt"));
    s.extend(aim(rim, Vec2::X, 1.5, Vec3::new(0.0, -0.05, -0.27)));
    s.push(expect("the wheel has a card with pressure", |m| m.card.as_ref().is_some_and(|c| c.pressure_bar.is_some())));
    s.extend([keep_toast(), read_out("tyre")]);
    s.extend(pictures("hud_tyre"));
    s.push(act(move |world| {
        let Some(wheel) = find(world, rim) else { return };
        if let Some(mut tyre) = world.get_mut::<TireState>(wheel) {
            (tyre.punctured, tyre.pressure_bar, tyre.tread_wear) = (true, 0.6, 0.75);
        }
    }));
    // The van settles onto the flat: look again.
    s.push(Step::Seconds(1.5));
    s.extend(aim(rim, Vec2::X, 1.5, Vec3::new(0.0, -0.05, -0.27)));
    s.extend([expect("a flat leaks", |m| m.card.as_ref().is_some_and(|c| c.leak)), read_out("flat")]);
    s.extend(both("hud_tyre_flat"));

    s.extend([hold(KeyCode::KeyC, false), Step::Seconds(0.8)]);
    s.extend(aim(door, Vec2::X, 1.3, Vec3::new(0.0, -0.45, 0.0)));
    s.extend([keep_toast(), read_out("door")]);
    s.extend(both("hud_door"));

    // A wrench from the bench into the hand.
    s.extend(aim(Thing::Item("Wrench 13mm"), Vec2::X, 0.9, Vec3::ZERO));
    s.extend([read_out("wrench")]);
    s.extend(both("hud_item"));
    s.extend(key(KeyCode::KeyE));
    s.extend([
        Step::Seconds(0.6),
        expect("the wrench is in the right hand", |m| m.load.holding && m.load.carried > 0),
        read_out("held"),
    ]);
    s.extend(both("hud_held"));
    s.extend(key(KeyCode::KeyQ));
    s.push(Step::Seconds(0.8));
    s.push(act(|world| {
        let items: Vec<String> = world
            .query::<&PhysicalItem>()
            .iter(world)
            .map(|i| format!("{} {:.1}", i.label, i.weight_kg))
            .collect();
        println!("QA items: {}", items.join("; "));
    }));

    s.extend(aim(Thing::Item("Backpack"), Vec2::X, 1.0, Vec3::ZERO));
    s.extend(key(KeyCode::KeyB));
    s.extend([Step::Seconds(0.8), expect("the backpack is worn and shown", |m| m.load.pack.is_some()), read_out("backpack")]);
    s.extend(both("hud_backpack"));

    // A jack in the hands and the floor far from any axle: it cannot go there.
    s.extend(aim(Thing::Item("BottleJack"), Vec2::NEG_X, 0.9, Vec3::ZERO));
    s.extend(key(KeyCode::KeyE));
    s.extend([
        Step::Seconds(0.8),
        act(|world| {
            teleport(world, Vec2::new(3.2, -1.0));
            world.resource_mut::<Aimed>().0 = Some(Vec3::new(3.6, 0.0, -2.6));
        }),
        Step::Seconds(1.0),
        turn(),
        Step::Seconds(0.8),
        expect("a jack cannot go on bare floor", |m| m.aim == Aim::Refused),
        read_out("refused"),
    ]);
    s.extend(both("hud_refused"));
    s.extend(key(KeyCode::KeyQ));

    // At the wheel.
    s.push(Step::Seconds(0.5));
    s.push(sim(|sim| (sim.driving_mode, sim.handbrake, sim.coolant_temp_c) = (true, true, 70.0)));
    s.extend([Step::Seconds(1.0), expect("the cluster is up", |m| m.cluster.is_some())]);
    s.extend(key(KeyCode::KeyI));
    s.extend([
        Step::Seconds(0.5),
        expect("oil and charge lamps with the key on", |m| {
            m.cluster.as_ref().is_some_and(|c| c.lamps == [true, false, false, true, false, true])
        }),
        keep_toast(),
        read_out("cab, key on"),
    ]);
    s.extend(both("hud_cab_off"));
    s.push(hold(KeyCode::KeyX, true));
    s.push(Step::Until("the engine", 8.0, Box::new(|world| world.resource::<EngineSimState>().running)));
    s.extend([hold(KeyCode::KeyX, false), Step::Seconds(1.5)]);
    s.extend(key(KeyCode::KeyL));
    s.push(act(|world| world.resource_mut::<CabControlsState>().wiper_mode = WiperMode::Slow));
    s.extend([Step::Seconds(0.5), keep_toast(), read_out("cab, running")]);
    s.extend(pictures("hud_cab"));
    // A card at the wheel, in a window that is narrower for its height.
    s.extend([
        act(|world| {
            let cover = find(world, Thing::Part("Part_Body_EngineDoghouse")).map(|e| middle(world, e));
            world.resource_mut::<Aimed>().0 = cover;
        }),
        turn(),
        speak(Lang::Uk),
        resize(1280, 800),
        Step::Seconds(1.0),
        turn(),
        Step::Seconds(0.3),
        expect("a card at the wheel", |m| m.card.is_some() && m.cluster.is_some()),
        read_out("cab, at the cover"),
        apart(),
    ]);
    s.extend(shot("hud_cab_card_1280x800".to_owned()));
    s.extend([
        resize(1280, 720),
        act(|world| {
            if let Ok(mut player) = world.query::<&mut FirstPersonPlayer>().single_mut(world) {
                (player.yaw, player.pitch) = (std::f32::consts::PI, -0.05);
            }
        }),
        Step::Seconds(0.5),
    ]);
    s.push(sim(|sim| sim.windshield_frost = 0.9));
    s.extend(key(KeyCode::Space));
    s.extend([
        Step::Seconds(0.3),
        expect("ice shows from the seat", |m| m.frost > 50 && m.cluster.as_ref().is_some_and(|c| c.warning)),
        read_out("cab, iced"),
    ]);
    s.extend(both("hud_frost"));
    s.push(sim(|sim| sim.windshield_frost = 0.0));
    s.extend([Step::Seconds(0.3), read_out("cab, neutral")]);
    s.extend(both("hud_neutral"));
    s.push(hold(KeyCode::ShiftLeft, true));
    s.push(Step::Seconds(0.6));
    s.extend(key(KeyCode::KeyE));
    // Gas before the clutch comes up, or the engine stalls.
    s.extend([hold(KeyCode::KeyW, true), Step::Seconds(0.4), hold(KeyCode::ShiftLeft, false), Step::Seconds(1.2)]);
    s.extend([read_out("cab, under way"), expect("in first and moving", |m| {
        m.cluster.as_ref().is_some_and(|c| c.gear == 1 && c.kmh > 0)
    })]);
    s.extend(shot("hud_driving".to_owned()));
    s.extend([hold(KeyCode::KeyW, false), sim(|sim| (sim.handbrake, sim.gear) = (true, 0)), Step::Seconds(0.5)]);
    s.extend(key(KeyCode::KeyF));
    s.extend([Step::Seconds(1.0), expect("no cluster on foot", |m| m.cluster.is_none() && m.frost == 0)]);

    // Out on the road, with the van and the garage behind one and then ahead.
    for (name, look) in [("hud_compass", Vec3::new(0.0, 1.0, 0.0)), ("hud_compass_away", Vec3::new(12.0, 1.6, 40.0))] {
        s.push(act(move |world| {
            teleport(world, Vec2::new(5.0, 17.0));
            world.resource_mut::<Aimed>().0 = Some(look);
        }));
        s.extend([Step::Seconds(1.5), turn(), Step::Seconds(0.6), keep_toast(), read_out("compass")]);
        s.extend(both(name));
    }

    // Under the overlay there is no HUD, and after it the HUD is filled again.
    s.extend(key(KeyCode::Tab));
    s.extend([Step::Seconds(0.5), act(|world| {
        let n = roots(world).len();
        check(world, n == 0, format!("no HUD under the overlay ({n} roots)"));
    })]);
    s.extend(key(KeyCode::Tab));
    s.extend([Step::Seconds(0.5), act(|world| {
        let mut said = Vec::new();
        for (root, _) in roots(world) {
            words(world, root, &mut said);
        }
        check(world, said.len() > 5, format!("the HUD is written again after the overlay ({} texts)", said.len()));
    }), out_of_the_way()]);
    s
}
