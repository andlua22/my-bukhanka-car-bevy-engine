//! Runs the real game, points the player's camera at the van, opens the doors, runs the wipers,
//! opens the glovebox, folds the table and winds a window down, looks at the wheels, the engine bay,
//! the spare and the underside, then the garage's tools and spares, saves screenshots and prints what the crosshair reports on every
//! door handle.
//!
//! `cargo run --example qa_shots -- OUT_DIR`

use avian3d::prelude::ColliderDisabled;
use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, HingeKind, HingePart};
use my_golf_4_car::bukhanka::cab_controls::{CabControlsState, IgnitionPos, WiperMode};
use my_golf_4_car::bukhanka::engine_sim::EngineSimState;
use my_golf_4_car::bukhanka::inventory::{InteractionTarget, PhysicalItem};
use my_golf_4_car::bukhanka::player::PlayerCamera;

/// Vehicle-space Bevy point from Blender axes (front -Y, up +Z), as used in the .blend and the plan.
const fn b(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, -y)
}

struct Shot {
    name: &'static str,
    eye: Vec3,
    look: Vec3,
    doors: bool,
    wipers: bool,
    lights: bool,
    glovebox: bool,
    table_folded: bool,
    /// Turns of the driver's window crank, and whether the key and the dome lamps are on.
    window_turns: f32,
    cab_on: bool,
    /// Parts left out of this shot to show what is behind them (their children go with them).
    hide: &'static [&'static str],
    /// `eye` and `look` are garage coordinates, not the van's.
    garage: bool,
}

const fn shot(name: &'static str, eye: Vec3, look: Vec3) -> Shot {
    Shot { name, eye, look, doors: false, wipers: false, lights: false, glovebox: false, table_folded: false, window_turns: 0.0, cab_on: false, hide: &[], garage: false }
}

const SHOTS: &[Shot] = &[
    shot("01_front_q", b(1.7, -4.3, 1.6), b(0.0, -0.4, 1.0)),
    shot("02_rear_q", b(-3.4, 4.2, 1.8), b(0.0, 0.3, 1.0)),
    shot("03_nose", b(0.7, -3.9, 1.35), b(0.0, -1.9, 1.05)),
    shot("04_driver_eye", b(0.615, -1.05, 1.62), b(0.40, -2.2, 1.30)),
    Shot { lights: true, ..shot("05_lights", b(2.0, -4.6, 1.3), b(0.0, -1.9, 0.95)) },
    Shot { wipers: true, ..shot("06_wipers", b(0.6, -3.6, 1.75), b(0.0, -1.8, 1.55)) },
    Shot { doors: true, ..shot("07_doors_left", b(-4.2, -2.6, 1.8), b(0.0, 0.0, 0.95)) },
    Shot { doors: true, ..shot("08_doors_rear", b(2.6, 4.6, 1.8), b(0.0, 0.6, 0.95)) },
    Shot { cab_on: true, ..shot("09_dash", b(0.615, -1.05, 1.62), b(0.55, -1.9, 1.18)) },
    Shot { cab_on: true, glovebox: true, ..shot("10_glovebox", b(-0.45, -0.95, 1.55), b(-0.45, -1.8, 1.10)) },
    Shot { cab_on: true, ..shot("11_cargo_front", b(0.0, 1.75, 1.60), b(0.0, -0.8, 1.0)) },
    Shot { cab_on: true, table_folded: true, ..shot("12_table_folded", b(0.0, 1.0, 1.55), b(0.0, -0.7, 1.0)) },
    Shot { cab_on: true, ..shot("13_cargo_rear", b(0.0, -0.40, 1.65), b(0.0, 1.9, 1.0)) },
    shot("14_window_up", b(2.6, -1.9, 1.65), b(0.9, -1.2, 1.45)),
    Shot { window_turns: 5.0, ..shot("15_window_down", b(2.6, -1.9, 1.65), b(0.9, -1.2, 1.45)) },
    shot("16_wheel_front", b(-1.95, -1.75, 0.62), b(-0.75, -1.15, 0.37)),
    Shot { hide: BAY, ..shot("17_engine_bay", b(-0.95, -0.35, 2.25), b(-0.42, -1.20, 1.00)) },
    Shot { hide: BAY, ..shot("18_engine_bay_front", b(0.80, -1.62, 1.72), b(-0.02, -1.42, 0.98)) },
    shot("19_spare", b(1.05, 3.05, 0.22), b(0.10, 1.70, 0.38)),
    shot("20_under_front", b(0.30, -2.45, -0.75), b(0.0, -1.0, 0.55)),
    shot("21_under_rear", b(-0.30, 0.05, -0.80), b(0.0, 1.35, 0.55)),
    Shot { hide: BAY, ..shot("22_chassis", b(2.9, -2.6, 2.1), b(0.0, -0.1, 0.55)) },
    shot("23_oil_pan", b(0.42, -0.25, 0.02), b(0.0, -0.95, 0.56)),
    Shot { garage: true, ..shot("24_workbench", Vec3::new(-2.7, 1.85, -3.35), Vec3::new(-2.75, 0.88, -4.5)) },
    Shot { garage: true, doors: true, ..shot("25_lids_open", Vec3::new(-3.6, 1.75, -3.5), Vec3::new(-3.95, 0.95, -4.48)) },
    Shot { garage: true, doors: true, ..shot("26_backpack", Vec3::new(-0.6, 1.0, -3.4), Vec3::new(-1.05, 0.2, -4.22)) },
    Shot { garage: true, ..shot("27_shelves", Vec3::new(2.6, 1.75, -0.6), Vec3::new(4.4, 0.9, -1.0)) },
    Shot { garage: true, ..shot("28_spare_tyres", Vec3::new(2.8, 1.6, 2.2), Vec3::new(4.4, 0.15, 2.15)) },
    Shot { garage: true, ..shot("29_jacks", Vec3::new(-3.1, 1.25, 2.3), Vec3::new(-1.75, 0.1, 1.05)) },
];

/// Everything that stands between the camera and the engine or the chassis.
const BAY: &[&str] = &[
    "Part_Body_MainShell",
    "Part_Body_EngineDoghouse",
    "Part_Body_Dashboard",
    "Part_Body_Door_FL",
    "Part_Body_Door_FR",
    "Part_Body_Seat_Driver",
    "Part_Body_Seat_Passenger",
    "Part_Body_FrontGrille",
    "Part_Body_Bumper_Front",
    "Part_Body_RadiatorShroud",
    "Part_Body_Windshield",
    "Part_Body_SteeringWheel",
    "Part_Body_SteeringColumn",
];

const HANDLES: &[(&str, Vec3)] = &[
    ("Anchor_DoorHandle_FL", b(-1.0, -0.25, 0.10)),
    ("Anchor_DoorHandle_FR", b(1.0, -0.25, 0.10)),
    ("Anchor_DoorHandle_CargoR", b(-1.0, 0.25, 0.10)),
    ("Anchor_DoorHandle_RearL", b(0.0, 1.0, 0.10)),
    ("Anchor_DoorHandle_RearR", b(0.0, 1.0, 0.10)),
];

const SETTLE: u32 = 150;

#[derive(Resource)]
struct Qa {
    dir: String,
    step: usize,
    frame: u32,
    /// Frames to wait for the loading screen to fade.
    warmup: u32,
}

fn main() {
    let dir = std::env::args().nth(1).expect("output directory");
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>().set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bukhanka QA".to_owned(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .insert_resource(Qa { dir, step: 0, frame: 0, warmup: 400 })
        .init_resource::<View>()
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        // The physics step recomputes the camera from the player, and the crosshair ray reads it in Update.
        .add_systems(RunFixedMainLoop, hold_view.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop))
        .add_systems(PostUpdate, drive.after(TransformSystems::Propagate).before(VisibilitySystems::UpdateFrusta))
        .run();
}

/// Pose set for the current frame.
#[derive(Resource, Default)]
struct View(Option<GlobalTransform>);

fn hold_view(view: Res<View>, mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>) {
    if let (Some(v), Ok(mut g)) = (view.0, cam.single_mut()) {
        *g = v;
    }
}

/// Keys and clicks meant for other windows must not reach the game.
fn ignore_input(mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>) {
    keys.reset_all();
    mouse.reset_all();
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut qa: ResMut<Qa>,
    mut commands: Commands,
    mut held: ResMut<View>,
    registry: Res<BukhankaRegistry>,
    target: Res<InteractionTarget>,
    mut cab: ResMut<CabControlsState>,
    mut sim: ResMut<EngineSimState>,
    mut hinges: Query<&mut HingePart>,
    mut shown: Query<&mut Visibility>,
    children: Query<&Children>,
    mut cam: Query<&mut GlobalTransform, With<PlayerCamera>>,
    globals: Query<&GlobalTransform, Without<PlayerCamera>>,
    items: Query<(&Name, &GlobalTransform), (With<PhysicalItem>, Without<PlayerCamera>)>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(van) = registry.root.and_then(|r| globals.get(r).ok()).copied() else { return };
    if !registry.vehicle_ready {
        return;
    }
    let Ok(mut view) = cam.single_mut() else { return };
    // The game has already placed the camera for this frame; this replaces the final pose.
    let mut aim = |eye: Vec3, look: Vec3| {
        *view = Transform::from_translation(eye).looking_at(look, Vec3::Y).into();
        held.0 = Some(*view);
    };
    qa.frame += 1;
    if qa.warmup > 0 {
        qa.warmup -= 1;
        qa.frame = 0;
        return;
    }
    if let Some(s) = SHOTS.get(qa.step) {
        if s.garage {
            aim(s.eye, s.look);
        } else {
            aim(van.transform_point(s.eye), van.transform_point(s.look));
        }
        for mut h in &mut hinges {
            match h.kind {
                HingeKind::EngineDoghouse => {}
                HingeKind::GloveboxLid => h.is_open = s.glovebox,
                HingeKind::FoldingTable => h.is_open = s.table_folded,
                _ => h.is_open = s.doors,
            }
        }
        // A hidden part must not catch the crosshair either, or its hover ghost is drawn.
        for name in BAY {
            let Some(&part) = registry.parts_by_name.get(*name) else { continue };
            let hidden = s.hide.contains(name);
            if let Ok(mut v) = shown.get_mut(part) {
                *v = if hidden { Visibility::Hidden } else { Visibility::Inherited };
            }
            for e in std::iter::once(part).chain(children.iter_descendants(part)) {
                if hidden {
                    commands.entity(e).insert(ColliderDisabled);
                } else {
                    commands.entity(e).remove::<ColliderDisabled>();
                }
            }
        }
        cab.window_crank_l_turns = s.window_turns;
        cab.cabin_light_on = s.cab_on;
        sim.ignition_on = s.cab_on || s.wipers;
        sim.headlights_on = s.lights;
        if s.wipers {
            (cab.ignition_pos, cab.wiper_mode) = (IgnitionPos::Acc, WiperMode::Slow);
        } else {
            let key = if s.cab_on { IgnitionPos::Acc } else { IgnitionPos::Off };
            (cab.ignition_pos, cab.wiper_mode) = (key, WiperMode::Off);
        }
        let ready = qa.frame > SETTLE && (!s.wipers || cab.wiper_angle > 0.90);
        if ready {
            println!("QA shot {} wiper {:.2}", s.name, cab.wiper_angle);
            for name in ["Part_Door_Glass_FR", "Part_Body_GloveboxLid", "Part_Body_FoldingTable"] {
                if let Some(g) = registry.parts_by_name.get(name).and_then(|e| globals.get(*e).ok()) {
                    let at = van.affine().inverse().transform_point3(g.translation());
                    let up = van.rotation().inverse() * (g.rotation() * Vec3::Y);
                    println!("QA part {name} at {at:.3} up {up:.3}");
                }
            }
            // Where the loose items have come to rest, once, before the first garage view.
            if s.name == "24_workbench" {
                for (name, at) in &items {
                    println!("QA item {name} at {:.3}", at.translation());
                }
            }
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(format!("{}/{}.png", qa.dir, s.name)));
            (qa.step, qa.frame) = (qa.step + 1, 0);
        }
        return;
    }
    for mut h in &mut hinges {
        h.is_open = false;
    }
    if let Some((name, off)) = HANDLES.get(qa.step - SHOTS.len()) {
        let Some(at) = registry.anchors_by_name.get(*name).and_then(|a| globals.get(a.entity).ok()) else {
            println!("QA handle {name}: ANCHOR MISSING");
            (qa.step, qa.frame) = (qa.step + 1, 0);
            return;
        };
        aim(at.translation() + van.rotation() * *off, at.translation());
        if qa.frame > SETTLE {
            println!("QA handle {name}: kind {:?} title {:?}", target.kind, target.title);
            (qa.step, qa.frame) = (qa.step + 1, 0);
        }
    } else if qa.frame > 60 {
        exit.write(AppExit::Success);
    }
}
