use avian3d::prelude::*;
use bevy::camera::primitives::Aabb;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use std::collections::VecDeque;

use super::assets::{
    FastenerLibrary,    BoltSocket, BukhankaRegistry, DetachablePart, HingeFollower, HingeKind, HingePart, JackArmPivot, JackStage,
    ParsedColliderProxy, WheelCorner, WiringConnector, WorkshopSpawnQueue,
};
use super::bolts::{HANDFUL, LooseFastener, pullable, spawn_fastener};
use super::cab_controls::{CabControl, CabControlsState, trigger_cab_control};
use super::cargo::{CargoLocked, lock_resting_cargo, spill_cargo, unlock_cargo};
use super::environment::{GarageGate, GarageLightsState, WorkLampHook};
use super::flexible_wiring::{
    CableEnd, CablePlug, DynamicWireCable, FlexibleWiringState, Harness, HeldCable, HeldEnd, cable_id,
    nearest_end, terminal_name,
};
use super::impact_audio::QuietFor;
use super::input::{Action, Actions};
use super::i18n::{Arg, LocKey, Msg};
use super::fluids::{
    CATCH_M, FUNNEL_CATCH_M, FluidAssets, FluidContainer, FluidKind, FluidServicePoint, OilDrainPanMarker, SPILL_SHARE, ServicePointKind,
    FUNNEL_MOUTH_M, FUNNEL_STEM_M, RAG_L, SpillDecal, VehicleFluids, pour_amount, puddle_radius, ray_miss, slick_scale, spawn_fluid_droplet, wipe_litres,
    spawn_pour_stream,
};
use super::gearbox_sim::{case_bolt_prefix, 
    ENGINE_BLOCK, PartAssemblySocket, PartCondition, check_removal_interlock, install_blocker, spawn_assembly_socket,
};
use super::orders::OrdersState;
use super::wear::{interchangeable, kind_of};
use super::detach::{
    DetachWorld, HullSources, LooseBody, LooseComponents, box_inertia, detach_part, guard_released_items,
    ClearOfVehicle, SOLID_LAYERS, item_material, let_go, loose_layers, pulled_back, seen_from, stops_items,
};
use super::body_layout::DoorwayCollider;
use super::hands::{
    CarryClass, Dragged, carry, drag_heavy, leaves_a_hand_free, let_go_of_drag, promote_off_hand, start_drag,
};
use super::messages::{PartDetached, PartInstalled};
use super::wrench::{
    Fit, FittedSocket, STROKE_S, ToolAnchors, ToolStroke, bolt_mesh_pose, drop_socket, fit_socket, take_socket_off,
    tool_fits, work_the_tool,
};
use super::assets::build_convex_collider;
use super::storage::{LidPick, Refusal, Stowed, bounds, pack_check, slot_pose, stow, tuck_away, unstow};
use super::shelf_items::{RestPose, ShopDisplay, ShopState, SpawnedId, deliver, rest_pose, shelf_item};
use super::tire_physics::{ChainSet, FootPumpProp, Tyre};
use super::wheels::{index_of, is_tyre, is_wheel, rim_of, tyre_of};

/// Explicit Avian3D collision layers so dropped/held tools NEVER push or launch the player into the sky!
#[derive(PhysicsLayer, Default, Clone, Copy, Debug)]
pub enum SimLayer {
    #[default]
    World,
    Player,
    Item,
    Vehicle,
    /// Steps and closed leaves in the van's doorways, for the player only (see `body_layout`).
    Doorway,
    /// Floor, walls and closed leaves of the cargo bay, for loose items and the player (see `cargo`).
    CargoBay,
}

/// Real-world physical size classification controlling one-hand carry, two-hand carry & backpack fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemSizeClass {
    /// Fits inside `Item_Backpack_Canvas` & `Tool_Toolbox_Metal` (one-hand).
    Small,
    /// Medium hand carry (doesn't fit inside backpack pockets cleanly if bulky).
    Medium,
    /// Two-handed heavy carry — rejected by backpack! (20L jerrycan, wheels, engine block, gearbox, doors).
    Heavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JackKind {
    /// Classic compact 2-ton red bottle jack (max lift 28 cm, single corner).
    Bottle2T,
    /// Heavy cobalt-blue 5-ton dual-stage bottle jack (max lift 38 cm, high force).
    Bottle5T,
    /// Rolling hydraulic garage trolley floor jack (max lift 46 cm, lifts entire axle pair!).
    FloorTrolley,
}

impl JackKind {
    pub fn specs(self) -> (f32, f32, f32, LocKey) {
        // (max_lift_m, step_lift_m, max_force_N, label)
        match self {
            Self::Bottle2T => (0.28, 0.07, 24_000.0, LocKey::InvJackBottle2T),
            Self::Bottle5T => (0.38, 0.075, 38_000.0, LocKey::InvJackBottle5T),
            Self::FloorTrolley => (0.46, 0.09, 48_000.0, LocKey::InvJackTrolley),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkshopKind {
    Toolbox,
    Wrench(u8),
    /// With the size of the socket on its drive.
    Ratchet(Option<u8>),
    Socket(u8),
    Screwdriver,
    SparkPlugWrench,
    LugWrench,
    Hammer,
    Pliers,
    OilFilterWrench,
    BottleJack(JackKind),
    WorkLamp,
    OilDrainPan,
    Jerrycan20L,
    MotorOil5L,
    Coolant5L,
    Funnel,
    Rag,
    Backpack,
    FootPump,
    /// A part or a set of chains off the shelf: carried, not fitted to anything.
    Spare,
    VehiclePart,
    /// Loose bolts or lug nuts (see `bolts`).
    Fastener,
}

impl WorkshopKind {
    pub fn is_jack(self) -> bool {
        matches!(self, Self::BottleJack(_))
    }

    pub fn jack_kind(self) -> Option<JackKind> {
        match self {
            Self::BottleJack(k) => Some(k),
            _ => None,
        }
    }
}

/// Attached to every physically graspable/droppable world item (`Tool_*`, `Item_*`, detached `Part_*`).
#[derive(Component, Debug, Clone)]
pub struct PhysicalItem {
    pub label: String,
    pub kind: WorkshopKind,
    pub weight_kg: f32,
    pub volume_l: f32,
    pub size: ItemSizeClass,
    pub stowed_in: Option<Entity>,
    pub hung_on: Option<Entity>,
}

/// Physical storage container (`Item_Backpack_Canvas`, `Tool_Toolbox_Metal`) — NO magic list menu!
#[derive(Component, Debug, Clone)]
pub struct StorageContainer {
    pub max_kg: f32,
    pub max_volume_l: f32,
    pub stored_items: Vec<Entity>,
    pub allow_medium: bool,
    /// The poses of its `Anchor_Slot_*` nodes, in their order.
    pub slots: Vec<Transform>,
}

impl StorageContainer {
    pub fn current_kg(&self, items: &Query<&PhysicalItem>) -> f32 {
        self.stored_items
            .iter()
            .filter_map(|e| items.get(*e).ok().map(|p| p.weight_kg))
            .sum()
    }

    pub fn current_volume(&self, items: &Query<&PhysicalItem>) -> f32 {
        self.stored_items
            .iter()
            .filter_map(|e| items.get(*e).ok().map(|p| p.volume_l))
            .sum()
    }
}

/// Marker on the glowing point light mounted inside `Tool_WorkLamp`.
#[derive(Component)]
pub struct PortableWorkLampLight;

/// Active hydraulic jack instance tracked in `JackState` (supports lifting multiple corners at once!).
#[derive(Debug, Clone)]
pub struct ActiveJack {
    pub entity: Entity,
    pub kind: JackKind,
    pub placed_corner: Option<WheelCorner>,
    /// `Some(true)` = centered under Front Axle diff (lifts FL+FR together); `Some(false)` = Rear Axle diff (RL+RR).
    pub lift_axle_pair: Option<bool>,
    /// How far the saddle has risen; it follows `lift_target` as the pump works.
    pub lift_height: f32,
    pub lift_target: f32,
    /// The point of the van over this jack and its height when the saddle met it, set by `jacks.rs`.
    pub saddle: Option<(Vec3, f32)>,
    pub max_lift: f32,
    pub step_lift: f32,
    pub max_force: f32,
}

/// Multi-jack hydraulic state supporting 2T Bottle Jack, 5T Heavy Bottle Jack & Rolling Trolley Floor Jack.
#[derive(Resource, Default, Debug, Clone)]
pub struct JackState {
    pub jacks: Vec<ActiveJack>,
}

impl ActiveJack {
    /// Lets go of the van: down, and under nothing.
    pub fn release(&mut self) {
        (self.lift_height, self.lift_target, self.saddle) = (0.0, 0.0, None);
        (self.placed_corner, self.lift_axle_pair) = (None, None);
    }
}

impl JackState {
    pub fn register(&mut self, entity: Entity, kind: JackKind) {
        if self.jacks.iter().any(|j| j.entity == entity) {
            return;
        }
        let (max_lift, step_lift, max_force, _) = kind.specs();
        self.jacks.push(ActiveJack {
            entity,
            kind,
            placed_corner: None,
            lift_axle_pair: None,
            lift_height: 0.0,
            lift_target: 0.0,
            saddle: None,
            max_lift,
            step_lift,
            max_force,
        });
    }

    pub fn is_corner_lifted(&self, corner: WheelCorner, min_h: f32) -> bool {
        let is_front = matches!(corner, WheelCorner::FrontLeft | WheelCorner::FrontRight);
        self.jacks.iter().any(|j| {
            j.lift_height >= min_h
                && (j.placed_corner == Some(corner) || j.lift_axle_pair == Some(is_front))
        })
    }

    pub fn max_lift_any(&self) -> f32 {
        self.jacks
            .iter()
            .map(|j| j.lift_height)
            .fold(0.0_f32, f32::max)
    }

    pub fn clear_entity(&mut self, ent: Entity) {
        if let Some(j) = self.jacks.iter_mut().find(|j| j.entity == ent) {
            j.release();
        }
    }

    pub fn lift_for_kind(&self, kind: JackKind) -> f32 {
        self.jacks
            .iter()
            .filter(|j| j.kind == kind)
            .map(|j| j.lift_height)
            .fold(0.0_f32, f32::max)
    }
}

/// What a fluid container weighs empty; with what is in it, that is its weight.
#[derive(Component, Debug)]
pub struct ItemMass {
    pub empty_kg: f32,
}

/// A container is heavy by what is in it, loose or riding as cargo.
#[allow(clippy::type_complexity)]
fn weigh_containers(
    mut q: Query<
        (
            &FluidContainer,
            &ItemMass,
            &mut PhysicalItem,
            Option<&mut Mass>,
            Option<&mut AngularInertia>,
            Option<&mut CargoLocked>,
        ),
        Changed<FluidContainer>,
    >,
) {
    for (content, own, mut item, mass, inertia, locked) in &mut q {
        let kg = own.empty_kg + content.liters * content.kind.density_kg_per_l();
        if (kg - item.weight_kg).abs() < 1e-4 {
            continue;
        }
        let share = kg / item.weight_kg.max(0.01);
        item.weight_kg = kg;
        if let Some(mut mass) = mass {
            mass.0 = kg;
        }
        if let Some(mut inertia) = inertia {
            inertia.principal *= share;
        }
        // Cargo has no body of its own: the van weighs it by what is written here.
        if let Some(mut locked) = locked {
            locked.mass_kg = kg;
            locked.inertia *= share;
        }
    }
}

/// The rag's cloth as it was clean, kept so that a soaked one can be darkened on a copy of its own.
#[derive(Component)]
struct RagCloth(Handle<StandardMaterial>);

fn soil_rags(
    mut commands: Commands,
    rags: Query<(Entity, &PhysicalItem, &FluidContainer), Changed<FluidContainer>>,
    children_q: Query<&Children>,
    cloth_q: Query<(&MeshMaterial3d<StandardMaterial>, Option<&RagCloth>)>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let Some(mut materials) = materials else {
        return;
    };
    for (rag, _, held) in rags.iter().filter(|(_, item, _)| item.kind == WorkshopKind::Rag) {
        let dirt = (held.liters / held.max_liters).clamp(0.0, 1.0);
        let meshes: Vec<Entity> = std::iter::once(rag).chain(children_q.iter_descendants(rag)).collect();
        for mesh in meshes {
            let Ok((worn, cloth)) = cloth_q.get(mesh) else {
                continue;
            };
            let clean = cloth.map_or_else(|| worn.0.clone(), |c| c.0.clone());
            let Some(mut soiled) = materials.get(&clean).cloned() else {
                continue;
            };
            soiled.base_color = soiled.base_color.mix(&held.kind.color().with_alpha(1.0).darker(0.2), dirt * 0.85);
            soiled.perceptual_roughness = soiled.perceptual_roughness.lerp(0.25, dirt);
            // The first time it is soiled the cloth gets a material of its own.
            if cloth.is_none() {
                commands.entity(mesh).insert((MeshMaterial3d(materials.add(soiled)), RagCloth(clean)));
            } else if let Some(mut own) = materials.get_mut(&worn.0) {
                *own = soiled;
            }
        }
    }
}

/// State of the player's physical hands, worn backpack, tool animation & status feedback toast.
#[derive(Resource, Default, Debug, Clone)]
pub struct HandsState {
    pub main_hand: Option<Entity>,
    /// One stack of bolts in the left hand, while the right holds a tool.
    pub off_hand: Option<Entity>,
    pub worn_backpack: Option<Entity>,
    /// A thing too heavy to lift that the hands pull along, and how far ahead of the player.
    pub dragging: Option<Entity>,
    pub drag_distance: f32,
    /// How far the dragged thing may be before it slips.
    pub drag_limit: f32,
    /// What the hands hold, with whatever is inside it.
    pub held_kg: f32,
    /// The hands and the worn backpack together.
    pub carried_weight_kg: f32,
    pub use_anim_timer: f32,
    pub bolt_repeat_timer: f32,
    /// The stroke the held tool is making on a bolt.
    pub stroke: Option<ToolStroke>,
    pub pour_tilt: f32,
    /// The switch just clicked, and how long the hand stays out to it.
    pub touch: Option<(Entity, f32)>,
    pub toast: Option<Msg>,
    pub toast_timer: f32,
    /// Brief one-shot SFX requests consumed by `FxAudioPlugin`.
    pub pending_sfx: VecDeque<MechanicSfx>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MechanicSfx {
    RatchetClick,
    MetalDrop,
    DoorSlam,
    PourGlug,
    DripPlink,
    SwitchClick,
    JackPump,
    WipeRag,
    BackpackZip,
    ErrorBuzz,
    GearGrind,
    TireHiss,
    TireThump,
}

impl HandsState {
    /// What the hands are busy with: the thing held, or the one being dragged.
    pub fn carried(&self) -> Option<Entity> {
        self.main_hand.or(self.dragging)
    }

    pub fn notify(&mut self, msg: impl Into<Msg>) {
        self.toast = Some(msg.into());
        self.toast_timer = 2.6;
    }

    pub fn push_sfx(&mut self, sfx: MechanicSfx) {
        if self.pending_sfx.len() < 8 {
            self.pending_sfx.push_back(sfx);
        }
    }
}

/// What the player's center-screen raycast is currently looking at, for the HUD to show.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct InteractionTarget {
    pub entity: Option<Entity>,
    pub kind: InteractKind,
    pub title: Msg,
    /// What there is to know about it, the most telling first.
    pub info: Vec<Msg>,
    /// What the keys do to it, three at most.
    pub actions: Vec<Msg>,
    /// What it takes to work on it.
    pub tool: Option<ToolReq>,
    /// The fasteners holding it: tight and in all.
    pub bolts: Option<(u8, u8)>,
    /// From 0 to 1.
    pub condition: Option<f32>,
    pub pressure_bar: Option<f32>,
    pub leak: bool,
    /// False where what the hands hold cannot go.
    pub valid: bool,
}

impl Default for InteractionTarget {
    fn default() -> Self {
        Self {
            entity: None,
            kind: InteractKind::None,
            title: Msg::default(),
            info: Vec::new(),
            actions: Vec::new(),
            tool: None,
            bolts: None,
            condition: None,
            pressure_bar: None,
            leak: false,
            valid: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolReq {
    /// A wrench or socket of this many millimetres.
    Wrench(u8),
    LugWrench,
    Screwdriver,
    OilFilterWrench,
    SparkPlugWrench,
    FootPump,
    Rag,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractKind {
    #[default]
    None,
    Item,
    Bolt,
    Part,
    Connector,
    /// A display on the shop shelf.
    ShopItem,
    Hinge,
    DoorHandle,
    Gate,
    LightSwitch,
    BodyHoist,
    LampHook,
    FluidPoint,
    Spill,
    DriverSeat,
    CabControl,
    AssemblySocket,
    JackPlacement,
}

/// Physical tools, rigid-body drops, two-handed weight carry, bottle jack lifting,
/// and wearable canvas backpack (`Item_Backpack_Canvas`).
pub struct PhysicalInventoryPlugin;

impl Plugin for PhysicalInventoryPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PartDetached>()
            .add_message::<PartInstalled>()
            .init_resource::<HandsState>()
            .init_resource::<JackState>()
            .init_resource::<InteractionTarget>()
            .init_resource::<super::vehicle_mass::VehicleMassReadout>()
            .init_resource::<Harness>()
            .init_resource::<HeldCable>()
            .init_resource::<OrdersState>()
            .init_resource::<ShopState>()
            .init_resource::<WorkshopSpawnQueue>()
            .add_systems(
                Update,
                (
                    place_workshop_props,
                    animate_hinges_and_jack,
                    animate_hinge_followers,
                    handle_mechanic_interactions,
                    super::detach::refit_loose_wheels,
                    handle_drop_pack_backpack_keys,
                    tuck_away,
                    take_socket_off,
                    promote_off_hand,
                    weigh_containers,
                    soil_rags,
                    update_carried_weight,
                )
                    .chain(),
            )
            .add_systems(FixedUpdate, (guard_released_items, drag_heavy, lock_resting_cargo, spill_cargo).chain())
            // Lock held item transform + Avian3D Position/Rotation AFTER PhysicsSystems::Writeback
            // and BEFORE Transform propagation so physics writeback NEVER snaps held parts back to (0,0,0)!
            .add_systems(
                PostUpdate,
                (sync_held_item_transform, work_the_tool)
                    .chain()
                    .after(super::player::update_mouse_look_and_cab_cam)
                    .after(PhysicsSystems::Writeback)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

fn classify_workshop_item(name: &str) -> (WorkshopKind, f32, f32, ItemSizeClass, Option<FluidContainer>) {
    if let Some(item) = shelf_item(name) {
        return (item.kind, item.weight_kg, item.volume_l, item.size, None);
    }
    match name {
        "Tool_Toolbox_Metal" => (WorkshopKind::Toolbox, 5.2, 16.0, ItemSizeClass::Medium, None),
        "Tool_Wrench_10mm" => (WorkshopKind::Wrench(10), 0.14, 0.20, ItemSizeClass::Small, None),
        "Tool_Wrench_13mm" => (WorkshopKind::Wrench(13), 0.20, 0.28, ItemSizeClass::Small, None),
        "Tool_Wrench_17mm" => (WorkshopKind::Wrench(17), 0.32, 0.42, ItemSizeClass::Small, None),
        "Tool_Wrench_19mm" => (WorkshopKind::Wrench(19), 0.42, 0.52, ItemSizeClass::Small, None),
        "Tool_Ratchet_Handle" => (WorkshopKind::Ratchet(None), 0.55, 0.50, ItemSizeClass::Small, None),
        "Tool_Socket_10mm" => (WorkshopKind::Socket(10), 0.08, 0.12, ItemSizeClass::Small, None),
        "Tool_Socket_13mm" => (WorkshopKind::Socket(13), 0.11, 0.14, ItemSizeClass::Small, None),
        "Tool_Socket_17mm" => (WorkshopKind::Socket(17), 0.15, 0.18, ItemSizeClass::Small, None),
        "Tool_Socket_19mm" => (WorkshopKind::Socket(19), 0.18, 0.22, ItemSizeClass::Small, None),
        "Tool_Screwdriver_Flat" => (WorkshopKind::Screwdriver, 0.22, 0.25, ItemSizeClass::Small, None),
        "Tool_SparkPlugWrench" => (WorkshopKind::SparkPlugWrench, 0.48, 0.65, ItemSizeClass::Small, None),
        "Tool_LugWrench_Cross" => (WorkshopKind::LugWrench, 2.4, 2.6, ItemSizeClass::Medium, None),
        "Tool_Hammer" => (WorkshopKind::Hammer, 0.95, 0.85, ItemSizeClass::Medium, None),
        "Tool_Pliers" => (WorkshopKind::Pliers, 0.34, 0.35, ItemSizeClass::Small, None),
        "Tool_OilFilterWrench" => (WorkshopKind::OilFilterWrench, 0.52, 0.65, ItemSizeClass::Small, None),
        "Tool_BottleJack" => (WorkshopKind::BottleJack(JackKind::Bottle2T), 6.2, 3.8, ItemSizeClass::Medium, None),
        "Tool_BottleJack_5T" => (WorkshopKind::BottleJack(JackKind::Bottle5T), 9.4, 5.2, ItemSizeClass::Medium, None),
        "Tool_FloorJack_Trolley" => (WorkshopKind::BottleJack(JackKind::FloorTrolley), 24.0, 14.0, ItemSizeClass::Heavy, None),
        "Tool_WorkLamp" => (WorkshopKind::WorkLamp, 0.90, 1.4, ItemSizeClass::Medium, None),
        "Tool_OilDrainPan" => (
            WorkshopKind::OilDrainPan,
            1.4,
            8.0,
            ItemSizeClass::Medium,
            Some(FluidContainer {
                kind: FluidKind::MotorOil,
                liters: 0.0,
                max_liters: 9.0,
            }),
        ),
        "Item_Jerrycan_20L" => (
            WorkshopKind::Jerrycan20L,
            19.0,
            20.0,
            ItemSizeClass::Heavy,
            Some(FluidContainer {
                kind: FluidKind::Gasoline,
                liters: 20.0,
                max_liters: 20.0,
            }),
        ),
        "Item_Canister_MotorOil_5L" => (
            WorkshopKind::MotorOil5L,
            4.8,
            5.0,
            ItemSizeClass::Medium,
            Some(FluidContainer {
                kind: FluidKind::MotorOil,
                liters: 5.0,
                max_liters: 5.0,
            }),
        ),
        "Item_Canister_Coolant_5L" => (
            WorkshopKind::Coolant5L,
            5.6,
            5.0,
            ItemSizeClass::Medium,
            Some(FluidContainer {
                kind: FluidKind::Coolant,
                liters: 5.0,
                max_liters: 5.0,
            }),
        ),
        "Item_Funnel" => (WorkshopKind::Funnel, 0.18, 0.6, ItemSizeClass::Small, None),
        "Item_Rag" => (
            WorkshopKind::Rag,
            0.16,
            0.3,
            ItemSizeClass::Small,
            Some(FluidContainer {
                kind: FluidKind::MotorOil,
                liters: 0.0,
                max_liters: RAG_L,
            }),
        ),
        "Item_Backpack_Canvas" => (WorkshopKind::Backpack, 1.2, 14.0, ItemSizeClass::Medium, None),
        _ => (WorkshopKind::VehiclePart, 4.0, 4.0, ItemSizeClass::Heavy, None),
    }
}

fn spawn_pose_for_item(name: &str) -> (Vec3, Quat) {
    let wb_y = 0.94_f32;
    match name {
        "Tool_Toolbox_Metal" => (Vec3::new(-3.95, 0.91, -4.48), Quat::IDENTITY),
        "Tool_Wrench_10mm" => (Vec3::new(-3.16, wb_y, -4.30), Quat::IDENTITY),
        "Tool_Wrench_13mm" => (Vec3::new(-2.98, wb_y, -4.30), Quat::IDENTITY),
        "Tool_Wrench_17mm" => (Vec3::new(-2.78, wb_y, -4.30), Quat::IDENTITY),
        "Tool_Wrench_19mm" => (Vec3::new(-2.56, wb_y, -4.30), Quat::IDENTITY),
        "Tool_Ratchet_Handle" => (Vec3::new(-3.18, wb_y + 0.02, -4.60), Quat::IDENTITY),
        "Tool_Socket_10mm" => (Vec3::new(-2.92, wb_y + 0.02, -4.60), Quat::IDENTITY),
        "Tool_Socket_13mm" => (Vec3::new(-2.80, wb_y + 0.02, -4.60), Quat::IDENTITY),
        "Tool_Socket_17mm" => (Vec3::new(-2.68, wb_y + 0.02, -4.60), Quat::IDENTITY),
        "Tool_Socket_19mm" => (Vec3::new(-2.56, wb_y + 0.02, -4.60), Quat::IDENTITY),
        "Tool_Screwdriver_Flat" => (Vec3::new(-2.32, wb_y + 0.01, -4.32), Quat::IDENTITY),
        "Tool_Pliers" => (Vec3::new(-2.12, wb_y + 0.01, -4.32), Quat::IDENTITY),
        "Tool_OilFilterWrench" => (Vec3::new(-1.90, wb_y + 0.01, -4.32), Quat::IDENTITY),
        "Tool_SparkPlugWrench" => (Vec3::new(-2.30, 1.15, -4.68), Quat::IDENTITY),
        "Tool_Hammer" => (Vec3::new(-1.76, wb_y + 0.02, -4.62), Quat::IDENTITY),
        "Item_Funnel" => (Vec3::new(-3.42, 0.92, -4.74), Quat::IDENTITY),
        "Item_Rag" => (Vec3::new(-2.06, 0.92, -4.72), Quat::IDENTITY),
        // Clear of the workbench leg at x = -1.52, which used to throw the bag into the pit.
        "Item_Backpack_Canvas" => (Vec3::new(-1.05, 0.23, -4.22), Quat::from_rotation_y(0.35)),
        "Tool_BottleJack" => (Vec3::new(-1.55, 0.03, 1.12), Quat::IDENTITY),
        "Tool_BottleJack_5T" => (Vec3::new(1.62, 0.03, -1.18), Quat::IDENTITY),
        "Tool_FloorJack_Trolley" => (Vec3::new(-1.95, 0.02, -1.85), Quat::from_rotation_y(0.65)),
        "Tool_LugWrench_Cross" => (Vec3::new(-2.05, 0.04, 1.18), Quat::from_rotation_y(0.4)),
        "Tool_OilDrainPan" => (Vec3::new(-1.12, 0.03, 0.35), Quat::IDENTITY),
        "Tool_WorkLamp" => (Vec3::new(-1.30, 0.09, -3.55), Quat::IDENTITY),
        "Item_Jerrycan_20L" => (Vec3::new(2.25, 0.03, -3.80), Quat::from_rotation_y(-0.4)),
        "Item_Canister_MotorOil_5L" => (Vec3::new(-2.55, 0.03, -3.82), Quat::IDENTITY),
        "Item_Canister_Coolant_5L" => (Vec3::new(-2.95, 0.03, -3.82), Quat::IDENTITY),
        _ => (Vec3::new(-2.0, 0.5, -2.5), Quat::IDENTITY),
    }
}

fn collider_half_extents(size: ItemSizeClass, kind: WorkshopKind) -> Vec3 {
    match kind {
        WorkshopKind::Toolbox => Vec3::new(0.48, 0.22, 0.25),
        WorkshopKind::Backpack => Vec3::new(0.36, 0.44, 0.26),
        WorkshopKind::Jerrycan20L => Vec3::new(0.18, 0.48, 0.36),
        WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L => Vec3::new(0.14, 0.32, 0.22),
        WorkshopKind::OilDrainPan => Vec3::new(0.48, 0.11, 0.39),
        WorkshopKind::BottleJack(JackKind::Bottle2T) => Vec3::new(0.13, 0.22, 0.15),
        WorkshopKind::BottleJack(JackKind::Bottle5T) => Vec3::new(0.17, 0.26, 0.16),
        WorkshopKind::BottleJack(JackKind::FloorTrolley) => Vec3::new(0.28, 0.22, 0.68),
        WorkshopKind::WorkLamp => Vec3::new(0.11, 0.28, 0.11),
        WorkshopKind::LugWrench => Vec3::new(0.38, 0.05, 0.38),
        _ => match size {
            ItemSizeClass::Small => Vec3::new(0.10, 0.04, 0.20),
            ItemSizeClass::Medium => Vec3::new(0.18, 0.12, 0.26),
            ItemSizeClass::Heavy => Vec3::new(0.35, 0.28, 0.35),
        },
    }
}

/// Returns `(missing_steps, blocking_bolt_entities)` for removing `Part_Axle_Front` or `Part_Axle_Rear`.
/// Single source of truth shared by both the live crosshair prompt (`player.rs`) and click handler (`inventory.rs`).
pub(crate) fn axle_removal_blockers(
    is_front: bool,
    registry: &BukhankaRegistry,
    jack: &JackState,
    is_part_installed: impl Fn(&str) -> bool,
    is_bolt_tight: impl Fn(Entity) -> bool,
) -> (Vec<Msg>, Vec<Entity>, bool) {
    let mut steps: Vec<Msg> = Vec::new();
    let mut bolts = Vec::new();
    let push_matching_bolts = |prefixes: &[&str], out: &mut Vec<Entity>| -> usize {
        let mut added = 0;
        for (k, &e) in &registry.sockets_by_name {
            if prefixes.iter().any(|p| k.contains(p)) && is_bolt_tight(e) && !out.contains(&e) {
                out.push(e);
                added += 1;
            }
        }
        added
    };

    let (wl, wr, sl, sr, ds, lug_p, shock_p, ubolt_p, ds_p, c_l, c_r) = if is_front {
        (
            "Part_Wheel_Rim_FL", "Part_Wheel_Rim_FR",
            "Part_Susp_Shock_FL", "Part_Susp_Shock_FR",
            "Part_Drive_FrontDriveshaft",
            &["Lug_FL", "Lug_FR"][..],
            &["Shock_FL_Bot", "Shock_FR_Bot"][..],
            &["UBolt_Leaf_FL", "UBolt_Leaf_FR"][..],
            &["FrontDriveshaft_Diff_"][..],
            WheelCorner::FrontLeft, WheelCorner::FrontRight,
        )
    } else {
        (
            "Part_Wheel_Rim_RL", "Part_Wheel_Rim_RR",
            "Part_Susp_Shock_RL", "Part_Susp_Shock_RR",
            "Part_Drive_RearDriveshaft",
            &["Lug_RL", "Lug_RR"][..],
            &["Shock_RL_Bot", "Shock_RR_Bot"][..],
            &["UBolt_Leaf_RL", "UBolt_Leaf_RR"][..],
            &["RearDriveshaft_Diff_"][..],
            WheelCorner::RearLeft, WheelCorner::RearRight,
        )
    };

    let mut wheel_list: Vec<Arg> = Vec::new();
    if is_part_installed(wl) { wheel_list.push(c_l.key().into()); }
    if is_part_installed(wr) { wheel_list.push(c_r.key().into()); }
    if !wheel_list.is_empty() {
        push_matching_bolts(lug_p, &mut bolts);
        steps.push(LocKey::InvBlockWheels.with(Arg::List(wheel_list)));
    }

    let ds_bolts = if is_part_installed(ds) {
        push_matching_bolts(ds_p, &mut bolts)
    } else {
        0
    };
    if ds_bolts > 0 {
        steps.push(LocKey::InvBlockDriveshaft.with(ds_bolts));
    }

    let mut shock_bolts = 0;
    if is_part_installed(sl) {
        shock_bolts += push_matching_bolts(&[shock_p[0]], &mut bolts);
    }
    if is_part_installed(sr) {
        shock_bolts += push_matching_bolts(&[shock_p[1]], &mut bolts);
    }
    if shock_bolts > 0 {
        steps.push(LocKey::InvBlockShocks.with(shock_bolts));
    }

    let ubolts = push_matching_bolts(ubolt_p, &mut bolts);
    if ubolts > 0 {
        steps.push(LocKey::InvBlockUBolts.with(ubolts));
    }

    let supported_by_jack = jack.is_corner_lifted(c_l, 0.08) || jack.is_corner_lifted(c_r, 0.08);
    if !supported_by_jack {
        steps.push(LocKey::InvBlockJack.into());
    }

    (steps, bolts, supported_by_jack)
}

/// The windscreen, the side windows and the panes of the cab doors: no bolts, held by a rubber seal
/// that a screwdriver pries out.
pub(crate) fn is_sealed_glass(name: &str) -> bool {
    name == "Part_Body_Windshield"
        || name.starts_with("Part_Body_SideGlass_")
        || name.starts_with("Part_Door_Glass_")
}

/// Actionable UX hint for structural chassis parts that cannot be detached by hand: what the
/// crosshair says of one, and what a click on it says.
pub(crate) fn structural_part_hint(name: &str) -> Option<(Msg, Msg)> {
    let (hover, click) = match name {
        "Part_Frame_Ladder" => (LocKey::InvFrameHover, LocKey::InvFrameClick),
        "Part_Body_MainShell" => (LocKey::InvShellHover, LocKey::InvShellClick),
        "Part_Body_Seat_Driver" => (LocKey::InvSeatHover, LocKey::InvSeatClick),
        // Targetable like any part, but the driving code would not notice one gone.
        "Part_Pedal_Clutch" | "Part_Pedal_Brake" | "Part_Pedal_Gas" => (LocKey::InvPedalHover, LocKey::InvPedalClick),
        _ => return None,
    };
    Some((hover.into(), click.into()))
}

/// What to call an item by its `PhysicalItem::label`: the labels that code makes up are told apart
/// here, and anything else is looked up in the name tables.
pub fn item_name(label: &str) -> Arg {
    if label == "Ratchet Handle" {
        return Arg::name("Tool_Ratchet_Handle");
    }
    if let Some(mm) = label.strip_prefix("Ratchet + ").and_then(|rest| rest.strip_suffix(" mm")) {
        return LocKey::InvRatchetWithSocket.with(mm).into();
    }

    let (tyre, punctured) = label.strip_suffix(" (punctured)").map_or((label, false), |tyre| (tyre, true));
    let tyre = match tyre {
        "Summer Tyre" => Some(LocKey::InvTyreSummer),
        "Winter Tyre" => Some(LocKey::InvTyreWinter),
        "Studded Tyre" | "Studded Winter Tyre" => Some(LocKey::InvTyreStudded),
        "Chains Tyre" => Some(LocKey::InvTyreChains),
        _ => None,
    };
    if let Some(tyre) = tyre {
        return if punctured { LocKey::InvTyrePunctured.with(tyre).into() } else { tyre.into() };
    }

    // `LooseFastener::label()`: "lug nut", "lug nuts ×3", "13 mm bolt", "13 mm bolts ×3".
    let (thing, count) = label.split_once(" ×").map_or((label, None), |(thing, count)| (thing, Some(count)));
    match (thing, count, thing.strip_suffix(" mm bolt"), thing.strip_suffix(" mm bolts")) {
        ("lug nut", None, ..) => LocKey::InvLugNut.into(),
        ("lug nuts", Some(count), ..) => LocKey::InvLugNuts.with(count).into(),
        (_, None, Some(mm), _) => LocKey::InvBolt.with(mm).into(),
        (_, Some(count), _, Some(mm)) => LocKey::InvBolts.with(mm).with(count).into(),
        _ => Arg::name(label),
    }
}

/// Smart per-part carry grip offset & rotation so every detached Bukhanka part
/// (wiper, bumper, door, grille, headlight, wheel, spark plug, filter, gear) sits clearly in hand!
fn held_pose_for_part(name: &str) -> (Vec3, Quat) {
    // The engine's two big castings are held well out, or they fill the view.
    if name == ENGINE_BLOCK {
        (Vec3::new(0.0, -0.45, -1.05), Quat::IDENTITY)
    } else if name.contains("CylinderHead") {
        (Vec3::new(0.0, -0.32, -0.88), Quat::IDENTITY)
    } else if name.contains("Bumper") {
        (Vec3::new(0.0, -0.30, -1.18), Quat::from_euler(EulerRot::XYZ, 0.14, 0.0, 0.0))
    } else if name.contains("FrontGrille") {
        (Vec3::new(0.0, -0.22, -0.72), Quat::from_euler(EulerRot::XYZ, 0.12, 0.0, 0.0))
    } else if name.contains("Dipstick") {
        // Across the view, with the marked end where it can be read.
        (Vec3::new(-0.18, -0.13, -0.50), Quat::from_rotation_z(1.05))
    } else if name.contains("Wiper") {
        (Vec3::new(0.18, -0.20, -0.48), Quat::from_euler(EulerRot::XYZ, 0.25, 0.35, -0.30))
    } else if name.contains("FoldingTable") {
        (Vec3::new(0.0, -0.36, -0.92), Quat::from_euler(EulerRot::XYZ, 0.12, 0.0, 0.0))
    } else if name.contains("Door") && !name.contains("Door_Glass") {
        (Vec3::new(0.0, -0.30, -1.02), Quat::from_euler(EulerRot::XYZ, 0.08, 0.45, 0.0))
    } else if name.contains("Body_Windshield") || name.contains("Body_SideGlass_") || name.contains("Door_Glass") {
        (Vec3::new(0.0, -0.32, -1.05), Quat::from_euler(EulerRot::XYZ, 0.10, 0.0, 0.0))
    } else if name.contains("Body_Plate_") {
        (Vec3::new(0.10, -0.20, -0.55), Quat::from_euler(EulerRot::XYZ, 0.20, 0.0, 0.0))
    } else if name.contains("EngineDoghouse") {
        (Vec3::new(0.0, -0.30, -0.88), Quat::from_euler(EulerRot::XYZ, 0.10, 0.0, 0.0))
    } else if name.contains("Wheel_") {
        (Vec3::new(0.0, -0.30, -0.84), Quat::from_euler(EulerRot::XYZ, 0.0, 0.25, 0.0))
    } else if name.contains("Headlight") || name.contains("TurnSignal") || name.contains("Taillight") {
        (Vec3::new(0.16, -0.18, -0.50), Quat::from_euler(EulerRot::XYZ, 0.18, -0.25, 0.0))
    } else if name.contains("Mirror") || name.contains("GrabHandle") {
        (Vec3::new(0.16, -0.18, -0.52), Quat::from_euler(EulerRot::XYZ, 0.20, 0.20, 0.0))
    } else if name.contains("Radiator") {
        (Vec3::new(0.0, -0.26, -0.82), Quat::IDENTITY)
    } else if name.contains("Battery") || name.contains("Carburetor") {
        (Vec3::new(0.0, -0.26, -0.60), Quat::IDENTITY)
    } else if name.contains("SparkPlug") || name.contains("Wingnut") || name.contains("Rotor") {
        (Vec3::new(0.18, -0.16, -0.40), Quat::from_euler(EulerRot::XYZ, 0.40, 0.20, 0.0))
    } else if name.contains("AirFilter_") || name.contains("OilFilter") || name.contains("FuelFilter") {
        (Vec3::new(0.16, -0.20, -0.52), Quat::from_euler(EulerRot::XYZ, 0.22, 0.0, 0.0))
    } else {
        (Vec3::new(0.08, -0.24, -0.62), Quat::IDENTITY)
    }
}

/// Where a part just taken off is held, in front of the camera on the very same tick.
fn held_transform(cam_q: &Query<&GlobalTransform, With<super::player::PlayerCamera>>, name: &str) -> Transform {
    cam_q.single().map_or(Transform::IDENTITY, |camera| {
        let camera = camera.compute_transform();
        let (offset, turn) = held_pose_for_part(name);
        Transform::from_translation(camera.transform_point(offset)).with_rotation(camera.rotation * turn)
    })
}

fn held_pose_for(kind: WorkshopKind) -> (Vec3, Quat) {
    match kind {
        // Hand wrenches & ratchet held naturally forward-left toward crosshair like a real mechanic!
        WorkshopKind::Wrench(_) | WorkshopKind::Ratchet(_) | WorkshopKind::OilFilterWrench => (
            Vec3::new(0.24, -0.18, -0.44),
            Quat::from_euler(EulerRot::XYZ, 0.35, -0.18, 0.15),
        ),
        WorkshopKind::Screwdriver | WorkshopKind::Pliers => (
            Vec3::new(0.23, -0.17, -0.40),
            Quat::from_euler(EulerRot::XYZ, 0.18, -0.12, 0.08),
        ),
        WorkshopKind::Socket(_) | WorkshopKind::Fastener => (
            Vec3::new(0.20, -0.16, -0.34),
            Quat::from_euler(EulerRot::XYZ, 0.30, 0.25, 0.0),
        ),
        WorkshopKind::SparkPlugWrench => (
            Vec3::new(0.25, -0.22, -0.46),
            Quat::from_euler(EulerRot::XYZ, 0.25, 0.10, -0.18),
        ),
        WorkshopKind::Hammer => (
            Vec3::new(0.26, -0.22, -0.45),
            Quat::from_euler(EulerRot::XYZ, -0.85, 0.20, 0.15),
        ),
        WorkshopKind::LugWrench => (
            Vec3::new(0.18, -0.24, -0.56),
            Quat::from_euler(EulerRot::XYZ, 0.95, 0.12, 0.0),
        ),
        WorkshopKind::BottleJack(JackKind::Bottle2T) => (
            Vec3::new(0.22, -0.28, -0.54),
            Quat::from_euler(EulerRot::XYZ, 0.05, 0.45, 0.0),
        ),
        WorkshopKind::BottleJack(JackKind::Bottle5T) => (
            Vec3::new(0.22, -0.32, -0.58),
            Quat::from_euler(EulerRot::XYZ, 0.04, 0.35, 0.0),
        ),
        WorkshopKind::BottleJack(JackKind::FloorTrolley) => (
            Vec3::new(0.0, -0.54, -0.96),
            Quat::from_euler(EulerRot::XYZ, 0.08, 0.0, 0.0),
        ),
        WorkshopKind::WorkLamp => (
            Vec3::new(0.30, -0.14, -0.48),
            Quat::from_euler(EulerRot::XYZ, 0.08, 0.15, 0.0),
        ),
        WorkshopKind::OilDrainPan => (
            Vec3::new(0.0, -0.33, -0.62),
            Quat::from_euler(EulerRot::XYZ, 0.08, 0.0, 0.0),
        ),
        WorkshopKind::Jerrycan20L => (
            Vec3::new(0.0, -0.30, -0.60),
            Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, 0.0),
        ),
        WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L => (
            Vec3::new(0.24, -0.24, -0.52),
            Quat::from_euler(EulerRot::XYZ, 0.0, -0.25, 0.0),
        ),
        WorkshopKind::Funnel => (
            Vec3::new(0.22, -0.20, -0.44),
            Quat::from_euler(EulerRot::XYZ, 0.15, 0.0, 0.0),
        ),
        WorkshopKind::Rag => (
            Vec3::new(0.22, -0.20, -0.38),
            Quat::from_euler(EulerRot::XYZ, 0.25, 0.35, 0.0),
        ),
        WorkshopKind::Toolbox | WorkshopKind::Backpack => (
            Vec3::new(0.0, -0.32, -0.62),
            Quat::from_euler(EulerRot::XYZ, 0.0, 0.15, 0.0),
        ),
        WorkshopKind::FootPump => (
            // The origin is in the middle of the pump.
            Vec3::new(0.20, -0.22, -0.54),
            Quat::from_euler(EulerRot::XYZ, 0.12, 0.25, 0.0),
        ),
        WorkshopKind::Spare => (
            Vec3::new(0.18, -0.20, -0.50),
            Quat::IDENTITY,
        ),
        WorkshopKind::VehiclePart => (
            Vec3::new(0.0, -0.30, -0.68),
            Quat::IDENTITY,
        ),
    }
}

fn held_pose(item: &PhysicalItem, rest: Option<&RestPose>) -> (Vec3, Quat) {
    match item.kind {
        WorkshopKind::VehiclePart => held_pose_for_part(&item.label),
        // A spare keeps the way up it lay; a tyre or the chains are held low, out of the view.
        WorkshopKind::Spare => {
            let offset = if item.size == ItemSizeClass::Heavy {
                Vec3::new(0.0, -0.46, -0.96)
            } else {
                held_pose_for(item.kind).0
            };
            (offset, rest.map_or(Quat::IDENTITY, |r| r.rotation))
        }
        kind => held_pose_for(kind),
    }
}

/// Size of a loaded item's meshes in the axes of its node, without the `Col_*` proxy.
fn mesh_size(
    item: Entity,
    children_q: &Query<&Children>,
    nodes_q: &Query<(Option<&Name>, Option<&Transform>, Option<&Aabb>)>,
) -> Option<Vec3> {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let mut stack = vec![(item, Transform::IDENTITY)];
    while let Some((ent, rel)) = stack.pop() {
        if let Ok((_, _, Some(aabb))) = nodes_q.get(ent) {
            let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
            for corner in 0..8 {
                let side = |bit: u32| if corner >> bit & 1 == 0 { -1.0 } else { 1.0 };
                let p = rel.transform_point(c + h * Vec3::new(side(0), side(1), side(2)));
                (lo, hi) = (lo.min(p), hi.max(p));
            }
        }
        for child in children_q.get(ent).into_iter().flat_map(|c| c.iter()) {
            let (name, tf, _) = nodes_q.get(child).unwrap_or((None, None, None));
            if !name.is_some_and(|n| n.as_str().starts_with("Col_")) {
                stack.push((child, rel * tf.copied().unwrap_or_default()));
            }
        }
    }
    (lo.x <= hi.x).then(|| hi - lo)
}

fn place_workshop_props(
    mut commands: Commands,
    mut queue: ResMut<WorkshopSpawnQueue>,
    mut jack: ResMut<JackState>,
    children_q: Query<&Children>,
    nodes_q: Query<(Option<&Name>, Option<&Transform>, Option<&Aabb>)>,
    hulls: HullSources,
    bought_q: Query<&Transform, With<SpawnedId>>,
    mesh_q: Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    meshes: Res<Assets<Mesh>>,
) {
    if queue.entities.is_empty() {
        return;
    }
    let items: Vec<(String, Entity)> = queue.entities.drain(..).collect();
    for (name, ent) in items {
        let (kind, mass, vol, size, fluid_opt) = classify_workshop_item(&name);
        let shelf = shelf_item(&name);
        // A spare on the shelf or just bought is new.
        if let (Some(item), Some(_)) = (shelf, kind_of(&name)) {
            commands.entity(ent).insert(PartCondition { label: item.label, condition: 1.0 });
        }
        let (col_sz, transform) = if let Some(item) = shelf {
            let (col_sz, rest) = rest_pose(item, mesh_size(ent, &children_q, &nodes_q));
            commands.entity(ent).insert(rest);
            (col_sz, item.spawn_transform(rest))
        } else {
            let (pos, rot) = spawn_pose_for_item(&name);
            (collider_half_extents(size, kind), Transform::from_translation(pos).with_rotation(rot))
        };
        let pretty = shelf.map_or_else(
            || name.trim_start_matches("Tool_").trim_start_matches("Item_").replace('_', " "),
            |item| item.label.to_owned(),
        );

        // The hull of its own `Col_*` proxy, set down where the box of its mesh would have rested.
        let poses = |e: Entity| nodes_q.get(e).ok().and_then(|(_, t, _)| t.copied());
        let body = hulls.item(ent, mass, item_material(&name, kind), &poses).unwrap_or_else(|| LooseBody {
            collider: Collider::cuboid(col_sz.x, col_sz.y, col_sz.z),
            mass_kg: mass,
            com: Vec3::ZERO,
            inertia: box_inertia(mass, col_sz),
            material: item_material(&name, kind),
        });
        let lowest = |c: &Collider| c.aabb(Vec3::ZERO, transform.rotation, 0.0).min.y;
        let mut transform = transform;
        // A bought one appears in front of the shelf, not in the display's place.
        if let Ok(at) = bought_q.get(ent) {
            transform.translation = at.translation;
        }
        transform.translation.y += lowest(&Collider::cuboid(col_sz.x, col_sz.y, col_sz.z)) - lowest(&body.collider);

        let anchor = |of: &str| {
            let wanted = format!("Anchor_{of}_{name}");
            children_q.get(ent).ok()?.iter().find_map(|c| match nodes_q.get(c) {
                Ok((Some(n), Some(t), _)) if n.as_str() == wanted => Some(*t),
                _ => None,
            })
        };
        commands.entity(ent).insert(ToolAnchors { head: anchor("Head"), grip: anchor("Grip") });

        // Unparent from GLB scene root so each item is an independent world-space RigidBody!
        commands.entity(ent).remove::<ChildOf>().insert((
            Name::new(name.clone()),
            transform,
            PhysicalItem {
                label: pretty,
                kind,
                weight_kg: mass,
                volume_l: vol,
                size,
                stowed_in: None,
                hung_on: None,
            },
            RigidBody::Dynamic,
            // Items collide with World & other Items, NEVER pushing/launching the Player!
            loose_layers(),
            // The first second is the thing coming to rest where the garage has it.
            QuietFor(1.0),
        ));
        body.insert(&mut commands.entity(ent));

        if let Some(fc) = fluid_opt {
            let empty_kg = match kind {
                WorkshopKind::Jerrycan20L => 4.0,
                WorkshopKind::MotorOil5L => 0.4,
                WorkshopKind::Coolant5L => 0.3,
                WorkshopKind::Rag => 0.16,
                _ => 1.4,
            };
            commands.entity(ent).insert((fc, ItemMass { empty_kg }));
        }
        if kind == WorkshopKind::OilDrainPan {
            commands.entity(ent).insert(OilDrainPanMarker);
        }
        if kind == WorkshopKind::FootPump {
            commands.entity(ent).insert(FootPumpProp);
        }
        if let Some(jk) = kind.jack_kind() {
            jack.register(ent, jk);
        }
        let store = match kind {
            WorkshopKind::Backpack => Some((12.0, 14.0, false, 10)),
            WorkshopKind::Toolbox => Some((18.0, 16.0, true, 8)),
            _ => None,
        };
        if let Some((max_kg, max_volume_l, allow_medium, count)) = store {
            let child_of = |e: Entity| children_q.get(e).into_iter().flat_map(|c| c.iter());
            let name_of = |e: Entity| nodes_q.get(e).ok().and_then(|(n, _, _)| n.map(Name::as_str));
            let mut slots: Vec<(&str, Transform)> = child_of(ent)
                .filter_map(|c| match nodes_q.get(c) {
                    Ok((Some(n), Some(t), _)) if n.as_str().starts_with("Anchor_Slot_") => Some((n.as_str(), *t)),
                    _ => None,
                })
                .collect();
            slots.sort_by_key(|(n, _)| *n);
            let mut slots: Vec<Transform> = slots.into_iter().map(|(_, t)| t).collect();
            if slots.is_empty() {
                slots = vec![Transform::from_xyz(0.0, 0.05, 0.0); count];
            }
            commands.entity(ent).insert(StorageContainer {
                max_kg,
                max_volume_l,
                stored_items: Vec::new(),
                allow_medium,
                slots,
            });
            // The lid's own shape, for the crosshair: shut, it lies within the box's.
            let lid = child_of(ent).find(|&c| name_of(c).is_some_and(|n| n == "Part_Toolbox_Lid" || n == "Part_Backpack_Flap"));
            let proxy = lid.and_then(|l| child_of(l).find(|&c| name_of(c).is_some_and(|n| n.starts_with("Col_"))));
            if let Some(proxy) = proxy
                && let Some(shape) = build_convex_collider(proxy, &children_q, &mesh_q, &meshes)
            {
                commands.entity(proxy).insert((
                    shape,
                    Sensor,
                    ColliderDensity(0.0),
                    CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                    LidPick(ent),
                ));
            }
        }
        if kind == WorkshopKind::WorkLamp {
            let light = commands
                .spawn((
                    PortableWorkLampLight,
                    PointLight {
                        color: Color::srgb(1.0, 0.85, 0.56),
                        intensity: 280_000.0,
                        range: 16.0,
                        radius: 0.09,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.16, 0.0),
                ))
                .id();
            commands.entity(ent).add_child(light);
        }
    }
}

fn sync_held_item_transform(
    time: Res<Time>,
    mut hands: ResMut<HandsState>,
    cam_q: Query<Entity, With<super::player::PlayerCamera>>,
    items_q: Query<(&PhysicalItem, Option<&RestPose>)>,
    colliders_q: Query<&Collider>,
    sensors_q: Query<(), With<Sensor>>,
    doorways_q: Query<&DoorwayCollider>,
    points_q: Query<&FluidServicePoint>,
    // The spatial query reads the poses this writes.
    mut space: ParamSet<(
        SpatialQuery,
        Query<(
            &mut Transform,
            Option<&mut Position>,
            Option<&mut Rotation>,
            Option<&mut LinearVelocity>,
            Option<&mut AngularVelocity>,
        )>,
        TransformHelper,
    )>,
) {
    let dt = time.delta_secs();
    if hands.toast_timer > 0.0 {
        hands.toast_timer = (hands.toast_timer - dt).max(0.0);
    }
    if hands.use_anim_timer > 0.0 {
        hands.use_anim_timer = (hands.use_anim_timer - dt).max(0.0);
    }
    if let Some((control, left_s)) = hands.touch {
        hands.touch = (left_s > dt).then_some((control, left_s - dt));
    }

    let Some(held_ent) = hands.main_hand else {
        return;
    };
    let Ok(cam) = cam_q.single() else {
        return;
    };
    // This frame's eye: `GlobalTransform` is not propagated yet and is a frame or a physics step
    // behind, which made whatever was carried jerk.
    let Ok(cam_gtf) = space.p2().compute_global_transform(cam) else {
        return;
    };
    let Ok((item, rest)) = items_q.get(held_ent) else {
        hands.main_hand = None;
        return;
    };

    let t = time.elapsed_secs();
    let heavy_mul = (item.weight_kg / 18.0).clamp(0.15, 1.35);
    let sway_x = (t * 2.2).sin() * 0.005 * heavy_mul;
    let sway_y = (t * 4.4).cos() * 0.004 * heavy_mul;

    let (base_offset, base_rot) = held_pose(item, rest);
    let target_offset = base_offset + Vec3::new(sway_x, sway_y, 0.0);

    // Wrench turning / screwdriver / rag wiping / fluid pouring animation!
    let turn_angle = if hands.use_anim_timer > 0.0 {
        (hands.use_anim_timer * std::f32::consts::TAU * 2.4).sin() * 0.65
    } else {
        0.0
    };
    let pour_rot = Quat::from_rotation_x(-hands.pour_tilt * 1.25);

    let cam_tf = cam_gtf.compute_transform();
    let want_pos = cam_tf.transform_point(target_offset);
    let want_rot = cam_tf.rotation * pour_rot * Quat::from_rotation_z(turn_angle) * base_rot;
    let mut drawn = [Some((held_ent, want_pos, want_rot)), None];

    // The bolts in the left hand.
    if let Some(left) = hands.off_hand {
        match items_q.get(left) {
            Ok((item, rest)) => {
                let at = cam_tf.transform_point(Vec3::new(-0.22 + sway_x, -0.18 + sway_y, -0.40));
                drawn[1] = Some((left, at, cam_tf.rotation * held_pose(item, rest).1));
            }
            Err(_) => hands.off_hand = None,
        }
    }

    for (ent, mut at, turn) in drawn.into_iter().flatten() {
        // Never through a wall: it is drawn in toward the eye instead.
        if let Ok(collider) = colliders_q.get(ent) {
            let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
            // The drain pan is meant to go over the waste drum, which is no wall to it.
            let over_drum = items_q.get(ent).is_ok_and(|(i, _)| i.kind == WorkshopKind::OilDrainPan);
            let solid = |e| {
                stops_items(e, &sensors_q, &doorways_q)
                    && !(over_drum && points_q.get(e).is_ok_and(|p| p.kind == ServicePointKind::WasteDrum))
            };
            at = pulled_back(&space.p0(), collider, cam_tf.translation, at, turn, &filter, &solid);
        }

        // Sync BOTH Transform AND Avian3D Position/Rotation so physics NEVER overwrites the held item!
        if let Ok((mut tf, pos_opt, rot_opt, lv_opt, av_opt)) = space.p1().get_mut(ent) {
            tf.translation = at;
            tf.rotation = turn;
            if let Some(mut p) = pos_opt {
                p.0 = at;
            }
            if let Some(mut r) = rot_opt {
                r.0 = turn;
            }
            if let Some(mut lv) = lv_opt {
                lv.0 = Vec3::ZERO;
            }
            if let Some(mut av) = av_opt {
                av.0 = Vec3::ZERO;
            }
        }
    }
}

/// Opens or shuts the panel clicked, or says what holds it.
fn click_hinge(h: &mut HingePart, cab: &CabControlsState, hands: &mut HandsState) {
    match super::cab_controls::work_hinge(h, cab) {
        Ok(()) => hands.push_sfx(MechanicSfx::DoorSlam),
        Err(rem) => {
            hands.notify(LocKey::InvUnlatchDoghouse.with(rem));
            hands.push_sfx(MechanicSfx::ErrorBuzz);
        }
    }
}

/// Vertical lift of the unlatched engine doghouse cover (it is lifted straight up, not tilted).
pub(crate) const ENGINE_DOGHOUSE_LIFT_M: f32 = 0.40;

fn animate_hinges_and_jack(
    time: Res<Time>,
    jack: Res<JackState>,
    mut hinges: Query<(&mut HingePart, &mut Transform)>,
    mut stages: Query<(&JackStage, &ChildOf, &mut Transform), Without<HingePart>>,
    mut arms: Query<(&JackArmPivot, &ChildOf, &mut Transform), (Without<HingePart>, Without<JackStage>)>,
) {
    let dt = time.delta_secs();
    for (mut h, mut tf) in &mut hinges {
        let target = if h.is_open { 1.0 } else { 0.0 };
        if (h.progress - target).abs() > 0.002 {
            let prev_progress = h.progress;
            h.progress = (h.progress + (target - h.progress) * (dt * 5.2).min(1.0)).clamp(0.0, 1.0);
            if h.kind == HingeKind::EngineDoghouse {
                // The cover now also encloses the radiator box + hoses (it extends ~0.28 m ahead of the old
                // hinge line), so a tilt would swing the front wall into the dash/radiator. Lift it straight up.
                tf.translation.y += (h.progress - prev_progress) * ENGINE_DOGHOUSE_LIFT_M;
            } else {
                let rot_delta = Quat::from_axis_angle(h.axis, h.open_angle_rad * h.progress);
                tf.rotation = h.closed_rotation * rot_delta;
            }
        }
    }

    for (p, parent, mut tf) in &mut stages {
        let lift = jack
            .jacks
            .iter()
            .find(|j| j.entity == parent.parent())
            .map(|j| j.lift_height)
            .unwrap_or_else(|| jack.lift_for_kind(p.jack_kind));
        tf.translation.y = p.base_y + lift * p.travel;
    }

    for (a, parent, mut tf) in &mut arms {
        let frac = jack
            .jacks
            .iter()
            .find(|j| j.entity == parent.parent())
            .map(|j| (j.lift_height / j.max_lift).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let target = a.closed_rotation * Quat::from_rotation_x(a.max_angle_rad * frac);
        tf.rotation = tf.rotation.slerp(target, (dt * 8.0).min(1.0));
    }
    // Dynamic Bukhanka chassis lift under every active jack is applied physically
    // via `forces.apply_force_at_point` in `SuspensionPhysicsPlugin`!
}

/// The table leg lies down as the table folds up.
fn animate_hinge_followers(
    hinges: Query<&HingePart>,
    mut followers: Query<(&HingeFollower, &ChildOf, &mut Transform), Without<HingePart>>,
) {
    for (follower, parent, mut tf) in &mut followers {
        let Ok(hinge) = hinges.get(parent.parent()) else {
            continue;
        };
        let rotation = follower.closed_rotation * Quat::from_rotation_x(follower.angle_rad * hinge.progress);
        if tf.rotation != rotation {
            tf.rotation = rotation;
        }
    }
}

#[derive(SystemParam)]
struct MechQueries<'w, 's> {
    jack_preview: Res<'w, super::socket_behaviour::JackPreviewState>,
    jack_pad_hint: ResMut<'w, super::socket_behaviour::JackPadHintState>,
    susp: Option<Res<'w, super::suspension_physics::SuspensionState>>,
    bolt_warn: ResMut<'w, super::socket_behaviour::RemainingBoltsHighlight>,
    items_q: Query<'w, 's, (&'static mut PhysicalItem, Option<&'static mut FluidContainer>, Option<&'static mut Visibility>, Option<&'static mut Transform>)>,
    bolts_q: Query<'w, 's, (&'static mut BoltSocket, Option<&'static Children>)>,
    bolt_tf_q: Query<'w, 's, &'static mut Transform, (Without<PhysicalItem>, Without<SpillDecal>)>,
    conns_q: Query<'w, 's, &'static WiringConnector>,
    harness: ResMut<'w, Harness>,
    held_cable: ResMut<'w, HeldCable>,
    wiring: Option<Res<'w, FlexibleWiringState>>,
    cables_q: Query<'w, 's, &'static DynamicWireCable>,
    plugs_q: Query<'w, 's, &'static CablePlug>,
    orders: ResMut<'w, OrdersState>,
    shop: ResMut<'w, ShopState>,
    queue: ResMut<'w, WorkshopSpawnQueue>,
    displays_q: Query<'w, 's, (&'static ShopDisplay, &'static Children, &'static GlobalTransform)>,
    names_q: Query<'w, 's, &'static Name>,
    cond_q: Query<'w, 's, &'static mut PartCondition>,
    coms_q: Query<'w, 's, &'static CenterOfMass>,
    lying_q: Query<'w, 's, (Entity, &'static GlobalTransform), With<PhysicalItem>>,
    stores_q: Query<'w, 's, &'static mut StorageContainer>,
    stowed_q: Query<'w, 's, &'static Stowed>,
    shapes_q: Query<'w, 's, &'static Collider>,
    hinges_q: Query<'w, 's, &'static mut HingePart>,
    gates_q: Query<'w, 's, &'static mut GarageGate>,
    hooks_q: Query<'w, 's, (&'static mut WorkLampHook, &'static GlobalTransform)>,
    spills_q: Query<'w, 's, (Entity, &'static mut SpillDecal, &'static mut Transform), (Without<PhysicalItem>, Without<BoltSocket>)>,
    parts_q: Query<'w, 's, &'static mut DetachablePart>,
    tires_q: Query<'w, 's, &'static mut super::tire_physics::TireState>,
    tyres_q: Query<'w, 's, &'static mut Tyre>,
    chains_q: Query<'w, 's, (), With<ChainSet>>,
    ctrls_q: Query<'w, 's, &'static CabControl>,
    asm_q: Query<'w, 's, (Entity, &'static PartAssemblySocket)>,
    proxies_q: Query<'w, 's, &'static ChildOf, With<ParsedColliderProxy>>,
    detached: MessageWriter<'w, PartDetached>,
    installed: MessageWriter<'w, PartInstalled>,
    lift: Option<ResMut<'w, super::body_lift::BodyLift>>,
    hulls: HullSources<'w, 's>,
    cargo_q: Query<'w, 's, (&'static CargoLocked, &'static GlobalTransform)>,
    bodies_q: Query<'w, 's, &'static RigidBody>,
    drums_q: Query<'w, 's, &'static mut FluidContainer, Without<PhysicalItem>>,
    points_q: Query<'w, 's, (Entity, &'static FluidServicePoint, &'static GlobalTransform, Has<ColliderDisabled>)>,
    fasteners_q: Query<'w, 's, &'static mut LooseFastener>,
    library: Res<'w, FastenerLibrary>,
    meshes: Res<'w, Assets<Mesh>>,
    globals_q: Query<'w, 's, &'static GlobalTransform>,
    spatial: SpatialQuery<'w, 's>,
    anchors_q: Query<'w, 's, &'static mut ToolAnchors>,
    fitted_q: Query<'w, 's, &'static FittedSocket>,
    sensors_q: Query<'w, 's, (), With<Sensor>>,
    doorways_q: Query<'w, 's, &'static DoorwayCollider>,
}

/// A click on a terminal or on a hanging plug: pull one wire end off, take up a loose one, or
/// push the held one on.
fn handle_wire_click(
    target: Entity,
    mq: &mut MechQueries,
    hands: &mut HandsState,
    registry: &BukhankaRegistry,
    camera: Option<&GlobalTransform>,
) {
    let terminal = mq.conns_q.get(target).ok().and_then(|c| terminal_name(&c.name));
    if let Some(end) = mq.held_cable.held {
        let Some(terminal) = terminal else {
            return;
        };
        // How far apart the two terminals would be, whatever way the van stands.
        let world = |t: &str| {
            let node = registry.connectors_by_name.get(t)?;
            Some(mq.globals_q.get(*node).ok()?.translation())
        };
        let span = mq
            .harness
            .at(end.cable, if end.end == CableEnd::A { CableEnd::B } else { CableEnd::A })
            .and_then(|other| Some(world(other)?.distance(world(terminal)?)));
        let reach = mq.wiring.as_ref().map_or(f32::INFINITY, |w| w.reach(end.cable));
        let result = if span.is_some_and(|d| d > reach) {
            Err(LocKey::InvWireTooShort)
        } else {
            mq.harness.plug(end, terminal)
        };
        match result {
            Ok(()) => {
                mq.held_cable.held = None;
                hands.notify(LocKey::InvWirePlugged.with(Arg::name(cable_id(end.cable))).with(Arg::name(terminal)));
                hands.push_sfx(MechanicSfx::SwitchClick);
            }
            Err(why) => {
                hands.notify(why);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
            }
        }
        return;
    }
    if hands.main_hand.is_some() {
        hands.notify(LocKey::InvHandsFullWire);
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return;
    }
    let end = match mq.plugs_q.get(target) {
        Ok(plug) => Some(HeldEnd { cable: plug.cable, end: plug.end }),
        Err(_) => terminal.and_then(|t| {
            let into_van = registry.root.and_then(|r| mq.globals_q.get(r).ok()).map(|g| g.affine().inverse());
            let (origin, dir) = match (camera, into_van) {
                (Some(cam), Some(into_van)) => (
                    into_van.transform_point3(cam.translation()),
                    into_van.transform_vector3(cam.forward().as_vec3()).normalize_or_zero(),
                ),
                _ => (Vec3::ZERO, Vec3::ZERO),
            };
            nearest_end(mq.harness.ends_at(t), mq.cables_q.iter(), origin, dir)
        }),
    };
    let Some(end) = end else {
        return;
    };
    match mq.harness.pull(end) {
        Ok(()) => {
            mq.held_cable.held = Some(end);
            hands.notify(LocKey::InvWireHeld.with(Arg::name(cable_id(end.cable))));
            hands.push_sfx(MechanicSfx::SwitchClick);
        }
        Err(why) => {
            hands.notify(why);
            hands.push_sfx(MechanicSfx::ErrorBuzz);
        }
    }
}

fn is_tyre_display(node: &str) -> bool {
    node.starts_with("Item_Spare_Tire_")
}

/// What a hand or the back does to a thing: it collides with nothing and stays awake.
pub(crate) fn held_body() -> impl Bundle {
    (RigidBody::Kinematic, Sensor, SleepingDisabled, CollisionLayers::new(SimLayer::Item, LayerMask::NONE))
}

/// Where a lamp hung on the hook at `hook` is.
pub(crate) fn hang_point(hook: Vec3) -> Vec3 {
    hook - Vec3::new(0.0, 0.24, 0.0)
}

pub(crate) fn hung_body(at: Vec3) -> impl Bundle {
    (
        RigidBody::Kinematic,
        Position(at),
        Rotation(Quat::IDENTITY),
        Sensor,
        CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
    )
}

/// A stood jack is fixed where it was put until it is picked up: as a free body, any overlap with
/// the ground threw the long trolley jack out from under the van.
pub(crate) fn stood_body(at: Vec3, turn: Quat) -> impl Bundle {
    (RigidBody::Static, Position(at), Rotation(turn), loose_layers())
}

/// On a wheel the chains are the wheel's look; the set itself is neither seen nor found.
pub(crate) fn wrap_chains(commands: &mut Commands, chains: Entity) {
    commands.entity(chains).insert(Visibility::Hidden);
    commands.entity(chains).insert_recursive::<Children>(ColliderDisabled);
}

/// Puts a part that was a loose body back in its mount, at the closed pose of a door or lid.
/// `proxied`: the crosshair finds it by its `Col_*` child.
pub(crate) fn mount_part(commands: &mut Commands, part: Entity, parent: Option<Entity>, at: Transform, proxied: bool) {
    commands.entity(part).remove::<(CargoLocked, LooseComponents, Dragged)>();
    commands.entity(part).insert((
        at,
        Visibility::Inherited,
        Sensor,
        CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
    ));
    // The box a part had as a loose item sits on its origin, for a door on its hinge, and would
    // cover the lamps beside it. Without a proxy it keeps the box, and with it `Position` and
    // `Rotation`: without them no ray would find it.
    if proxied {
        commands.entity(part).remove::<(Collider, Sensor, CollisionLayers, Position, Rotation)>();
    }
    if let Some(parent) = parent {
        commands.entity(parent).add_child(part);
    }
}

/// The socket of a bolt on a part that is in place: seen, and found by the crosshair.
pub(crate) fn show_socket(commands: &mut Commands, socket: Entity) {
    commands.entity(socket).remove::<ColliderDisabled>().insert((
        Visibility::Inherited,
        Sensor,
        CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
    ));
}

/// Chains in the hand go over a tyred wheel; Shift with empty hands takes them off again. True when
/// the click was about chains.
fn chain_wheel(
    commands: &mut Commands,
    wheel: Entity,
    shift: bool,
    hands: &mut HandsState,
    mq: &mut MechQueries,
) -> bool {
    let holding = hands.main_hand.filter(|&held| mq.chains_q.contains(held));
    let tyred = mq.parts_q.get(wheel).ok().is_some_and(|p| {
        let tyre = tyre_of(&p.name);
        !mq.parts_q.iter().any(|t| t.name == tyre && !t.installed)
    });
    let Ok(mut state) = mq.tires_q.get_mut(wheel) else {
        return false;
    };
    match (holding, state.chains) {
        (Some(chains), None) if tyred => {
            state.chains = Some(chains);
            hands.main_hand = None;
            wrap_chains(commands, chains);
            hands.notify(LocKey::InvChainsOn);
        }
        (Some(_), _) => hands.notify(if tyred { LocKey::InvChainsAlready } else { LocKey::InvChainsNeedTyre }),
        (None, Some(chains)) if shift && hands.main_hand.is_none() => {
            state.chains = None;
            hands.main_hand = Some(chains);
            commands.entity(chains).insert(Visibility::Visible);
            commands.entity(chains).remove_recursive::<Children, ColliderDisabled>();
            hands.notify(LocKey::InvChainsOff);
        }
        _ => return false,
    }
    hands.push_sfx(MechanicSfx::MetalDrop);
    true
}

fn sync_bolt_mesh_transform(
    bolt: &BoltSocket,
    bolt_tf_q: &mut Query<&mut Transform, (Without<PhysicalItem>, Without<SpillDecal>)>,
) {
    let Some(b_ent) = bolt.bolt_entity else {
        return;
    };
    if let Ok(mut btf) = bolt_tf_q.get_mut(b_ent) {
        let pose = bolt_mesh_pose(bolt, bolt.tightness);
        (btf.translation, btf.rotation) = (pose.translation, pose.rotation);
    }
}

#[allow(clippy::too_many_arguments)]
/// What a turn of a tool did to a bolt.
enum BoltTurn {
    Turned,
    /// The tool is the wrong size and rode over the head.
    Slipped,
    Refused,
    /// It was slack already and is free to leave its socket.
    Pull,
}

/// Draws a slack bolt out of its socket; it falls as a loose thing.
fn pull_bolt(commands: &mut Commands, socket: Entity, hands: &mut HandsState, mq: &mut MechQueries) {
    let Ok((mut bolt, _)) = mq.bolts_q.get_mut(socket) else { return };
    let Some(mesh) = bolt.bolt_entity else { return };
    let size = bolt.size();
    // The drain plug is its own bolt, so it comes off whole. A bolt drawn out alone would leave a
    // washer on the pan, too thin to see, that still counts as fitted.
    let plug = bolt
        .parent_part
        .filter(|&e| mq.parts_q.get(e).is_ok_and(|p| p.installed && p.name == "Part_UMZ417_DrainPlug"));
    if let Some(part) = plug {
        let Ok(p) = mq.parts_q.get(part) else { return };
        let (name, parent, mount) = (p.name.clone(), p.mount_parent, p.mount_local_tf);
        let Ok(at) = mq.globals_q.get(part) else { return };
        let at = at.compute_transform().with_scale(Vec3::ONE);
        let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
        // Its bolt stays on it and is seen, but is not turned while it lies loose.
        if detach_part(commands, world, &mq.hulls, part, at, false).is_none() {
            return;
        }
        commands.entity(socket).insert(ColliderDisabled);
        spawn_assembly_socket(commands, part, name, parent, mount);
        let_go(commands, part, at);
    } else {
        let Ok(at) = mq.globals_q.get(mesh) else { return };
        bolt.occupied = false;
        commands.entity(mesh).insert(Visibility::Hidden);
        let at = at.compute_transform().with_scale(Vec3::ONE);
        spawn_fastener(commands, &mq.library, &mq.meshes, size, at, at.rotation * Vec3::Y * 0.3);
    }
    settle_stroke(hands, mq);
    hands.stroke = None;
    hands.use_anim_timer = 0.26;
    hands.push_sfx(MechanicSfx::RatchetClick);
    hands.notify(LocKey::InvBoltDrawnOut.with(size));
}

/// Puts a bolt from the hand into an empty socket of its size, finger-loose.
fn fit_bolt(commands: &mut Commands, socket: Entity, hands: &mut HandsState, mq: &mut MechQueries) {
    let Ok((mut bolt, _)) = mq.bolts_q.get_mut(socket) else { return };
    let held = [hands.main_hand, hands.off_hand]
        .into_iter()
        .flatten()
        .find(|&e| mq.fasteners_q.get(e).is_ok_and(|f| f.size == bolt.size()));
    let Some((held, mut stack)) = held.and_then(|e| Some((e, mq.fasteners_q.get_mut(e).ok()?))) else {
        hands.notify(LocKey::InvSocketTakesBolt.with(bolt.size()));
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return;
    };
    (bolt.occupied, bolt.tightness) = (true, 0.0);
    if let Some(mesh) = bolt.bolt_entity {
        commands.entity(mesh).insert(Visibility::Inherited);
    }
    sync_bolt_mesh_transform(&bolt, &mut mq.bolt_tf_q);
    stack.count -= 1;
    if stack.count == 0 {
        commands.entity(held).despawn();
        if hands.main_hand == Some(held) {
            hands.main_hand = None;
        } else {
            hands.off_hand = None;
        }
    } else {
        commands.entity(held).insert((stack.item(), Mass(stack.mass_kg())));
    }
    // A button still down does not turn the new bolt at once.
    hands.bolt_repeat_timer = 0.4;
    hands.push_sfx(MechanicSfx::SwitchClick);
    hands.notify(LocKey::InvBoltFitted.with(bolt.size()));
}

/// A stroke cut short leaves its bolt where its tightness says.
fn settle_stroke(hands: &HandsState, mq: &mut MechQueries) {
    if let Some(last) = hands.stroke
        && let Ok((bolt, _)) = mq.bolts_q.get(last.socket)
    {
        sync_bolt_mesh_transform(bolt, &mut mq.bolt_tf_q);
    }
}

/// Sets the held tool to work on a bolt; `work_the_tool` shows it.
fn start_stroke(hands: &mut HandsState, socket: Entity, (from, to): (f32, f32), loosening: bool, slipped: bool) {
    hands.stroke = hands.main_hand.map(|tool| ToolStroke { tool, socket, t: 0.0, from, to, loosening, slipped });
}

fn apply_bolt_turn(
    bolt_ent: Entity,
    held_kind: Option<WorkshopKind>,
    loosening: bool,
    from_hold: bool,
    hands: &mut HandsState,
    mq: &mut MechQueries,
) -> BoltTurn {
    let Ok((bolt, _)) = mq.bolts_q.get_mut(bolt_ent) else {
        return BoltTurn::Refused;
    };
    if !bolt.occupied {
        if !from_hold {
            hands.notify(LocKey::InvEmptySocket.with(bolt.size()));
            hands.push_sfx(MechanicSfx::ErrorBuzz);
        }
        return BoltTurn::Refused;
    }
    let fit = tool_fits(held_kind, &bolt);
    if fit == Fit::WrongSize {
        // It goes on the head and slips round it.
        let (tightness, mm) = (bolt.tightness, bolt.wrench_mm);
        settle_stroke(hands, mq);
        start_stroke(hands, bolt_ent, (tightness, tightness), loosening, true);
        hands.notify(LocKey::InvBoltSlips.with(mm));
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return BoltTurn::Slipped;
    }
    if fit != Fit::Yes {
        if !from_hold {
            hands.notify(if bolt.is_wheel_lug.is_some() {
                Msg::from(LocKey::InvNeedLugWrench)
            } else if bolt.is_hose_clamp {
                Msg::from(LocKey::InvNeedClampScrewdriver)
            } else if fit == Fit::NoSocket {
                LocKey::InvRatchetNeedsSocket.with(bolt.wrench_mm)
            } else {
                LocKey::InvNeedWrenchOrSocket.with(bolt.wrench_mm)
            });
            hands.push_sfx(MechanicSfx::ErrorBuzz);
        }
        return BoltTurn::Refused;
    }

    let step = 0.25_f32;
    let prev = bolt.tightness;
    let next = if loosening {
        (prev - step).max(0.0)
    } else {
        (prev + step).min(1.0)
    };
    if (next - prev).abs() < 0.001 {
        // Already slack and turned out once more: it comes out.
        if loosening && !from_hold && pullable(&bolt) {
            return BoltTurn::Pull;
        }
        if !from_hold {
            hands.notify(if loosening { LocKey::InvBoltAlreadyLoose } else { LocKey::InvBoltFullyTight });
            hands.push_sfx(MechanicSfx::SwitchClick);
        }
        return BoltTurn::Refused;
    }

    settle_stroke(hands, mq);
    let Ok((mut bolt, _)) = mq.bolts_q.get_mut(bolt_ent) else {
        return BoltTurn::Refused;
    };
    bolt.tightness = next;
    start_stroke(hands, bolt_ent, (prev, next), loosening, false);
    hands.use_anim_timer = 0.26;
    hands.push_sfx(MechanicSfx::RatchetClick);
    let done = if loosening { LocKey::InvBoltLoosened } else { LocKey::InvBoltTightened }
        .with(bolt.wrench_mm)
        .with(format!("{:.0}", bolt.tightness * 100.0));
    // Lugs always turn. A wheel that still carries the van is only warned about.
    let carrying = bolt.is_wheel_lug.filter(|&corner| {
        loosening && mq.susp.as_ref().is_none_or(|s| s.wheels[index_of(corner)].grounded)
    });
    if let Some(corner) = carrying {
        mq.jack_pad_hint.trigger(corner, 5.0);
        hands.notify(LocKey::InvWheelOnGround.with(done));
    } else {
        hands.notify(done);
    }
    BoltTurn::Turned
}

#[allow(clippy::too_many_arguments)]
fn handle_mechanic_interactions(
    mut commands: Commands,
    time: Res<Time>,
    actions: Actions,
    capture: Res<super::player::LookCaptureState>,
    target: Res<InteractionTarget>,
    mut hands: ResMut<HandsState>,
    mut jack: ResMut<JackState>,
    mut lights: ResMut<GarageLightsState>,
    mut fluids: ResMut<VehicleFluids>,
    mut engine: ResMut<super::engine_sim::EngineSimState>,
    mut cab: ResMut<CabControlsState>,
    registry: Res<BukhankaRegistry>,
    cam_q: Query<&GlobalTransform, With<super::player::PlayerCamera>>,
    fluid_assets: Option<Res<FluidAssets>>,
    mut mq: MechQueries,
) {
    if !capture.captured {
        hands.pour_tilt = (hands.pour_tilt - time.delta_secs() * 5.0).max(0.0);
        fluids.pouring_active = false;
        return;
    }

    let dt = time.delta_secs();
    // At the wheel only the mouse button and a pad's `A` work the cab; the rest drive.
    let interact_tap =
        actions.just_pressed(if engine.driving_mode { Action::CabUse } else { Action::Use });
    let interact_hold = !engine.driving_mode && actions.pressed(Action::Pour);

    // Both hands are on what is dragged: a click is for its socket, or lets it go.
    if hands.dragging.is_some() && (engine.driving_mode || target.kind != InteractKind::AssemblySocket) {
        fluids.pouring_active = false;
        if interact_tap {
            let_go_of_drag(&mut commands, &mut hands);
            hands.notify(LocKey::InvLetGo);
        }
        return;
    }

    // With a wire in the hand, a click anywhere but on a terminal lets go of it.
    if !engine.driving_mode
        && interact_tap
        && target.kind != InteractKind::Connector
        && mq.held_cable.held.take().is_some()
    {
        hands.notify(LocKey::InvLetGoWire);
        return;
    }

    // Allow clicking CabControls and Hinges while seated in the driver seat!
    if engine.driving_mode {
        hands.pour_tilt = (hands.pour_tilt - dt * 5.0).max(0.0);
        fluids.pouring_active = false;
        if interact_tap
            && let Some(t_ent) = target.entity
        {
            match target.kind {
                InteractKind::CabControl => {
                    if let Ok(ctrl) = mq.ctrls_q.get(t_ent) {
                        hands.touch = Some((t_ent, super::player_character::TOUCH_S));
                        trigger_cab_control(
                            ctrl.kind,
                            &mut cab,
                            &mut engine,
                            &mut fluids,
                            &mut hands,
                            actions.pressed(Action::Modifier),
                        );
                    }
                }
                InteractKind::Hinge => {
                    if let Ok(mut h) = mq.hinges_q.get_mut(t_ent) {
                        click_hinge(&mut h, &cab, &mut hands);
                    }
                }
                _ => {}
            }
        }
        return;
    }

    // The rag: held on a slick it soaks it up, held over the waste drum it is wrung out.
    if interact_hold
        && let Some(rag) = hands.main_hand
        && let Some(t_ent) = target.entity
        && let Ok((item, Some(mut cloth), _, _)) = mq.items_q.get_mut(rag)
        && item.kind == WorkshopKind::Rag
    {
        let mut moved = 0.0;
        if target.kind == InteractKind::Spill
            && let Ok((spill_ent, mut spill, mut at)) = mq.spills_q.get_mut(t_ent)
        {
            moved = wipe_litres(spill.litres, dt, cloth.max_liters - cloth.liters);
            if moved > 0.0 {
                cloth.kind = spill.kind;
                cloth.liters += moved;
                spill.litres -= moved;
                spill.radius = puddle_radius(spill.litres);
                at.scale = slick_scale(spill.radius, spill.aspect);
                if spill.litres <= 1e-6 {
                    commands.entity(spill_ent).despawn();
                    hands.notify(LocKey::InvWipedUp);
                }
            } else {
                hands.notify(LocKey::InvRagFull);
            }
        } else if target.kind == InteractKind::FluidPoint
            && let Ok(mut drum) = mq.drums_q.get_mut(t_ent)
        {
            moved = cloth.liters.min(0.5 * dt).min(drum.max_liters - drum.liters).max(0.0);
            if moved > 0.0 {
                cloth.liters -= moved;
                drum.kind = cloth.kind;
                drum.liters += moved;
            }
        }
        if moved > 0.0 {
            hands.use_anim_timer = 0.28;
            fluids.drip_sound_accum += dt;
            if fluids.drip_sound_accum > 0.4 {
                fluids.drip_sound_accum = 0.0;
                hands.push_sfx(MechanicSfx::WipeRag);
            }
        }
    }

    // Pouring: hold the button with a canister, or with the drain pan over the waste drum.
    let mut did_pour = false;
    // The waste drum, if it is what the crosshair is on.
    let drum = target.entity.filter(|&e| target.kind == InteractKind::FluidPoint && mq.drums_q.contains(e));
    if interact_hold
        && let Some(held_ent) = hands.main_hand
        && let Ok((item, Some(mut cont), _, _)) = mq.items_q.get_mut(held_ent)
        && (matches!(item.kind, WorkshopKind::Jerrycan20L | WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L)
            || (item.kind == WorkshopKind::OilDrainPan && drum.is_some()))
        && cont.liters > 0.001
        && let Ok(cam_gtf) = cam_q.single()
    {
        did_pour = true;
        hands.pour_tilt = (hands.pour_tilt + dt * 5.0).min(1.0);
        let rate = if matches!(item.kind, WorkshopKind::Jerrycan20L | WorkshopKind::OilDrainPan) { 0.85 } else { 0.45 };
        let kind = cont.kind;
        let (eye, fwd) = (cam_gtf.translation(), cam_gtf.forward().as_vec3());
        // The filler the spout is over, if the aim is near enough to one.
        let filler = mq
            .points_q
            .iter()
            .filter(|(_, p, at, off)| !off && p.kind.takes().is_some() && eye.y > at.translation().y + 0.1)
            .filter_map(|(_, p, at, _)| {
                let funnel = fluids.funnel_at.is_some_and(|(k, _)| k == p.kind);
                let mut miss = ray_miss(eye, fwd, at.translation(), 2.2)?;
                // What is aimed at with a funnel in is its mouth.
                if funnel && let Some(mouth) = ray_miss(eye, fwd, at.translation() + Vec3::Y * FUNNEL_MOUTH_M, 2.2) {
                    miss = miss.min(mouth);
                }
                (miss <= if funnel { FUNNEL_CATCH_M } else { CATCH_M }).then_some((p.kind, at.translation(), funnel, miss))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        // The spout has to tip before anything runs.
        let flowing = hands.pour_tilt >= 0.5;
        let spout = cam_gtf.transform_point(Vec3::new(0.14, -0.18, -0.68));
        let mut taken = 0.0;
        if let Some(mut drum) = drum.and_then(|e| mq.drums_q.get_mut(e).ok()) {
            if flowing {
                taken = pour_amount(rate, dt, cont.liters, drum.max_liters - drum.liters);
                drum.kind = kind;
                drum.liters += taken;
            }
        } else if let Some((at, pos, funnel, _)) = filler {
            let room = fluids.room_at(at);
            if at.takes() != Some(kind) {
                hands.notify(LocKey::InvDoesNotGoThere.with(kind.key()));
            } else if room <= 0.0 {
                hands.notify(LocKey::InvFillerFull);
            } else if flowing {
                let share = if funnel { 1.0 } else { 1.0 - SPILL_SHARE };
                taken = pour_amount(rate, dt, cont.liters, room / share);
                fluids.fill(at, taken * share);
                if share < 1.0 {
                    spawn_fluid_droplet(&mut commands, fluid_assets.as_ref(), kind, pos, Vec3::ZERO, taken * (1.0 - share));
                    hands.notify(LocKey::InvSpills);
                }
                // The stream into the neck, seen and nothing more.
                spawn_pour_stream(&mut commands, fluid_assets.as_ref(), kind, spout, fwd, 0.0);
            }
        } else if target.kind == InteractKind::FluidPoint {
            // The crosshair names a filler but the spout is not over it: nothing is tipped.
            hands.notify(LocKey::InvSpoutOverNeck);
        } else if flowing {
            taken = pour_amount(rate, dt, cont.liters, f32::INFINITY);
            spawn_pour_stream(&mut commands, fluid_assets.as_ref(), kind, spout, fwd, taken);
        }
        cont.liters -= taken;
        fluids.pouring_active = taken > 0.0;
        fluids.active_pour_kind = Some(kind);
        if taken > 0.0 {
            fluids.drip_sound_accum += dt;
            if fluids.drip_sound_accum > 0.32 {
                fluids.drip_sound_accum = 0.0;
                hands.push_sfx(MechanicSfx::PourGlug);
            }
        }
    }
    if !did_pour {
        hands.pour_tilt = (hands.pour_tilt - dt * 5.0).max(0.0);
        fluids.pouring_active = false;
    }

    // Pump (`G`) or lower (`Shift+G`) the nearest placed hydraulic jack (2T Bottle, 5T Bottle, or Trolley Floor Jack)!
    // No tool is worked with a load in both hands.
    if actions.just_pressed(Action::Jack) && carry(hands.held_kg) != CarryClass::OneHand {
        hands.notify(LocKey::InvBothHandsFull);
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return;
    }
    if actions.just_pressed(Action::Jack)
        && let Ok(cam_gtf) = cam_q.single()
    {
        let cam_pos = cam_gtf.translation();
        let lowering = actions.pressed(Action::Modifier);
        let van = Quat::from_rotation_y(engine.veh_yaw).inverse();
        // Find the nearest standing jack within 3.2 m (or explicitly aimed at): one in a hand or
        // lying about holds nothing up. One that can lift where it stands goes before one that cannot.
        let nearest_idx = jack
            .jacks
            .iter()
            .enumerate()
            .filter_map(|(idx, aj)| {
                if mq.bodies_q.get(aj.entity).ok() != Some(&RigidBody::Static) {
                    return None;
                }
                let (_, _, _, Some(jtf)) = mq.items_q.get(aj.entity).ok()? else {
                    return None;
                };
                let d = cam_pos.distance(jtf.translation);
                let idle = aj.lift_target <= 0.0
                    && super::jacks::under(van * (jtf.translation - engine.veh_pos), aj.kind).is_none();
                (target.entity == Some(aj.entity) || d < 3.2).then_some((idx, (idle, d), jtf.translation))
            })
            .min_by(|(_, a, _), (_, b, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));

        if let Some((idx, _, p_world)) = nearest_idx {
            let aj = &mut jack.jacks[idx];
            let name = aj.kind.specs().3;
            if lowering {
                aj.lift_target = (aj.lift_target - aj.step_lift).max(0.0);
                if aj.lift_target <= 0.005 {
                    aj.lift_target = 0.0;
                    hands.notify(LocKey::InvJackLowered.with(name));
                    hands.push_sfx(MechanicSfx::DoorSlam);
                } else {
                    hands.notify(LocKey::InvJackLoweredTo.with(name).with(format!("{:.0}", aj.lift_target * 100.0)));
                    hands.push_sfx(MechanicSfx::SwitchClick);
                }
            } else if aj.lift_target < aj.max_lift - 0.005 {
                let van = Quat::from_rotation_y(engine.veh_yaw);
                let local = van.inverse() * (p_world - engine.veh_pos);
                if let Some((corner, axle)) = super::jacks::under(local, aj.kind) {
                    aj.lift_target = (aj.lift_target + aj.step_lift).min(aj.max_lift);
                    (aj.placed_corner, aj.lift_axle_pair) = (corner, axle);
                    let what: Arg = match (corner, axle) {
                        (Some(corner), _) => corner.key().into(),
                        (None, Some(true)) => Arg::name("Part_Axle_Front"),
                        _ => Arg::name("Part_Axle_Rear"),
                    };
                    let slope = engine.veh_pitch.abs().max(engine.veh_roll.abs());
                    // Once lifted the van leans, so only the first pump can judge the ground.
                    let slope = if aj.lift_target <= aj.step_lift { slope } else { 0.0 };
                    match super::jacks::warning(engine.handbrake, slope) {
                        Some(warning) => hands.notify(warning),
                        None => hands.notify(
                            LocKey::InvJackPumped.with(name).with(what).with(format!("{:.0}", aj.lift_target * 100.0)),
                        ),
                    }
                    hands.push_sfx(MechanicSfx::JackPump);
                } else {
                    hands.notify(LocKey::InvJackNeedsZone);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                }
            } else {
                hands.notify(LocKey::InvJackAtMax.with(name).with(format!("{:.0}", aj.max_lift * 100.0)));
                hands.push_sfx(MechanicSfx::ErrorBuzz);
            }
            return;
        }
    }

    // Continuous hold-to-turn on bolts (LMB / E / R; hold ShiftLeft or ShiftRight to loosen)!
    let held_kind_now = hands
        .main_hand
        .and_then(|e| mq.items_q.get(e).ok().map(|(p, _, _, _)| p.kind));
    let loosening_now = actions.pressed(Action::Loosen);
    let bolt_hold = !engine.driving_mode && (actions.pressed(Action::Use) || actions.pressed(Action::Pour));
    if target.kind == InteractKind::Bolt && let Some(b_ent) = target.entity {
        let tap_bolt = interact_tap || actions.just_pressed(Action::Pour);
        if tap_bolt {
            // One click too many while drawing a bolt out does not put one back from the left hand.
            let bolts_in_hand =
                held_kind_now == Some(WorkshopKind::Fastener) || (hands.off_hand.is_some() && !loosening_now);
            if bolts_in_hand && mq.bolts_q.get(b_ent).is_ok_and(|(b, _)| !b.occupied) {
                fit_bolt(&mut commands, b_ent, &mut hands, &mut mq);
                return;
            }
            let turn = apply_bolt_turn(b_ent, held_kind_now, loosening_now, false, &mut hands, &mut mq);
            if matches!(turn, BoltTurn::Pull) {
                pull_bolt(&mut commands, b_ent, &mut hands, &mut mq);
            }
            // Held or tapped, one stroke follows another.
            hands.bolt_repeat_timer = if matches!(turn, BoltTurn::Refused | BoltTurn::Pull) { 0.40 } else { STROKE_S };
            return;
        } else if bolt_hold {
            hands.bolt_repeat_timer -= dt;
            if hands.bolt_repeat_timer <= 0.0 {
                let turn = apply_bolt_turn(b_ent, held_kind_now, loosening_now, true, &mut hands, &mut mq);
                hands.bolt_repeat_timer = if matches!(turn, BoltTurn::Refused | BoltTurn::Pull) { 0.35 } else { STROKE_S };
            }
            return;
        } else {
            hands.bolt_repeat_timer = 0.0;
        }
    } else {
        hands.bolt_repeat_timer = 0.0;
    }

    if !interact_tap {
        return;
    }

    // Place held hydraulic Jack straight onto the floor when aiming at a GREEN or RED placement ghost!
    if target.kind == InteractKind::JackPlacement
        && let Some(held_ent) = hands.main_hand
        && let Ok((p, _, _, _)) = mq.items_q.get(held_ent)
        && let Some(jk) = p.kind.jack_kind()
    {
        if !mq.jack_preview.valid {
            hands.notify(mq.jack_preview.reason.clone());
            hands.push_sfx(MechanicSfx::ErrorBuzz);
            return;
        }
        commands
            .entity(held_ent)
            .remove::<Sensor>()
            .insert(stood_body(mq.jack_preview.world_pos, mq.jack_preview.world_rot));
        if let Ok((_, _, vis_opt, tf_opt)) = mq.items_q.get_mut(held_ent) {
            if let Some(mut v) = vis_opt {
                *v = Visibility::Visible;
            }
            if let Some(mut tf) = tf_opt {
                tf.translation = mq.jack_preview.world_pos;
                tf.rotation = mq.jack_preview.world_rot;
            }
        }
        jack.register(held_ent, jk);
        if let Some(aj) = jack.jacks.iter_mut().find(|j| j.entity == held_ent) {
            aj.placed_corner = mq.jack_preview.corner;
            aj.lift_axle_pair = mq.jack_preview.lift_axle_pair;
            (aj.lift_height, aj.lift_target, aj.saddle) = (0.0, 0.0, None);
        }
        hands.main_hand = None;
        hands.notify(LocKey::InvJackPlaced.with(jk.specs().3).with(mq.jack_preview.zone));
        return;
    }

    let Some(t_ent) = target.entity else {
        return;
    };

    let held_kind = hands
        .main_hand
        .and_then(|e| mq.items_q.get(e).ok().map(|(p, _, _, _)| p.kind));

    let (mut kind, mut t_ent) = (target.kind, t_ent);
    // A tyre in the hand goes onto a bare rim that lies loose, through the socket the old one left.
    if kind == InteractKind::Item
        && let Some(held) = hands.main_hand
        && (mq.parts_q.get(held).is_ok_and(|p| is_tyre(&p.name)) || mq.tyres_q.contains(held))
        && let Some((socket, _)) =
            mq.asm_q.iter().find(|(_, a)| is_tyre(&a.part_name) && a.mount_parent == Some(t_ent))
    {
        (kind, t_ent) = (InteractKind::AssemblySocket, socket);
    }

    match kind {
        InteractKind::Item => {
            // A wheel lying loose: the pump works on it, and Shift levers its tyre off.
            let wheel = mq.parts_q.get(t_ent).ok().filter(|p| is_wheel(&p.name)).map(|p| p.name.clone());
            if let Some(wheel) = wheel {
                if chain_wheel(&mut commands, t_ent, actions.pressed(Action::Modifier), &mut hands, &mut mq) {
                    return;
                }
                if held_kind == Some(WorkshopKind::FootPump) {
                    if let Ok(mut tire) = mq.tires_q.get_mut(t_ent) {
                        super::tire_physics::pump_or_repair_tire(&mut tire, &mut hands);
                    }
                    return;
                }
                if actions.pressed(Action::Modifier) {
                    if hands.main_hand.is_some() {
                        hands.notify(LocKey::InvHandsFullDropOrPack);
                        hands.push_sfx(MechanicSfx::ErrorBuzz);
                        return;
                    }
                    if mq.cargo_q.get(t_ent).is_ok() {
                        hands.notify(LocKey::InvWheelOutOfVan);
                        hands.push_sfx(MechanicSfx::ErrorBuzz);
                        return;
                    }
                    let tyre = registry.parts_by_name.get(&tyre_of(&wheel)).copied().and_then(|e| {
                        let p = mq.parts_q.get(e).ok().filter(|p| p.installed && p.mount_parent == Some(t_ent))?;
                        Some((e, p.name.clone(), p.mount_local_tf))
                    });
                    let Some((tyre, name, mount)) = tyre else {
                        hands.notify(LocKey::InvNoTyreOnRim);
                        hands.push_sfx(MechanicSfx::ErrorBuzz);
                        return;
                    };
                    let at = held_transform(&cam_q, &name);
                    let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
                    if detach_part(&mut commands, world, &mq.hulls, tyre, at, true).is_none() {
                        return;
                    }
                    spawn_assembly_socket(&mut commands, tyre, name, Some(t_ent), mount);
                    hands.main_hand = Some(tyre);
                    hands.push_sfx(MechanicSfx::MetalDrop);
                    hands.notify(LocKey::InvTyreLevered);
                    return;
                }
            }
            // Toggle Toolbox lid / Backpack flap if clicking directly while empty-handed or holding non-storable.
            // A door that lies on the floor is not a lid: it is picked up below.
            if mq.parts_q.get(t_ent).is_err()
                && let Ok(mut hinge) = mq.hinges_q.get_mut(t_ent)
            {
                hinge.is_open = !hinge.is_open;
                hands.push_sfx(MechanicSfx::BackpackZip);
                return;
            }
            // More bolts of the size already in the hand join them.
            let stack = [hands.main_hand, hands.off_hand].into_iter().flatten().find(|&e| mq.fasteners_q.contains(e));
            if let Some(held) = stack
                && let Ok([mut have, mut more]) = mq.fasteners_q.get_many_mut([held, t_ent])
                && have.size == more.size
            {
                // A stack that has become cargo gets its body back before its weight changes.
                if let Ok((locked, at)) = mq.cargo_q.get(t_ent) {
                    unlock_cargo(&mut commands, t_ent, locked, at, Vec3::ZERO);
                }
                if have.gather(&mut more) {
                    commands.entity(t_ent).despawn();
                } else {
                    commands.entity(t_ent).insert((more.item(), Mass(more.mass_kg())));
                }
                commands.entity(held).insert((have.item(), Mass(have.mass_kg())));
                hands.notify(LocKey::InvHolding.with(item_name(&have.label())));
                hands.push_sfx(MechanicSfx::SwitchClick);
                return;
            }
            // A socket goes onto the ratchet in the hand.
            if let Some(held) = hands.main_hand
                && let Ok([(tool, ..), (part, ..)]) = mq.items_q.get_many_mut([held, t_ent])
                && matches!(tool.kind, WorkshopKind::Ratchet(_))
                && matches!(part.kind, WorkshopKind::Socket(_))
            {
                if let Ok((locked, at)) = mq.cargo_q.get(t_ent) {
                    unlock_cargo(&mut commands, t_ent, locked, at, Vec3::ZERO);
                }
                let own = mq.anchors_q.get(t_ent).copied().unwrap_or_default();
                let old = mq.fitted_q.get(held).ok().copied();
                let place = mq.globals_q.get(t_ent).map(|g| g.compute_transform());
                let Ok(mut anchors) = mq.anchors_q.get_mut(held) else { return };
                // The one that was on lies where the new one did.
                if let (Some(old), Ok(place)) = (old, place)
                    && let Ok([(mut tool, ..), (mut was, ..)]) = mq.items_q.get_many_mut([held, old.socket])
                {
                    drop_socket(&mut commands, (held, &mut tool, &mut anchors, old), &mut was, place);
                }
                let Ok([(mut tool, ..), (mut part, ..)]) = mq.items_q.get_many_mut([held, t_ent]) else {
                    return;
                };
                fit_socket(&mut commands, (held, &mut tool, &mut anchors), (t_ent, &mut part, own));
                hands.notify(LocKey::InvSocketOnRatchet.with(item_name(&tool.label)));
                hands.push_sfx(MechanicSfx::RatchetClick);
                return;
            }
            // A tool in the right hand leaves the left for one stack of bolts.
            if let Some(main) = hands.main_hand
                && hands.off_hand.is_none()
                && let Ok([(in_hand, ..), (aimed, ..)]) = mq.items_q.get_many_mut([main, t_ent])
            {
                let fastener = |k| k == WorkshopKind::Fastener;
                let (take_left, move_left) = (
                    leaves_a_hand_free(in_hand.kind) && fastener(aimed.kind),
                    fastener(in_hand.kind) && leaves_a_hand_free(aimed.kind),
                );
                if take_left {
                    let label = aimed.label.clone();
                    if let Ok((locked, at)) = mq.cargo_q.get(t_ent) {
                        unlock_cargo(&mut commands, t_ent, locked, at, Vec3::ZERO);
                    }
                    commands.entity(t_ent).insert((
                        RigidBody::Kinematic,
                        Sensor,
                        SleepingDisabled,
                        CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                    ));
                    hands.off_hand = Some(t_ent);
                    hands.push_sfx(MechanicSfx::SwitchClick);
                    hands.notify(LocKey::InvInLeftHand.with(item_name(&label)));
                    return;
                }
                if move_left {
                    hands.off_hand = hands.main_hand.take();
                }
            }
            if hands.carried().is_some() {
                hands.notify(LocKey::InvHandsFullDropOrPack);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            // Pick up physical item into hand!
            if let Ok((mut item, _, vis_opt, _)) = mq.items_q.get_mut(t_ent) {
                item.stowed_in = None;
                if let Some(hook_ent) = item.hung_on.take()
                    && let Ok((mut h, _)) = mq.hooks_q.get_mut(hook_ent)
                {
                    h.occupied = None;
                }
                if item.kind.is_jack() {
                    jack.clear_entity(t_ent);
                }
                if let Some(mut vis) = vis_opt {
                    *vis = Visibility::Visible;
                }
                if let Ok((locked, at)) = mq.cargo_q.get(t_ent) {
                    unlock_cargo(&mut commands, t_ent, locked, at, Vec3::ZERO);
                }
                if carry(item.weight_kg) == CarryClass::Drag {
                    let kg = item.weight_kg;
                    let middle = mq.coms_q.get(t_ent).map_or(Vec3::ZERO, |com| com.0);
                    let distance = match (cam_q.single(), mq.globals_q.get(t_ent)) {
                        (Ok(cam), Ok(at)) => cam.translation().xz().distance(at.transform_point(middle).xz()),
                        _ => 1.4,
                    };
                    start_drag(&mut commands, &mut hands, t_ent, distance);
                    hands.push_sfx(MechanicSfx::MetalDrop);
                    hands.notify(LocKey::InvTooHeavyDrag.with(format!("{kg:.0}")));
                    return;
                }
                // Make held item a non-colliding Sensor AND disable sleeping so physics holds it strictly in hand!
                commands.entity(t_ent).insert((
                    RigidBody::Kinematic,
                    Sensor,
                    SleepingDisabled,
                    CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                ));
                hands.main_hand = Some(t_ent);
                hands.notify(LocKey::InvPickedUp.with(item_name(&item.label)).with(format!("{:.1}", item.weight_kg)));
            }
        }
        InteractKind::BodyHoist => {
            if let Some(lift) = mq.lift.as_mut() {
                lift.pressed = true;
            }
        }
        InteractKind::LightSwitch => {
            lights.on = !lights.on;
            hands.push_sfx(MechanicSfx::SwitchClick);
            hands.notify(if lights.on { LocKey::InvShopLampsOn } else { LocKey::InvShopLampsOff });
        }
        InteractKind::Gate => {
            if let Ok(mut g) = mq.gates_q.get_mut(t_ent) {
                g.is_open = !g.is_open;
                hands.push_sfx(MechanicSfx::DoorSlam);
                hands.notify(if g.is_open { LocKey::InvGateOpened } else { LocKey::InvGateClosed });
            }
        }
        InteractKind::DoorHandle => {
            if let Ok(mut h) = mq.hinges_q.get_mut(t_ent) {
                h.is_open = !h.is_open;
                hands.push_sfx(MechanicSfx::SwitchClick);
            }
        }
        InteractKind::Hinge => {
            // If ALL bolts on this door / engine doghouse / glovebox are unbolted, clicking its body
            // physically detaches the ENTIRE panel straight into your hands!
            let detach_info = mq.parts_q.get(t_ent).ok().and_then(|p| {
                let is_detachable_hinge = p.installed
                    && (p.name.starts_with("Part_Body_Door_")
                        || p.name.starts_with("Part_Body_CargoDoor")
                        || p.name.starts_with("Part_Body_RearDoor")
                        || p.name == "Part_Body_EngineDoghouse"
                        || p.name == "Part_Body_GloveboxLid"
                        || p.name == "Part_Body_FoldingTable");
                let all_loose = !p.required_bolts.is_empty()
                    && p.required_bolts
                        .iter()
                        .all(|be| mq.bolts_q.get(*be).is_ok_and(|(b, _)| b.tightness < 0.05));
                if is_detachable_hinge && all_loose {
                    Some((p.name.clone(), p.mount_parent, p.mount_local_tf))
                } else {
                    None
                }
            });

            if let Some((name, mount_parent, mount_local_tf)) = detach_info {
                if name == "Part_Body_EngineDoghouse" && !cab.all_doghouse_unlatched() {
                    let rem = cab.latched_count();
                    hands.notify(LocKey::InvUnlatchDoghouse.with(rem));
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                if hands.main_hand.is_some() {
                    hands.notify(LocKey::InvPanelHandsFull);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                // The opening stays open and a swing under way stops: the hands move the panel now.
                if let Ok(mut h) = mq.hinges_q.get_mut(t_ent) {
                    (h.is_open, h.progress) = (true, 1.0);
                }
                let at = held_transform(&cam_q, &name);
                let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
                if detach_part(&mut commands, world, &mq.hulls, t_ent, at, true).is_none() {
                    return;
                }
                spawn_assembly_socket(&mut commands, t_ent, name.clone(), mount_parent, mount_local_tf);
                hands.main_hand = Some(t_ent);
                hands.push_sfx(MechanicSfx::MetalDrop);
                hands.notify(LocKey::InvPanelRemoved.with(Arg::name(&name)));
                return;
            }

            if let Ok(mut h) = mq.hinges_q.get_mut(t_ent) {
                // Aiming at or clicking a bolted door/doghouse/glovebox ALWAYS lights up its hinge
                // fasteners: a panel that silently refuses to come off is unusable in a sim. One the
                // latches still hold says that first.
                let latched_down =
                    h.kind == HingeKind::EngineDoghouse && !h.is_open && !cab.all_doghouse_unlatched();
                if !latched_down
                    && let Ok(p) = mq.parts_q.get(t_ent)
                    && p.installed
                    && !p.required_bolts.is_empty()
                {
                    let tight: Vec<Entity> = p
                        .required_bolts
                        .iter()
                        .copied()
                        .filter(|be| mq.bolts_q.get(*be).is_ok_and(|(b, _)| b.tightness >= 0.05))
                        .collect();
                    if !tight.is_empty() {
                        let rem = tight.len();
                        let tot = p.required_bolts.len();
                        let mm = tight
                            .first()
                            .and_then(|be| mq.bolts_q.get(*be).ok())
                            .map(|(b, _)| b.wrench_mm)
                            .unwrap_or(13);
                        mq.bolt_warn.trigger(tight, 6.0);
                        hands.notify(LocKey::InvHingeStillTight.with(rem).with(tot).with(mm));
                        hands.push_sfx(MechanicSfx::RatchetClick);
                    }
                }
                click_hinge(&mut h, &cab, &mut hands);
            }
        }
        InteractKind::CabControl => {
            if let Ok(ctrl) = mq.ctrls_q.get(t_ent) {
                hands.touch = Some((t_ent, super::player_character::TOUCH_S));
                trigger_cab_control(
                    ctrl.kind,
                    &mut cab,
                    &mut engine,
                    &mut fluids,
                    &mut hands,
                    actions.pressed(Action::Modifier),
                );
            }
        }
        InteractKind::AssemblySocket => {
            let Ok((_, asm)) = mq.asm_q.get(t_ent) else {
                return;
            };
            let state = |n: &str| {
                registry.parts_by_name.get(n).and_then(|&e| mq.parts_q.get(e).ok()).map(|p| p.installed)
            };
            if let Some(reason) = install_blocker(&asm.part_name, state) {
                hands.notify(reason);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            // Any wheel goes where a wheel is missing. All five are alike, so what moves is the
            // tyre's condition: the wheel of this place goes back on with what was in the hand, and
            // the hand's wheel is left where that one lay, with its tyre.
            let stand_in = hands.main_hand.filter(|&held| {
                held != asm.part_entity
                    && is_wheel(&asm.part_name)
                    && mq.parts_q.get(held).is_ok_and(|p| is_wheel(&p.name))
            });
            if let Some(held) = stand_in {
                let tyred = |wheel: &str| {
                    let tyre = registry.parts_by_name.get(&tyre_of(wheel)).and_then(|&e| mq.parts_q.get(e).ok());
                    tyre.is_none_or(|p| p.installed)
                };
                if !tyred(&asm.part_name) || !mq.parts_q.get(held).is_ok_and(|p| tyred(&p.name)) {
                    hands.notify(LocKey::InvBothWheelsTyred);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
            }
            // Any tyre goes onto a bare rim: the rim's own goes on with what the hand's was.
            let other_tyre = hands.main_hand.filter(|&held| {
                held != asm.part_entity
                    && is_tyre(&asm.part_name)
                    && (mq.tyres_q.contains(held) || mq.parts_q.get(held).is_ok_and(|p| is_tyre(&p.name)))
            });
            // Any service part of the socket's sort goes in: the van's own goes back on with the
            // new one's condition, and the hand's is left, worn, where the old one lay.
            let spare = hands.main_hand.filter(|&held| {
                held != asm.part_entity
                    && mq.names_q.get(held).is_ok_and(|n| interchangeable(n, &asm.part_name))
            });
            if stand_in.is_none() && other_tyre.is_none() && spare.is_none() && hands.carried() != Some(asm.part_entity) {
                hands.notify(LocKey::InvHoldToInstall.with(Arg::name(&asm.part_name)));
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            let part_ent = asm.part_entity;
            let mount_tf = asm.mount_local_tf;
            let mount_parent = asm.mount_parent;
            let part_label = asm.part_name.replace('_', " ");
            let sealed_glass = is_sealed_glass(&asm.part_name);
            let mut cur_child_bolts: Vec<Entity> = Vec::new();
            if let Ok(req_bolts) = mq.parts_q.get(part_ent).map(|p| p.required_bolts.clone()) {
                cur_child_bolts = req_bolts;
            }
            // Where the wheel of this place lies now is where the stand-in will be left.
            let left_at = stand_in
                .or(other_tyre)
                .or(spare)
                .and_then(|_| mq.globals_q.get(part_ent).ok())
                .map(|g| g.compute_transform());
            if hands.dragging == Some(part_ent) {
                hands.dragging = None;
            }
            let proxied = mq.proxies_q.iter().any(|c| c.parent() == part_ent);
            mount_part(&mut commands, part_ent, mount_parent, mount_tf, proxied);
            // Where the old service part was packed, if it was.
            let packed = spare
                .and_then(|_| mq.items_q.get(part_ent).ok())
                .and_then(|(item, ..)| item.stowed_in);
            // `mount_tf` is the closed pose of a door or lid.
            if let Ok(mut h) = mq.hinges_q.get_mut(part_ent) {
                (h.is_open, h.progress) = (false, 0.0);
            }
            // Restore bolt sockets on the reinstalled part (finger-loose 0.0 so player tightens them!)
            // Keep internal differential cover/pinion bolts intact on live axles.
            let is_axle = part_label.starts_with("Part_Axle_");
            let asm_is_block = part_label == "Part UMZ417 Block";
            for b_ent in cur_child_bolts {
                if let Ok((mut b, _)) = mq.bolts_q.get_mut(b_ent) {
                    // The pushrod cover stays on the block while it is out of the van.
                    let stayed = asm_is_block && b.name.contains("PushrodCover");
                    if !is_axle && !stayed {
                        b.tightness = 0.0;
                        sync_bolt_mesh_transform(&b, &mut mq.bolt_tf_q);
                    }
                }
                show_socket(&mut commands, b_ent);
            }
            if let Ok(mut p) = mq.parts_q.get_mut(part_ent) {
                p.installed = true;
                mq.installed.write(PartInstalled { part: part_ent, name: p.name.clone() });
            }
            commands.entity(t_ent).despawn();
            hands.main_hand = None;
            hands.push_sfx(MechanicSfx::MetalDrop);
            if let (Some(held), Some(at), Some(rim)) = (other_tyre, left_at, mount_parent) {
                // A shelf tyre carries its own condition; another wheel's is noted on its rim.
                let home = mq.parts_q.get(held).ok().and_then(|p| registry.parts_by_name.get(&rim_of(&p.name)).copied());
                if let Ok(mut shelf) = mq.tyres_q.get_mut(held) {
                    if let Ok(mut on) = mq.tires_q.get_mut(rim) {
                        let was = on.tyre();
                        on.set_tyre(*shelf);
                        *shelf = was;
                    }
                } else if let Some(home) = home
                    && let Ok([mut on, mut off]) = mq.tires_q.get_many_mut([rim, home])
                {
                    let (was, is) = (on.tyre(), off.tyre());
                    on.set_tyre(is);
                    off.set_tyre(was);
                }
                let_go(&mut commands, held, at);
                hands.notify(LocKey::InvTyreSwapped);
                return;
            }
            if let (Some(held), Some(at)) = (spare, left_at) {
                if let Ok([mut fitted, mut taken]) = mq.cond_q.get_many_mut([part_ent, held]) {
                    std::mem::swap(&mut fitted.condition, &mut taken.condition);
                }
                match packed.and_then(|bag| Some((bag, mq.stores_q.get_mut(bag).ok()?))) {
                    // The old one was in a bag: the other takes its place there.
                    Some((bag, mut store)) => {
                        for slot in store.stored_items.iter_mut().filter(|e| **e == part_ent) {
                            *slot = held;
                        }
                        if let Ok(old) = mq.stowed_q.get(part_ent)
                            && let Ok((mut item, ..)) = mq.items_q.get_mut(held)
                        {
                            item.stowed_in = Some(bag);
                            let around = bounds(mq.shapes_q.get(held).ok());
                            let pose = slot_pose(store.slots[old.slot], item.kind, around);
                            stow(&mut commands, held, bag, old.slot, pose);
                        }
                        commands.entity(part_ent).remove::<Stowed>();
                        // Out of the bag it has no place in the world until the transforms give it one.
                        if !mq.proxies_q.iter().any(|c| c.parent() == part_ent) {
                            commands.entity(part_ent).insert((Position::default(), Rotation::default()));
                        }
                    }
                    // Middle to middle: some parts' origins lie well outside them.
                    None => {
                        let middle = |e| mq.coms_q.get(e).map_or(Vec3::ZERO, |com| com.0);
                        let mut at = at;
                        at.translation = at.transform_point(middle(part_ent)) - at.rotation * middle(held);
                        let_go(&mut commands, held, at);
                    }
                }
                let pct = mq.cond_q.get(part_ent).map_or(100, |c| c.pct());
                let fitted = Arg::name(&asm.part_name);
                hands.notify(if pct >= 100 {
                    LocKey::InvFittedNew.with(fitted)
                } else {
                    LocKey::InvFittedUsed.with(fitted).with(pct)
                });
                return;
            }
            if let (Some(held), Some(at)) = (stand_in, left_at) {
                if let Ok([mut on, mut off]) = mq.tires_q.get_many_mut([part_ent, held]) {
                    let (was, is) = (on.tyre(), off.tyre());
                    on.set_tyre(is);
                    off.set_tyre(was);
                    std::mem::swap(&mut on.chains, &mut off.chains);
                }
                let_go(&mut commands, held, at);
                hands.notify(LocKey::InvWheelSwapped);
                return;
            }
            let bolted = case_bolt_prefix(&asm.part_name).is_some()
                || mq.parts_q.get(part_ent).is_ok_and(|p| !p.required_bolts.is_empty());
            let done = match (sealed_glass, bolted) {
                (true, _) => LocKey::InvInstalledSealed,
                (_, true) => LocKey::InvInstalledBolt,
                _ => LocKey::InvInstalled,
            };
            hands.notify(done.with(Arg::name(&asm.part_name)));
        }
        InteractKind::DriverSeat => {
            // Shift+E/Click on an unbolted driver seat pulls it out into hands; normal E/Click sits to drive!
            let shift_held = actions.pressed(Action::Modifier);
            if shift_held
                && let Ok(p) = mq.parts_q.get(t_ent)
                && p.installed
                && !p.required_bolts.is_empty()
            {
                let tight: Vec<Entity> = p
                    .required_bolts
                    .iter()
                    .copied()
                    .filter(|be| mq.bolts_q.get(*be).is_ok_and(|(b, _)| b.tightness >= 0.05))
                    .collect();
                if !tight.is_empty() {
                    let rem = tight.len();
                    let tot = p.required_bolts.len();
                    mq.bolt_warn.trigger(tight, 5.0);
                    hands.notify(LocKey::InvUnboltSeat.with(rem).with(tot));
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                if hands.main_hand.is_none() {
                    let (name, mount_parent, mount_local_tf) = (p.name.clone(), p.mount_parent, p.mount_local_tf);
                    let at = held_transform(&cam_q, &name);
                    let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
                    if detach_part(&mut commands, world, &mq.hulls, t_ent, at, true).is_none() {
                        return;
                    }
                    spawn_assembly_socket(&mut commands, t_ent, name, mount_parent, mount_local_tf);
                    hands.main_hand = Some(t_ent);
                    hands.push_sfx(MechanicSfx::MetalDrop);
                    hands.notify(LocKey::InvSeatRemoved);
                    return;
                }
            }
            if mq.lift.as_ref().is_some_and(|l| l.up()) {
                hands.notify(LocKey::HoistIsUp);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            engine.driving_mode = true;
            engine.cab_toggle_cooldown = 0.40;
            hands.notify(LocKey::InvInCabKey);
        }
        InteractKind::LampHook => {
            if let Some(held_ent) = hands.main_hand
                && held_kind == Some(WorkshopKind::WorkLamp)
                && let Ok((mut hook, hgtf)) = mq.hooks_q.get_mut(t_ent)
                && hook.occupied.is_none()
            {
                let hpos = hang_point(hgtf.translation());
                if let Ok((mut item, _, _, tf_opt)) = mq.items_q.get_mut(held_ent) {
                    item.hung_on = Some(t_ent);
                    hook.occupied = Some(held_ent);
                    commands.entity(held_ent).insert(hung_body(hpos));
                    if let Some(mut tf) = tf_opt {
                        tf.translation = hpos;
                        tf.rotation = Quat::IDENTITY;
                    }
                    hands.main_hand = None;
                    hands.notify(LocKey::InvLampHung.with(hook.label));
                    hands.push_sfx(MechanicSfx::MetalDrop);
                }
            } else if hands.carried().is_none()
                && let Ok((mut hook, _)) = mq.hooks_q.get_mut(t_ent)
                && let Some(lamp) = hook.occupied
                && let Ok((mut item, _, vis, _)) = mq.items_q.get_mut(lamp)
            {
                (hook.occupied, item.hung_on) = (None, None);
                commands.entity(lamp).insert(held_body());
                if let Some(mut vis) = vis {
                    *vis = Visibility::Visible;
                }
                hands.main_hand = Some(lamp);
                hands.notify(LocKey::InvLampTaken.with(hook.label));
                hands.push_sfx(MechanicSfx::MetalDrop);
            } else {
                hands.notify(LocKey::InvHookNeedsLamp);
            }
        }
        InteractKind::Bolt => {
            // Handled above with continuous hold-to-turn & thread extraction.
        }
        InteractKind::ShopItem => {
            let Ok((display, models, at)) = mq.displays_q.get(t_ent) else {
                return;
            };
            if !mq.orders.spend(display.price) {
                hands.notify(LocKey::InvNotEnoughMoney.with(item_name(&display.label)).with(display.price));
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            // Out from the shelf, towards the room; a tyre needs more of it.
            let out = if is_tyre_display(&display.node) { 0.9 } else { 0.55 };
            let mut at = at.translation() + Vec3::new(-out, 0.05, 0.0);
            // On top of whatever already lies there, not inside it.
            let taken = |at: Vec3| {
                mq.lying_q.iter().any(|(e, g)| {
                    let off = g.translation() - at;
                    off.xz().length() < 0.45
                        && off.y.abs() < 0.25
                        && mq.items_q.get(e).is_ok_and(|(item, ..)| item.stowed_in.is_none())
                })
            };
            for _ in 0..6 {
                if taken(at) {
                    at.y += 0.3;
                }
            }
            deliver(&mut commands, &mut mq.queue, &mut mq.shop, display, models.iter(), at);
            hands.notify(
                LocKey::InvBought.with(item_name(&display.label)).with(display.price).with(mq.orders.money_uah),
            );
            hands.push_sfx(MechanicSfx::SwitchClick);
        }
        InteractKind::Connector => handle_wire_click(t_ent, &mut mq, &mut hands, &registry, cam_q.single().ok()),
        InteractKind::FluidPoint => {
            if mq.points_q.get(t_ent).is_ok_and(|(_, p, ..)| p.kind == ServicePointKind::OilDipstick) {
                // Drawn right out: it has no bolts, and its point would otherwise keep every click.
                const DIPSTICK: &str = "Part_UMZ417_Dipstick";
                let Some(&stick) = registry.parts_by_name.get(DIPSTICK) else {
                    return;
                };
                let Ok((mount_parent, mount_tf, installed)) =
                    mq.parts_q.get(stick).map(|p| (p.mount_parent, p.mount_local_tf, p.installed))
                else {
                    return;
                };
                if !installed || hands.main_hand.is_some() {
                    hands.notify(LocKey::InvHandsFullRemove);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                let at = held_transform(&cam_q, DIPSTICK);
                let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
                if detach_part(&mut commands, world, &mq.hulls, stick, at, true).is_none() {
                    return;
                }
                spawn_assembly_socket(&mut commands, stick, DIPSTICK.to_owned(), mount_parent, mount_tf);
                hands.main_hand = Some(stick);
                hands.push_sfx(MechanicSfx::MetalDrop);
                hands.notify(LocKey::InvDrewDipstick.with(super::fluids::dipstick_reading(fluids.oil_liters)));
            } else if let Ok((_, point, at, _)) = mq.points_q.get(t_ent)
                && point.kind.takes().is_some()
            {
                // The funnel is stood in a filler, and taken out again with an empty hand.
                let (kind, at) = (point.kind, at.translation());
                if held_kind == Some(WorkshopKind::Funnel)
                    && let (Some(funnel), Some(root)) = (hands.main_hand, registry.root)
                    && let Ok(van) = mq.globals_q.get(root)
                {
                    let van = van.compute_transform();
                    // Its stem goes down the neck.
                    let seat = at - Vec3::Y * FUNNEL_STEM_M;
                    let local = Transform::from_translation(van.rotation.inverse() * (seat - van.translation));
                    stow(&mut commands, funnel, root, 0, local);
                    if let Ok((mut item, ..)) = mq.items_q.get_mut(funnel) {
                        item.stowed_in = Some(root);
                    }
                    if let Some((_, other)) = fluids.funnel_at.replace((kind, funnel))
                        && other != funnel
                    {
                        let_go(&mut commands, other, Transform::from_translation(at + Vec3::Y * 0.3));
                    }
                    hands.main_hand = None;
                    hands.push_sfx(MechanicSfx::SwitchClick);
                    hands.notify(LocKey::InvFunnelIn);
                } else if hands.main_hand.is_none()
                    && let Some((_, funnel)) = fluids.funnel_at.filter(|&(k, _)| k == kind)
                {
                    fluids.funnel_at = None;
                    if let Ok((mut item, ..)) = mq.items_q.get_mut(funnel) {
                        item.stowed_in = None;
                    }
                    let hold = cam_q.single().map_or(Transform::from_translation(at), |c| c.compute_transform());
                    unstow(&mut commands, funnel, hold);
                    hands.main_hand = Some(funnel);
                    hands.push_sfx(MechanicSfx::SwitchClick);
                } else if !matches!(held_kind, Some(WorkshopKind::Jerrycan20L | WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L)) {
                    hands.notify(LocKey::InvHoldCanister);
                }
            }
        }
        InteractKind::Spill => {
            if held_kind != Some(WorkshopKind::Rag) {
                hands.notify(LocKey::InvTakeRag);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
            }
        }
        InteractKind::Part => {
            let Ok((name, mount_parent, mount_local_tf, installed, req_bolts_len, all_loose)) =
                mq.parts_q.get(t_ent).map(|p| {
                    let loose = p
                        .required_bolts
                        .iter()
                        .all(|be| mq.bolts_q.get(*be).is_ok_and(|(b, _)| b.tightness < 0.05));
                    (
                        p.name.clone(),
                        p.mount_parent,
                        p.mount_local_tf,
                        p.installed,
                        p.required_bolts.len(),
                        loose,
                    )
                })
            else {
                return;
            };
            if hands.main_hand == Some(t_ent) {
                return;
            }
            if name.contains("SparkPlug") && held_kind != Some(WorkshopKind::SparkPlugWrench) {
                hands.notify(LocKey::InvNeedPlugWrench);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            if name == "Part_UMZ417_OilFilter_Cartridge"
                && installed
                && held_kind != Some(WorkshopKind::OilFilterWrench)
            {
                hands.notify(LocKey::InvNeedFilterWrench);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            if is_sealed_glass(&name) && installed && held_kind != Some(WorkshopKind::Screwdriver) {
                hands.notify(LocKey::InvNeedSealScrewdriver);
                hands.push_sfx(MechanicSfx::ErrorBuzz);
                return;
            }
            if is_wheel(&name) && chain_wheel(&mut commands, t_ent, actions.pressed(Action::Modifier), &mut hands, &mut mq) {
                return;
            }
            // Repair / patch & pump a wheel tire directly with the physical Foot Pump!
            if (name.starts_with("Part_Wheel_Rim_") || name.starts_with("Part_Wheel_Tire_"))
                && held_kind == Some(WorkshopKind::FootPump)
            {
                let rim_ent = if name.starts_with("Part_Wheel_Tire_") {
                    let rim_nm = name.replace("Part_Wheel_Tire_", "Part_Wheel_Rim_");
                    registry.parts_by_name.get(&rim_nm).copied().unwrap_or(t_ent)
                } else {
                    t_ent
                };
                if let Ok(mut tire) = mq.tires_q.get_mut(rim_ent) {
                    super::tire_physics::pump_or_repair_tire(&mut tire, &mut hands);
                }
                return;
            }
            if installed {
                // Check physical disassembly interlocks (AirFilter Wingnut/Lid, Distributor Cap, Gearbox TopCover & bolts)!
                let ro_parts = mq.parts_q.as_readonly();
                let ro_bolts = mq.bolts_q.as_readonly();
                let req_bolts_vec = mq
                    .parts_q
                    .get(t_ent)
                    .map(|p| p.required_bolts.clone())
                    .unwrap_or_default();
                if let Err(msg) = check_removal_interlock(&name, &ro_parts, &ro_bolts, &registry) {
                    let tight = super::gearbox_sim::blocking_bolts_for_part(&name, &req_bolts_vec, &ro_bolts, &registry);
                    if !tight.is_empty() {
                        mq.bolt_warn.trigger(tight, 5.0);
                    }
                    hands.notify(msg);
                    // A list of parts takes longer to read.
                    if name == ENGINE_BLOCK {
                        hands.toast_timer = 7.0;
                    }
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                if !all_loose
                    && name != ENGINE_BLOCK
                    && !name.contains("SparkPlug")
                    && !name.contains("Wiper")
                    && name != "Part_Axle_Rear"
                    && name != "Part_Axle_Front"
                {
                    let tight = super::gearbox_sim::blocking_bolts_for_part(&name, &req_bolts_vec, &ro_bolts, &registry);
                    let rem = tight.len();
                    mq.bolt_warn.trigger(tight, 5.0);
                    hands.notify(LocKey::InvUnboltRemaining.with(rem).with(req_bolts_len));
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                // Live solid axles (`Part_Axle_Rear` / `Part_Axle_Front`) CAN now be removed once
                // wheels, U-bolts, shock bottom bolts, driveshaft diff bolts are loose/off and a jack supports the van!
                let is_axle_drop = name == "Part_Axle_Rear" || name == "Part_Axle_Front";
                if is_axle_drop {
                    let is_front = name == "Part_Axle_Front";
                    let (steps, tight_bolts, supported) = axle_removal_blockers(
                        is_front,
                        &registry,
                        &jack,
                        |nm| {
                            registry
                                .parts_by_name
                                .get(nm)
                                .and_then(|e| ro_parts.get(*e).ok())
                                .is_some_and(|p| p.installed)
                        },
                        |be| ro_bolts.get(be).is_ok_and(|(b, _)| b.tightness >= 0.05),
                    );
                    if !steps.is_empty() {
                        if !tight_bolts.is_empty() {
                            mq.bolt_warn.trigger(tight_bolts, 6.5);
                        }
                        if !supported {
                            mq.jack_pad_hint.trigger(
                                if is_front { WheelCorner::FrontLeft } else { WheelCorner::RearLeft },
                                5.0,
                            );
                        }
                        let steps = Arg::List(steps.into_iter().map(Arg::from).collect());
                        hands.notify(LocKey::InvAxleBlocked.with(Arg::name(&name)).with(steps));
                        hands.push_sfx(MechanicSfx::ErrorBuzz);
                        return;
                    }
                }
                if name == "Part_Frame_Ladder" {
                    let left = super::gearbox_sim::frame_carries(mq.parts_q.iter(), 12);
                    hands.notify(left);
                    // A list of parts takes longer to read.
                    hands.toast_timer = 9.0;
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                if let Some((_, click_hint)) = structural_part_hint(&name) {
                    hands.notify(click_hint);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                let pried_glass = is_sealed_glass(&name);
                let tool_unscrew_drop = pried_glass
                    || (name.contains("SparkPlug") && held_kind == Some(WorkshopKind::SparkPlugWrench))
                    || (name == "Part_UMZ417_OilFilter_Cartridge"
                        && held_kind == Some(WorkshopKind::OilFilterWrench));
                if hands.main_hand.is_some() && !tool_unscrew_drop && !is_axle_drop {
                    hands.notify(LocKey::InvHandsFullRemove);
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                // Bolt sockets of a detached part go with it unseen; the differential covers of a
                // dropped axle stay.
                let at = held_transform(&cam_q, &name);
                let world = DetachWorld { parts: &mut mq.parts_q, detached: &mut mq.detached };
                let Some(body) = detach_part(&mut commands, world, &mq.hulls, t_ent, at, !is_axle_drop) else {
                    return;
                };
                spawn_assembly_socket(&mut commands, t_ent, name.clone(), mount_parent, mount_local_tf);
                if is_axle_drop {
                    let veh_rot = Quat::from_rotation_y(engine.veh_yaw)
                        * Quat::from_euler(EulerRot::XYZ, engine.veh_pitch, 0.0, engine.veh_roll);
                    let axle_pos = (engine.veh_pos + veh_rot * mount_local_tf.translation - Vec3::Y * 0.08)
                        .max(Vec3::new(-999.0, 0.22, -999.0));
                    let axle_tf = Transform::from_translation(axle_pos).with_rotation(veh_rot);
                    let_go(&mut commands, t_ent, axle_tf);
                    hands.push_sfx(MechanicSfx::DoorSlam);
                    let kg = body.mass_kg;
                    hands.notify(LocKey::InvUnmounted.with(Arg::name(&name)).with(format!("{kg:.0}")));
                } else if tool_unscrew_drop {
                    // A pane lands at the player's feet, not inside the van it came out of.
                    let ahead = if pried_glass { 0.30 } else { 0.72 };
                    let drop_tf = cam_q
                        .single()
                        .map(|g| {
                            let ctf = g.compute_transform();
                            Transform::from_translation(ctf.transform_point(Vec3::new(0.18, -0.22, -ahead)))
                                .with_rotation(ctf.rotation)
                        })
                        .unwrap_or(at);
                    let mut drop_tf = drop_tf;
                    if let Ok(cam_gtf) = cam_q.single() {
                        let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
                        let solid = |e| stops_items(e, &mq.sensors_q, &mq.doorways_q);
                        drop_tf.translation = pulled_back(
                            &mq.spatial,
                            &body.collider,
                            cam_gtf.translation(),
                            drop_tf.translation,
                            drop_tf.rotation,
                            &filter,
                            &solid,
                        );
                    }
                    let_go(&mut commands, t_ent, drop_tf);
                    hands.use_anim_timer = 0.35;
                    hands.push_sfx(MechanicSfx::RatchetClick);
                    let done = if pried_glass { LocKey::InvPriedOut } else { LocKey::InvUnscrewed };
                    hands.notify(done.with(Arg::name(&name)));
                } else {
                    hands.main_hand = Some(t_ent);
                    hands.push_sfx(MechanicSfx::MetalDrop);
                    hands.notify(LocKey::InvHoldingPart.with(Arg::name(&name)));
                }
            } else {
                if let Ok(mut p) = mq.parts_q.get_mut(t_ent) {
                    p.installed = true;
                }
                mq.installed.write(PartInstalled { part: t_ent, name: name.clone() });
                hands.push_sfx(MechanicSfx::MetalDrop);
                hands.notify(LocKey::InvInstalled.with(Arg::name(&name)));
            }
        }
        InteractKind::None | InteractKind::JackPlacement => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_drop_pack_backpack_keys(
    mut commands: Commands,
    spatial_query: SpatialQuery,
    actions: Actions,
    capture: Res<super::player::LookCaptureState>,
    mut engine: ResMut<super::engine_sim::EngineSimState>,
    (registry, lift): (Res<BukhankaRegistry>, Option<Res<super::body_lift::BodyLift>>),
    gtf_q: Query<&GlobalTransform>,
    target: Res<InteractionTarget>,
    mut hands: ResMut<HandsState>,
    cam_q: Query<&GlobalTransform, With<super::player::PlayerCamera>>,
    player_q: Query<(Entity, &GlobalTransform), With<super::player::FirstPersonPlayer>>,
    mut items_q: Query<(
        &mut PhysicalItem,
        Option<&mut StorageContainer>,
        &mut Visibility,
        &mut Transform,
        Option<&mut LinearVelocity>,
        Option<&mut AngularVelocity>,
    )>,
    mut hinges_q: Query<&mut HingePart>,
    children_q: Query<&Children>,
    place_preview: Res<super::socket_behaviour::SurfacePlacePreview>,
    (rest_q, cargo_q, mut held_cable, colliders_q, sensors_q, doorways_q, parents_q, stowed_q, mut fasteners_q): (
        Query<&RestPose>,
        Query<(&CargoLocked, &GlobalTransform)>,
        ResMut<HeldCable>,
        Query<&Collider>,
        Query<(), With<Sensor>>,
        Query<&DoorwayCollider>,
        Query<&ChildOf>,
        Query<&Stowed>,
        Query<&mut LooseFastener>,
    ),
) {
    if !capture.captured || engine.driving_mode {
        return;
    }
    if actions.just_pressed(Action::Drop) && held_cable.held.take().is_some() {
        hands.notify(LocKey::InvLetGoWire);
        return;
    }

    // F: Instant enter cab when standing near the left driver door (+X) or seat (classic My Summer/Winter Car feel!)
    // Guarded by cab_toggle_cooldown so exiting with F NEVER immediately re-enters on the same frame!
    if actions.just_pressed(Action::Pack)
        && engine.cab_toggle_cooldown <= 0.0
        && target.kind != InteractKind::Item
        && target.entity.and_then(|t| container_of(t, &items_q, &parents_q)).is_none()
        && let Some(root_ent) = registry.root
        && let Ok(rgtf) = gtf_q.get(root_ent)
        && let Ok(cam_gtf) = cam_q.single()
    {
        let rtf = rgtf.compute_transform();
        let door_world = rtf.transform_point(Vec3::new(0.95, 1.15, 1.15));
        let seat_world = rtf.transform_point(engine.driver_cam_pos);
        let ppos = cam_gtf.translation();
        if ppos.distance(door_world) < 3.4 || ppos.distance(seat_world) < 3.0 {
            if lift.as_ref().is_some_and(|l| l.up()) {
                hands.notify(LocKey::HoistIsUp);
                return;
            }
            engine.driving_mode = true;
            engine.cab_toggle_cooldown = 0.40;
            hands.notify(LocKey::InvInCabKey);
            return;
        }
    }

    if hands.dragging.is_some() && (actions.just_pressed(Action::Drop) || actions.just_pressed(Action::Pack)) {
        let_go_of_drag(&mut commands, &mut hands);
        hands.notify(LocKey::InvLetGo);
        return;
    }

    // No room where the ghost stands red: it stays in the hand.
    if actions.just_pressed(Action::Drop)
        && !actions.pressed(Action::Modifier)
        && hands.main_hand.is_some()
        && place_preview.active
        && !place_preview.valid
    {
        hands.notify(LocKey::InvNoRoom);
        hands.push_sfx(MechanicSfx::ErrorBuzz);
        return;
    }

    // Q: Place held item/part ANYWHERE cleanly onto the aimed surface (floor, workbench, cargo bay, ground!)
    // Shift+Q: Toss it gently forward. Always sync BOTH Transform AND Avian3D Position/Rotation!
    if actions.just_pressed(Action::Drop)
        && let Some(held_ent) = hands.main_hand.take()
        && let Ok(cam_gtf) = cam_q.single()
    {
        let origin = cam_gtf.translation();
        let fwd = cam_gtf.forward().as_vec3();
        let fwd_flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
        let tossing = actions.pressed(Action::Modifier);
        let (drop_pos, drop_rot, toss_vel) = if !tossing && place_preview.active {
            (place_preview.world_pos, place_preview.world_rot, Vec3::ZERO)
        } else {
            let mut excl = vec![held_ent];
            let mut min_drop_y = origin.y - 0.90;
            if let Ok((pe, pgtf)) = player_q.single() {
                excl.push(pe);
                min_drop_y = pgtf.translation().y - 0.35;
            }
            let drop_dist = spatial_query
                .cast_ray(
                    origin,
                    Dir3::new(fwd).unwrap_or(Dir3::NEG_Z),
                    1.25,
                    true,
                    &seen_from(
                        &spatial_query,
                        origin,
                        &SpatialQueryFilter::from_mask([SimLayer::World, SimLayer::CargoBay]).with_excluded_entities(excl),
                    ),
                )
                .map(|h| (h.distance - 0.18).clamp(0.45, 1.05))
                .unwrap_or(1.05);
            let mut p = origin + fwd * drop_dist;
            let horiz = Vec3::new(p.x - origin.x, 0.0, p.z - origin.z);
            if horiz.length() < 0.68 {
                p.x = origin.x + fwd_flat.x * 0.78;
                p.z = origin.z + fwd_flat.z * 0.78;
            }
            p.y = p.y.max(min_drop_y);
            let yaw = (-fwd_flat.x).atan2(-fwd_flat.z);
            let v = if tossing {
                fwd * 3.4 + Vec3::new(0.0, 0.8, 0.0)
            } else {
                fwd_flat * 0.25
            };
            let rest = rest_q.get(held_ent).map_or(Quat::IDENTITY, |r| r.rotation);
            let turn = Quat::from_rotation_y(yaw) * rest;
            // Not on the far side of a wall.
            if let Ok(collider) = colliders_q.get(held_ent) {
                let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
                let solid = |e| stops_items(e, &sensors_q, &doorways_q);
                p = pulled_back(&spatial_query, collider, origin, p, turn, &filter, &solid);
            }
            (p, turn, v)
        };
        // Clear of the van where it is let go, it meets it from the first step; overlapping it, it
        // falls out first, as a part held through it must.
        let mut layers = loose_layers();
        let mut clear = false;
        if let (Some(van), Ok(collider)) = (registry.root, colliders_q.get(held_ent)) {
            let vehicles = SpatialQueryFilter::from_mask(SimLayer::Vehicle);
            clear = !spatial_query.shape_intersections(collider, drop_pos, drop_rot, &vehicles).contains(&van);
            if clear {
                layers.filters.add(SimLayer::Vehicle);
            }
        }

        if let Ok((item, _, mut vis, mut tf, lv_opt, av_opt)) = items_q.get_mut(held_ent) {
            let mut entity = commands.entity(held_ent);
            entity.remove::<(Sensor, SleepingDisabled)>().insert((
                RigidBody::Dynamic,
                Position(drop_pos),
                Rotation(drop_rot),
                layers,
            ));
            if clear {
                entity.insert(ClearOfVehicle);
            }
            *vis = Visibility::Visible;
            tf.translation = drop_pos;
            tf.rotation = drop_rot;
            if let Some(mut lv) = lv_opt {
                lv.0 = toss_vel;
            }
            if let Some(mut av) = av_opt {
                av.0 = Vec3::ZERO;
            }
            let done = if !tossing && place_preview.active { LocKey::InvPlaced } else { LocKey::InvDropped };
            hands.notify(done.with(item_name(&item.label)));
        }
        return;
    }

    // B: Wear / remove `Item_Backpack_Canvas`!
    if actions.just_pressed(Action::Backpack) {
        if let Some(bp_ent) = hands.worn_backpack.take() {
            // Set backpack down safely ahead of player and open its flap!
            if let Ok(cam_gtf) = cam_q.single() {
                let fwd = cam_gtf.forward().as_vec3();
                let fwd_flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
                let mut place_pos = cam_gtf.translation() + fwd_flat * 0.95 - Vec3::new(0.0, 0.55, 0.0);
                // Upright, its front to the player, so that what is in it lies as it was packed.
                let turn = Quat::from_rotation_y((-fwd_flat.x).atan2(-fwd_flat.z));
                if let Ok(collider) = colliders_q.get(bp_ent) {
                    let filter = SpatialQueryFilter::from_mask(SOLID_LAYERS);
                    let solid = |e| stops_items(e, &sensors_q, &doorways_q);
                    place_pos = pulled_back(&spatial_query, collider, cam_gtf.translation(), place_pos, turn, &filter, &solid);
                }
                if let Ok((_, _, mut vis, mut tf, lv_opt, av_opt)) = items_q.get_mut(bp_ent) {
                    commands.entity(bp_ent).remove::<(Sensor, SleepingDisabled)>().insert((
                        RigidBody::Dynamic,
                        Position(place_pos),
                        Rotation(turn),
                        loose_layers(),
                    ));
                    tf.rotation = turn;
                    *vis = Visibility::Visible;
                    tf.translation = place_pos;
                    if let Some(mut lv) = lv_opt {
                        lv.0 = Vec3::ZERO;
                    }
                    if let Some(mut av) = av_opt {
                        av.0 = Vec3::ZERO;
                    }
                }
                if let Ok(chs) = children_q.get(bp_ent) {
                    for ch in chs.iter() {
                        if let Ok(mut hinge) = hinges_q.get_mut(ch) {
                            hinge.is_open = true;
                        }
                    }
                }
                hands.push_sfx(MechanicSfx::BackpackZip);
                hands.notify(LocKey::InvBackpackPlaced);
            }
        } else {
            let bag = |e: &Entity| items_q.get(*e).is_ok_and(|(item, ..)| item.kind == WorkshopKind::Backpack);
            let held = hands.main_hand.filter(bag);
            let aimed = target.entity.and_then(|t| container_of(t, &items_q, &parents_q)).filter(bag);
            let Some(bag_ent) = held.or(aimed) else {
                hands.notify(LocKey::InvBackpackLookAt);
                return;
            };
            if let Ok((locked, at)) = cargo_q.get(bag_ent) {
                unlock_cargo(&mut commands, bag_ent, locked, at, Vec3::ZERO);
            }
            commands.entity(bag_ent).insert((
                RigidBody::Kinematic,
                Sensor,
                SleepingDisabled,
                CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
            ));
            if let Ok((_, _, mut vis, ..)) = items_q.get_mut(bag_ent) {
                *vis = Visibility::Hidden;
            }
            // The flap goes shut as it is swung up.
            for lid in children_q.get(bag_ent).into_iter().flat_map(|c| c.iter()) {
                if let Ok(mut hinge) = hinges_q.get_mut(lid) {
                    (hinge.is_open, hinge.progress) = (false, 0.0);
                    let shut = hinge.closed_rotation;
                    commands.entity(lid).entry::<Transform>().and_modify(move |mut t| t.rotation = shut);
                }
            }
            if held.is_some() {
                hands.main_hand = None;
            }
            hands.worn_backpack = Some(bag_ent);
            hands.push_sfx(MechanicSfx::BackpackZip);
            hands.notify(LocKey::InvBackpackOn);
        }
        return;
    }

    // F: put the held thing into the open box or bag aimed at, or take the last one out.
    if actions.just_pressed(Action::Pack) {
        let aimed = target.entity.and_then(|t| container_of(t, &items_q, &parents_q));
        let Some(box_ent) = aimed else {
            if hands.main_hand.is_some() {
                let how = if hands.worn_backpack.is_some() {
                    LocKey::InvTakeBackpackOff
                } else {
                    LocKey::InvLookAtContainer
                };
                hands.notify(how);
            }
            return;
        };
        if hands.main_hand == Some(box_ent) {
            return;
        }
        let shut = children_q
            .get(box_ent)
            .is_ok_and(|c| c.iter().any(|lid| hinges_q.get(lid).is_ok_and(|h| !h.is_open)));
        if shut {
            hands.notify(LocKey::InvOpenLid);
            hands.push_sfx(MechanicSfx::ErrorBuzz);
            return;
        }
        let Ok((box_item, Some(cont), ..)) = items_q.get(box_ent) else {
            return;
        };
        let box_kind = box_item.kind;
        let Some(held_ent) = hands.main_hand else {
            let Some(&out) = cont.stored_items.last() else { return };
            if let Ok((_, Some(mut cont), ..)) = items_q.get_mut(box_ent) {
                cont.stored_items.pop();
            }
            if let Ok((mut item, ..)) = items_q.get_mut(out) {
                item.stowed_in = None;
                let at = gtf_q.get(out).map_or(Transform::IDENTITY, |g| g.compute_transform());
                unstow(&mut commands, out, at);
                hands.main_hand = Some(out);
                hands.push_sfx(MechanicSfx::BackpackZip);
                hands.notify(LocKey::InvUnpacked.with(item_name(&item.label)));
            }
            return;
        };

        let Ok((thing, ..)) = items_q.get(held_ent) else {
            return;
        };
        let used = cont.stored_items.iter().filter_map(|&e| items_q.get(e).ok()).fold((0.0, 0.0), |(kg, l), (p, ..)| {
            (kg + p.weight_kg, l + p.volume_l)
        });
        // Bolts first join a handful of their size that is in there, up to eight to a slot.
        if let Ok(have) = fasteners_q.get(held_ent) {
            let stack = cont.stored_items.iter().copied().find(|&e| {
                fasteners_q.get(e).is_ok_and(|s| s.size == have.size && s.count < HANDFUL)
            });
            if let Some(stack) = stack
                && let Ok([mut stored, mut have]) = fasteners_q.get_many_mut([stack, held_ent])
            {
                let moved = f32::from(have.count.min(HANDFUL - stored.count));
                let each = have.item();
                let (kg, l) = (moved * each.weight_kg / f32::from(have.count), moved * each.volume_l / f32::from(have.count));
                if used.0 + kg > cont.max_kg + 1e-3 || used.1 + l > cont.max_volume_l + 1e-3 {
                    hands.notify(if used.0 + kg > cont.max_kg { Refusal::Weight } else { Refusal::Volume }.why(item_name(&each.label)));
                    hands.push_sfx(MechanicSfx::ErrorBuzz);
                    return;
                }
                let emptied = stored.gather(&mut have);
                let mut full = stored.item();
                full.stowed_in = Some(box_ent);
                commands.entity(stack).insert((full, Mass(stored.mass_kg())));
                if emptied {
                    commands.entity(held_ent).despawn();
                    hands.main_hand = None;
                } else {
                    commands.entity(held_ent).insert((have.item(), Mass(have.mass_kg())));
                }
                hands.push_sfx(MechanicSfx::BackpackZip);
                hands.notify(LocKey::InvPackedStack.with(item_name(&stored.label())));
                return;
            }
        }
        let taken: Vec<usize> = cont.stored_items.iter().filter_map(|&e| stowed_q.get(e).ok().map(|s| s.slot)).collect();
        let around = bounds(colliders_q.get(held_ent).ok());
        match pack_check(box_kind, cont, used, &taken, thing, around.1) {
            Err(refusal) => {
                hands.notify(refusal.why(item_name(&thing.label)));
                hands.push_sfx(MechanicSfx::ErrorBuzz);
            }
            Ok(slot) => {
                let pose = slot_pose(cont.slots[slot], thing.kind, around);
                let packed = item_name(&thing.label);
                stow(&mut commands, held_ent, box_ent, slot, pose);
                if let Ok((_, Some(mut cont), ..)) = items_q.get_mut(box_ent) {
                    cont.stored_items.push(held_ent);
                }
                if let Ok((mut item, ..)) = items_q.get_mut(held_ent) {
                    item.stowed_in = Some(box_ent);
                }
                hands.main_hand = None;
                hands.push_sfx(MechanicSfx::BackpackZip);
                hands.notify(LocKey::InvPacked.with(packed));
            }
        }
    }
}

/// The toolbox or backpack aimed at, by itself or by its lid.
fn container_of<F: bevy::ecs::query::QueryFilter>(
    target: Entity,
    items_q: &Query<
        (
            &mut PhysicalItem,
            Option<&mut StorageContainer>,
            &mut Visibility,
            &mut Transform,
            Option<&mut LinearVelocity>,
            Option<&mut AngularVelocity>,
        ),
        F,
    >,
    parents_q: &Query<&ChildOf>,
) -> Option<Entity> {
    let holds = |e: Entity| items_q.get(e).is_ok_and(|(_, c, ..)| c.is_some());
    if holds(target) {
        return Some(target);
    }
    parents_q.get(target).ok().map(ChildOf::parent).filter(|&p| holds(p))
}

fn update_carried_weight(
    mut hands: ResMut<HandsState>,
    items_q: Query<&PhysicalItem>,
    conts_q: Query<&StorageContainer>,
) {
    let hand_kg = hands
        .main_hand
        .and_then(|e| {
            let inside = conts_q.get(e).map_or(0.0, |c| c.current_kg(&items_q));
            items_q.get(e).ok().map(|p| p.weight_kg + inside)
        })
        .unwrap_or(0.0);
    let bag_kg = hands
        .worn_backpack
        .and_then(|be| {
            let base = items_q.get(be).ok().map(|p| p.weight_kg).unwrap_or(0.0);
            let inside = conts_q.get(be).ok().map(|c| c.current_kg(&items_q)).unwrap_or(0.0);
            Some(base + inside)
        })
        .unwrap_or(0.0);
    let hand_kg = hand_kg + hands.off_hand.and_then(|e| items_q.get(e).ok()).map_or(0.0, |p| p.weight_kg);
    hands.held_kg = hand_kg;
    hands.carried_weight_kg = hand_kg + bag_kg;
}
