//! The garage hoist: a button on the wall lifts the body off the frame and sets it back down.
//!
//! The body goes up with everything fitted to it, by raising the node its parts hang under. A few
//! things reach from the body down to the frame or the engine and have to come off first.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart, VehicleHeadlightSpot, VehicleModule, WiringConnector};
use super::body_layout::{self, DoorwayCollider, FLOOR_Y};
use super::engine_sim::EngineSimState;
use super::flexible_wiring::{DynamicWireCable, cable_ends};
use super::gearbox_sim::listed;
use super::i18n::{Arg, LocKey, Msg};
use super::inventory::{HandsState, MechanicSfx, PhysicalItem, item_name};
use super::player::FirstPersonPlayer;

/// How high the hoist takes the body: its floor clears the head of whoever walks under it.
pub const LIFT_M: f32 = 1.5;
const SPEED_M_S: f32 = 0.6;

/// What joins the body to the frame and the engine.
const LINKS: [&str; 6] = [
    "Part_Body_SteeringColumn",
    "Part_Drive_GearLever",
    "Part_Drive_TransferLever_4WD",
    "Part_Drive_TransferLever_LowRange",
    "Part_UMZ417_RadiatorHose_Upper",
    "Part_UMZ417_RadiatorHose_Lower",
];

/// Parts and terminals of other models that are screwed to the body and go up with it.
const BODY_PARTS: [&str; 6] = [
    "Part_Elec_Battery_12V",
    "Part_Elec_FuseBox",
    "Part_Elec_StarterRelay",
    "Part_Elec_VoltageRegulator",
    "Part_UMZ417_HeadlightBulb_L",
    "Part_UMZ417_HeadlightBulb_R",
];
const BODY_TERMINALS: [&str; 7] = [
    "Conn_Battery_Pos",
    "Conn_Battery_Neg",
    "Conn_FuseBox",
    "Conn_Headlight_L",
    "Conn_Headlight_R",
    "Conn_Taillight_L",
    "Conn_Taillight_R",
];

#[derive(Resource, Default, Debug)]
pub struct BodyLift {
    /// Where the body is meant to be.
    pub raised: bool,
    /// How high it is now.
    pub height: f32,
    /// The wall button was pressed.
    pub pressed: bool,
}

impl BodyLift {
    /// Off the frame, or on its way.
    pub fn up(&self) -> bool {
        self.raised || self.height > 0.0
    }
}

#[derive(Component)]
pub struct BodyHoistButton;

pub struct BodyLiftPlugin;

impl Plugin for BodyLiftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BodyLift>()
            .add_systems(Startup, spawn_button)
            .add_systems(Update, (gather_body, press_button, move_body, hide_stretched_wires).chain());
    }
}

/// On the pier left of the gates, seen from inside the garage.
fn spawn_button(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut paint = |color: Color| mats.add(StandardMaterial { base_color: color, ..default() });
    let (yellow, red) = (paint(Color::srgb(0.85, 0.62, 0.05)), paint(Color::srgb(0.7, 0.05, 0.03)));
    commands.spawn((
        Name::new("Garage_BodyHoist"),
        BodyHoistButton,
        Mesh3d(meshes.add(Cuboid::new(0.20, 0.30, 0.06))),
        MeshMaterial3d(yellow),
        RigidBody::Static,
        Collider::cuboid(0.24, 0.34, 0.14),
        Transform::from_xyz(2.48, 1.30, 4.68),
        children![(
            Mesh3d(meshes.add(Cuboid::new(0.09, 0.09, 0.04))),
            MeshMaterial3d(red),
            Transform::from_xyz(0.0, 0.0, -0.045),
        )],
    ));
}

/// Hangs the body-mounted things of the other models under the body's node, once after loading.
fn gather_body(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    mut parts_q: Query<&mut DetachablePart>,
    terminals_q: Query<(Entity, &WiringConnector)>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    let shell = registry.parts_by_name.get("Part_Body_MainShell");
    let Some(body) = shell.and_then(|&e| parts_q.get(e).ok()).and_then(|p| p.mount_parent) else {
        return;
    };
    *done = true;
    for name in BODY_PARTS {
        let Some(&part) = registry.parts_by_name.get(name) else { continue };
        let Ok(mut p) = parts_q.get_mut(part) else { continue };
        p.mount_parent = Some(body);
        if p.installed {
            commands.entity(part).insert(ChildOf(body));
        }
    }
    for (terminal, conn) in &terminals_q {
        if BODY_TERMINALS.contains(&conn.name.as_str()) {
            commands.entity(terminal).insert(ChildOf(body));
        }
    }
}

/// The parts that still join the body to what stays behind.
fn links<'a>(parts: impl IntoIterator<Item = &'a DetachablePart>) -> Vec<&'a str> {
    let mut left: Vec<&str> =
        parts.into_iter().filter(|p| p.installed).map(|p| p.name.as_str()).filter(|n| LINKS.contains(n)).collect();
    left.sort_unstable();
    left
}

/// What the button says under the crosshair.
pub fn hoist_hint<'a>(lift: &BodyLift, parts: impl IntoIterator<Item = &'a DetachablePart>) -> Msg {
    if lift.up() {
        return LocKey::HoistIsUp.into();
    }
    let left = links(parts);
    match left.len() {
        0 => LocKey::HoistReady.into(),
        n => LocKey::HoistHeldBy.with(n).with(listed(&left)),
    }
}

fn press_button(
    mut lift: ResMut<BodyLift>,
    mut hands: ResMut<HandsState>,
    engine: Res<EngineSimState>,
    registry: Res<BukhankaRegistry>,
    parts_q: Query<&DetachablePart>,
    van_q: Query<&GlobalTransform, With<BukhankaRoot>>,
    player_q: Query<&GlobalTransform, With<FirstPersonPlayer>>,
    items_q: Query<(Entity, &PhysicalItem, &GlobalTransform, Option<&DetachablePart>)>,
) {
    if !lift.pressed {
        return;
    }
    lift.pressed = false;
    let Some(van) = registry.root.and_then(|r| van_q.get(r).ok()) else {
        return;
    };
    let van_at = van.compute_transform();
    let into_van = van.affine().inverse();
    let player = player_q.single().ok().map(|p| into_van.transform_point3(p.translation()));
    let refusal: Option<Msg> = if van_at.translation.xz().length() > 1.5 || van.up().y < 0.95 {
        Some(LocKey::HoistNotOnPit.into())
    } else if engine.running {
        Some(LocKey::HoistEngineRunning.into())
    } else if !lift.raised {
        let left = links(&parts_q);
        // What lies loose in the cab or the cargo bay would be left in mid-air.
        let carried: Vec<Entity> = hands.main_hand.into_iter().chain(hands.off_hand).collect();
        let loose: Vec<Arg> = items_q
            .iter()
            .filter(|(e, item, at, part)| {
                let p = into_van.transform_point3(at.translation());
                // Stray bolts are too small to hold anything up.
                item.weight_kg >= 0.3
                    && !carried.contains(e)
                    && !part.is_some_and(|p| p.installed)
                    && p.x.abs() < 0.9
                    && (FLOOR_Y - 0.05..2.4).contains(&p.y)
                    && (-2.05..1.65).contains(&p.z)
            })
            .take(3)
            .map(|(_, item, ..)| item_name(&item.label))
            .collect();
        if !left.is_empty() {
            Some(LocKey::HoistHeldBy.with(left.len()).with(listed(&left)))
        } else if !loose.is_empty() {
            Some(LocKey::HoistCabNotEmpty.with(Arg::List(loose)))
        } else if player.is_some_and(|p| p.x.abs() < 0.96 && p.z.abs() < 2.1 && p.y > FLOOR_Y) {
            Some(LocKey::HoistPlayerInside.into())
        } else {
            None
        }
    } else {
        // Someone down in the pit is safe; on the garage floor they would be crushed.
        player
            .is_some_and(|p| p.x.abs() < 1.2 && p.z.abs() < 2.4 && p.y > 0.2)
            .then(|| LocKey::HoistPlayerUnder.into())
    };
    if let Some(why) = refusal {
        hands.notify(why);
        // A list takes longer to read.
        hands.toast_timer = 8.0;
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return;
    }
    lift.raised = !lift.raised;
    hands.notify(if lift.raised { LocKey::HoistRaising } else { LocKey::HoistLowering });
    hands.push_sfx(MechanicSfx::SwitchClick);
}

#[allow(clippy::type_complexity)]
fn move_body(
    mut commands: Commands,
    time: Res<Time>,
    mut lift: ResMut<BodyLift>,
    registry: Res<BukhankaRegistry>,
    modules_q: Query<(Entity, &super::assets::ModuleSceneRoot)>,
    mut tf_q: Query<&mut Transform>,
    // Everything else that belongs to the body and is a child of the van itself.
    extras_q: Query<(Entity, &Name, Has<DoorwayCollider>, Has<VehicleHeadlightSpot>), With<ChildOf>>,
    parents_q: Query<&ChildOf>,
) {
    let target = if lift.raised { LIFT_M } else { 0.0 };
    if lift.height == target || !registry.vehicle_ready {
        return;
    }
    let Some(root) = registry.root else { return };
    let before = lift.height;
    let step = SPEED_M_S * time.delta_secs();
    lift.height = if target > before { (before + step).min(target) } else { (before - step).max(target) };
    let moved = lift.height - before;

    let body = modules_q.iter().filter(|(_, m)| m.module == VehicleModule::BodyBukhanka).map(|(e, _)| e);
    let extras = extras_q
        .iter()
        .filter(|(e, name, doorway, spot)| {
            let ours = *doorway
                || *spot
                || name.as_str() == "Partition_Player"
                || name.as_str().starts_with("CargoBay_");
            ours && parents_q.get(*e).is_ok_and(|p| p.parent() == root)
        })
        .map(|(e, ..)| e);
    for entity in body.chain(extras) {
        if let Ok(mut tf) = tf_q.get_mut(entity) {
            tf.translation.y += moved;
        }
    }

    if before == 0.0 {
        commands.entity(root).insert(body_layout::raised_chassis_collider(LIFT_M));
    } else if lift.height == 0.0 {
        commands.entity(root).insert(body_layout::chassis_collider());
    }
}

/// A wire with one end on the body and the other left below would stretch across the gap.
fn hide_stretched_wires(lift: Res<BodyLift>, mut wires_q: Query<(&DynamicWireCable, &mut Visibility)>) {
    for (wire, mut seen) in &mut wires_q {
        let (a, b) = cable_ends(wire.cable);
        let split = BODY_TERMINALS.contains(&a) != BODY_TERMINALS.contains(&b);
        let wanted = if split && lift.up() { Visibility::Hidden } else { Visibility::Inherited };
        seen.set_if_neq(wanted);
    }
}
