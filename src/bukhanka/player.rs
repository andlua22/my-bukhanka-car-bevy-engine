use avian3d::prelude::*;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::Hdr;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceTransmission};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorMoved, CursorOptions, PrimaryWindow, WindowFocused};
use bevy_atmos::AtmosCamera;
use bevy_tnua::builtins::{
    TnuaBuiltinJump, TnuaBuiltinJumpConfig, TnuaBuiltinWalk, TnuaBuiltinWalkConfig,
};
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;

use super::bolts::LooseFastener;
use super::i18n::{Arg, LocKey, Msg};
use super::input::{Action, Actions};
use super::settings::{FOV_RANGE, GameSettings};
use super::state::InWorld;
use super::assets::{
    BoltSocket, BukhankaRegistry, DetachablePart, HingeKind, HingePart, VehicleModule, WiringConnector,
};
use super::body_layout as layout;
use super::body_layout::DoorwayCollider;
use super::cab_controls::CabControl;
use super::engine_sim::EngineSimState;
use super::environment::{GarageGate, GarageLightSwitch, WorkLampHook};
use super::flexible_wiring::{CablePlug, Harness, HeldCable, cable_id};
use super::storage::LidPick;
use super::socket_behaviour::SocketColorKind;
use super::fluids::{FluidContainer, FluidServicePoint, ServicePointKind, SpillDecal, VehicleFluids};
use super::wrench::{Fit, tool_fits};
use super::hands::{CarryClass, can_jump, carry, look_factor, move_factor};
use super::gearbox_sim::{
    BLOCK_BOLTS, ENGINE_BLOCK, PartAssemblySocket, PartCondition, case_bolt_prefix, meant_by_a_bare_hand, rides_on_block,
};
use super::shelf_items::ShopDisplay;
use super::wear::fits_socket;
use super::save::PlayerDto;
use super::inventory::{
    HandsState, InteractKind, InteractionTarget, PhysicalItem, SimLayer, StorageContainer,
    ToolReq, WorkshopKind, item_name,
};

#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum PlayerControlScheme {
    Jump(TnuaBuiltinJump),
}

#[derive(Component)]
#[require(BodyMemory)]
pub struct FirstPersonPlayer {
    pub yaw: f32,
    pub pitch: f32,
    pub crouching: bool,
    pub bob_phase: f32,
}

/// What the body remembers from one frame to the next: whether it was in the cab, how the van was
/// turned then, and whether it has its crouching capsule.
#[derive(Component, Default)]
pub struct BodyMemory {
    was_driving: bool,
    prev_veh_yaw: f32,
    short: bool,
}

#[derive(Component)]
pub struct PlayerCamera;

/// Live pointer lock, tab menu & FOV settings state.
#[derive(Resource)]
pub struct LookCaptureState {
    pub captured: bool,
    pub menu_open: bool,
    pub base_fov_deg: f32,
}

impl Default for LookCaptureState {
    fn default() -> Self {
        Self {
            captured: true,
            menu_open: false,
            base_fov_deg: 72.0,
        }
    }
}

pub struct FirstPersonPlayerPlugin;

impl Plugin for FirstPersonPlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            TnuaControllerPlugin::<PlayerControlScheme>::new(FixedUpdate),
            TnuaAvian3dPlugin::new(FixedUpdate),
        ))
        .init_resource::<LookCaptureState>()
        .init_resource::<GameSettings>()
        .add_systems(Startup, spawn_first_person_player)
        // Ahead of everything that reads clicks: the one that takes the pointer back is spent on it.
        .add_systems(PreUpdate, manage_cursor_capture.after(bevy::input::InputSystems))
        .add_systems(
            Update,
            (
                update_player_controls.in_set(TnuaUserControlsSystems),
                update_interaction_raycast.in_set(InWorld),
            ),
        )
        // Run AFTER avian3d PhysicsSystems::Writeback and BEFORE Transform propagation
        // so camera yaw/pitch/seat NEVER fight physics body writeback!
        .add_systems(
            PostUpdate,
            update_mouse_look_and_cab_cam
                .after(PhysicsSystems::Writeback)
                .after(super::suspension_physics::sync_sim_state_from_dynamic_body)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// How fast a walker can change speed with oil under foot, m/s²: 0.6 of a g.
const OIL_WALK_ACCELERATION: f32 = super::fluids::OIL_GRIP * 9.81;

/// How high the middle of the body floats over the floor, standing and crouched, and the length
/// between the caps of its capsule. Both leave the same 0.235 m under it, so a sill is stepped over
/// either way.
pub const STAND_FLOAT_M: f32 = 0.96;
pub const CROUCH_FLOAT_M: f32 = 0.715;
const STAND_LENGTH_M: f32 = 0.85;
const CROUCH_LENGTH_M: f32 = 0.36;
const BODY_RADIUS_M: f32 = 0.30;
/// How far over the floor the eye is when crouched, and over the middle of the body when standing.
const CROUCH_EYE_M: f32 = 1.04;
pub(crate) const STAND_EYE_M: f32 = 0.68;
/// How fast a stick pushed all the way turns the head, rad/s.
const STICK_YAW_RAD_S: f32 = 2.6;
const STICK_PITCH_RAD_S: f32 = 1.8;

pub fn player_walk_config() -> PlayerControlSchemeConfig {
    PlayerControlSchemeConfig {
        basis: TnuaBuiltinWalkConfig {
            speed: 4.3,
            float_height: STAND_FLOAT_M,
            ..default()
        },
        jump: TnuaBuiltinJumpConfig {
            height: 0.85,
            ..default()
        },
    }
}

/// Physics body of the walking player: a floating capsule driven by Tnua.
pub fn player_body(config: Handle<PlayerControlSchemeConfig>, spawn_pos: Vec3) -> impl Bundle {
    (
        // Keep physics body rotation strictly IDENTITY so Avian3d Writeback NEVER snaps camera yaw back!
        Transform::from_translation(spawn_pos),
        Visibility::Visible,
        RigidBody::Dynamic,
        GravityScale(1.0),
        LockedAxes::ROTATION_LOCKED,
        Collider::capsule(BODY_RADIUS_M, STAND_LENGTH_M),
        // Collide ONLY with World & Vehicle so items/tools/wrenches can NEVER launch or trip the player!
        CollisionLayers::new(
            SimLayer::Player,
            [SimLayer::World, SimLayer::Vehicle, SimLayer::Doorway, SimLayer::CargoBay],
        ),
        TnuaAvian3dSensorShape(Collider::cylinder(0.26, 0.0)),
        TnuaController::<PlayerControlScheme>::default(),
        TnuaConfig::<PlayerControlScheme>(config),
    )
}

fn spawn_first_person_player(
    mut commands: Commands,
    mut configs: ResMut<Assets<PlayerControlSchemeConfig>>,
) {
    let config = configs.add(player_walk_config());

    // Spawn facing the front-left 3/4 of the UAZ-452 Bukhanka inside the garage bay.
    let spawn_pos = Vec3::new(-2.85, 1.05, 3.15);
    let target = Vec3::new(0.0, 1.10, 0.0);
    let dir = (target - spawn_pos).normalize();
    let yaw = (-dir.x).atan2(-dir.z);
    let pitch = dir.y.asin();

    commands
        .spawn((
            Name::new("FirstPersonPlayer"),
            FirstPersonPlayer {
                yaw,
                pitch,
                crouching: false,
                bob_phase: 0.0,
            },
            player_body(config, spawn_pos),
        ))
        .with_children(|parent| {
            // Camera driven by bevy_atmos (`AtmosCamera`) + SSAO + TAA + VolumetricFog + Bloom + AgX.
            parent.spawn((
                Name::new("PlayerCamera3d"),
                PlayerCamera,
                AtmosCamera,
                Camera3d::default(),
                Projection::Perspective(PerspectiveProjection {
                    fov: 72.0_f32.to_radians(),
                    near: 0.03,
                    ..default()
                }),
                Hdr,
                Msaa::Off,
                ContactShadows::default(),
                ScreenSpaceTransmission::default(),
                ScreenSpaceAmbientOcclusion::default(),
                TemporalAntiAliasing::default(),
                super::atmos_weather::camera_volumetrics(),
                Bloom {
                    intensity: 0.14,
                    ..Bloom::NATURAL
                },
                Tonemapping::AgX,
                Transform::from_xyz(0.0, 0.68, 0.0)
                    .with_rotation(Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)),
            ));
        });
}

fn manage_cursor_capture(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut focus_ev: MessageReader<WindowFocused>,
    mut capture: ResMut<LookCaptureState>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
) {
    // Release pointer gracefully on focus loss so window manager never traps cursor.
    for ev in focus_ev.read() {
        if !ev.focused {
            capture.captured = false;
        }
    }

    // Tab and Esc are the overlay's: `state.rs`.
    if mouse.just_pressed(MouseButton::Left)
        && !capture.captured
        && !capture.menu_open
        && !bevy_atmos::editor::open()
    {
        capture.captured = true;
        mouse.clear_just_pressed(MouseButton::Left);
    }

    let want_capture = capture.captured && !capture.menu_open && !bevy_atmos::editor::open();
    let want_grab = if want_capture {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    let want_visible = !want_capture;
    // CRITICAL (Wayland): Only write CursorOptions when the value actually CHANGES!
    // Writing it unconditionally every frame triggers winit set_cursor_grab() 60-144x/sec and breaks pointer lock.
    if cursor.grab_mode != want_grab {
        cursor.grab_mode = want_grab;
    }
    if cursor.visible != want_visible {
        cursor.visible = want_visible;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn update_mouse_look_and_cab_cam(
    time: Res<Time>,
    actions: Actions,
    mouse: Res<ButtonInput<MouseButton>>,
    capture: Res<LookCaptureState>,
    motion: Res<AccumulatedMouseMotion>,
    mut cursor_moved: MessageReader<CursorMoved>,
    mut prev_cursor_pos: Local<Option<Vec2>>,
    sim: Res<EngineSimState>,
    hands: Res<HandsState>,
    mut player_q: Query<
        (
            Entity,
            &mut FirstPersonPlayer,
            &mut Transform,
            &mut Position,
            &mut LinearVelocity,
            Option<&mut GravityScale>,
            &mut BodyMemory,
        ),
        Without<PlayerCamera>,
    >,
    mut cam_q: Query<(&mut Transform, &mut Projection), With<PlayerCamera>>,
    mut commands: Commands,
    mut logged_ready: Local<bool>,
    settings: Res<GameSettings>,
) {
    let Ok((pe, mut player, mut body_tf, mut phys_pos, mut vel, mut grav_opt, mut memory)) = player_q.single_mut()
    else {
        return;
    };
    let Ok((mut cam_tf, mut proj)) = cam_q.single_mut() else {
        return;
    };
    if !*logged_ready {
        *logged_ready = true;
        info!("Camera look controller bound cleanly (yaw={:.2}, pitch={:.2}, captured={})", player.yaw, player.pitch, capture.captured);
    }
    let dt = time.delta_secs().min(0.05);

    // Gather cursor-moved delta as a Wayland fallback whenever raw MouseMotion is suppressed!
    let mut cursor_delta = Vec2::ZERO;
    for ev in cursor_moved.read() {
        if let Some(prev) = *prev_cursor_pos {
            cursor_delta += ev.position - prev;
        }
        *prev_cursor_pos = Some(ev.position);
    }

    // Sitting in the cab: the player body becomes kinematic AND its collider is switched off.
    // A capsule parked inside the cab otherwise shoves the van's hollow shell (kinematic bodies
    // have infinite mass), which is what tipped the Bukhanka onto one side and shook it.
    if sim.driving_mode && !memory.was_driving {
        commands
            .entity(pe)
            .insert((RigidBody::Kinematic, ColliderDisabled));
    } else if !sim.driving_mode && memory.was_driving {
        commands.entity(pe).insert(RigidBody::Dynamic);
        commands.entity(pe).remove::<ColliderDisabled>();
    }

    // When entering the cab, immediately face straight forward out the windshield (+Z in Bevy = yaw PI)!
    if sim.driving_mode && !memory.was_driving {
        player.yaw = sim.veh_yaw + std::f32::consts::PI;
        player.pitch = -0.05;
        memory.prev_veh_yaw = sim.veh_yaw;
        if let Some(ref mut g) = grav_opt { g.0 = 0.0; }
        vel.0 = Vec3::ZERO;
    } else if sim.driving_mode {
        let dyaw = sim.veh_yaw - memory.prev_veh_yaw;
        player.yaw += dyaw;
        memory.prev_veh_yaw = sim.veh_yaw;
        if let Some(ref mut g) = grav_opt { g.0 = 0.0; }
        vel.0 = Vec3::ZERO;
    } else if memory.was_driving {
        // Restore physics gravity & place player gently beside the left driver door (+X) upon exiting!
        if let Some(ref mut g) = grav_opt { g.0 = 1.0; }
        vel.0 = Vec3::ZERO;
        let veh_rot = Quat::from_rotation_y(sim.veh_yaw);
        let exit_w = sim.veh_pos + veh_rot * Vec3::new(1.75, 1.05, 1.15);
        body_tf.translation = exit_w;
        phys_pos.0 = exit_w;
    }
    memory.was_driving = sim.driving_mode;

    // Look delta: raw AccumulatedMouseMotion first, Wayland CursorMoved delta fallback (while captured OR dragging RMB),
    // plus Arrow keys fallback when on foot!
    let zoomed = actions.pressed(if sim.driving_mode { Action::CabZoom } else { Action::Zoom });
    if !capture.menu_open && !bevy_atmos::editor::open() {
        let mut look_delta = Vec2::ZERO;
        if capture.captured {
            if motion.delta != Vec2::ZERO {
                look_delta = motion.delta;
            } else if cursor_delta.length_squared() > 0.0 && cursor_delta.length() < 180.0 {
                look_delta = cursor_delta;
            }
        } else if mouse.pressed(MouseButton::Right) && cursor_delta.length() < 180.0 {
            look_delta = cursor_delta;
        }
        if look_delta != Vec2::ZERO {
            let load = if sim.driving_mode { 1.0 } else { look_factor(hands.held_kg, hands.dragging.is_some()) };
            let sens = load * settings.mouse_sensitivity * if zoomed { 0.0014 } else { 0.0024 };
            let up = if settings.invert_y { -look_delta.y } else { look_delta.y };
            player.yaw -= look_delta.x * sens;
            player.pitch = (player.pitch - up * sens).clamp(-1.42, 1.42);
        }
        // A stick turns at a rate, slowly near its middle and slower still looking closely.
        let stick = actions.right_stick();
        if stick != Vec2::ZERO {
            let load = if sim.driving_mode { 1.0 } else { look_factor(hands.held_kg, hands.dragging.is_some()) };
            let by = stick * stick.length() * load * settings.mouse_sensitivity * if zoomed { 0.45 } else { 1.0 } * dt;
            let up = if settings.invert_y { -by.y } else { by.y };
            player.yaw -= by.x * STICK_YAW_RAD_S;
            player.pitch = (player.pitch + up * STICK_PITCH_RAD_S).clamp(-1.42, 1.42);
        }
        // Smooth keyboard look fallback when on foot.
        if !sim.driving_mode {
            let ks = 1.9 * dt * look_factor(hands.held_kg, hands.dragging.is_some());
            if actions.pressed(Action::LookLeft) {
                player.yaw += ks;
            }
            if actions.pressed(Action::LookRight) {
                player.yaw -= ks;
            }
            if actions.pressed(Action::LookUp) {
                player.pitch = (player.pitch + ks * 0.75).clamp(-1.42, 1.42);
            }
            if actions.pressed(Action::LookDown) {
                player.pitch = (player.pitch - ks * 0.75).clamp(-1.42, 1.42);
            }
        }
    }

    // Smooth Right-Click FOV zoom for inspecting tiny bolts & oil dipstick!
    let base_fov = capture.base_fov_deg.clamp(FOV_RANGE.0, FOV_RANGE.1);
    let want_fov = if capture.captured && zoomed {
        38.0_f32.to_radians()
    } else if sim.driving_mode {
        (base_fov + 4.0).min(104.0).to_radians()
    } else {
        base_fov.to_radians()
    };
    if let Projection::Perspective(ref mut p) = *proj {
        // Under a menu the clock may be stopped, and the slider is to be seen working.
        let ease = if capture.menu_open { 1.0 } else { (dt * 12.0).min(1.0) };
        p.fov = p.fov.lerp(want_fov, ease);
    }

    // Apply yaw & pitch directly on PlayerCamera — NEVER mutate RigidBody body_tf.rotation!
    body_tf.rotation = Quat::IDENTITY;
    let cam_rot = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0);

    if sim.driving_mode {
        let veh_rot = Quat::from_rotation_y(sim.veh_yaw)
            * Quat::from_euler(EulerRot::XYZ, sim.veh_pitch, 0.0, sim.veh_roll);
        let seat_world = sim.veh_pos
            + veh_rot * (sim.driver_cam_pos + Vec3::new(sim.cam_g_sway.x, -0.68, sim.cam_g_sway.y));
        body_tf.translation = seat_world;
        phys_pos.0 = seat_world;
        cam_tf.rotation = cam_rot;
        // Over the seat as the van leans, not over the world.
        cam_tf.translation = veh_rot * Vec3::new(0.0, STAND_EYE_M, 0.0);
        return;
    }

    // On-foot head-bob proportional to walk speed + smooth crouch eye height.
    let horiz_speed = Vec2::new(vel.0.x, vel.0.z).length();
    if horiz_speed > 0.25 {
        player.bob_phase += dt * (4.5 + horiz_speed * 2.1);
    }
    let bob_y = if horiz_speed > 0.25 {
        player.bob_phase.sin() * 0.032
    } else {
        0.0
    };
    let bob_x = if horiz_speed > 0.25 {
        (player.bob_phase * 0.5).cos() * 0.014
    } else {
        0.0
    };

    cam_tf.rotation = cam_rot;

    let veh_rot_inv = Quat::from_rotation_y(-sim.veh_yaw);
    let p_local = veh_rot_inv * (phys_pos.0 - sim.veh_pos);
    let max_eye = if super::body_layout::inside_van(p_local) {
        (sim.veh_pos.y + 1.92 - phys_pos.0.y).clamp(0.02, STAND_EYE_M)
    } else {
        STAND_EYE_M
    };
    let eye = if player.crouching { CROUCH_EYE_M - CROUCH_FLOAT_M } else { STAND_EYE_M };
    let target_eye = eye.min(max_eye) + bob_y;
    cam_tf.translation.y = cam_tf.translation.y.lerp(target_eye, (dt * 11.0).min(1.0));
    cam_tf.translation.x = cam_tf.translation.x.lerp(bob_x, (dt * 10.0).min(1.0));
    // Seated, the eye leans with the van; on foot it is over the body again.
    cam_tf.translation.z = 0.0;
}

#[allow(clippy::too_many_arguments)]
/// Puts the player where a save had them: standing, crouched or seated. What getting in or out of
/// the cab does to the body is done here, and `BodyMemory` says so, so that it is not done again.
pub(crate) fn put_player(world: &mut World, saved: &PlayerDto, veh_yaw: f32) {
    let Ok(me) = world.query_filtered::<Entity, With<FirstPersonPlayer>>().single(world) else { return };
    let PlayerDto { pos, yaw, pitch, in_cab, crouching } = *saved;
    let at = Vec3::from_array(pos);
    let mut body = world.entity_mut(me);
    if let Some(mut player) = body.get_mut::<FirstPersonPlayer>() {
        (player.yaw, player.pitch, player.crouching) = (yaw, pitch, crouching);
    }
    body.insert((
        BodyMemory { was_driving: in_cab, prev_veh_yaw: veh_yaw, short: crouching },
        Transform::from_translation(at),
        Position(at),
        LinearVelocity::ZERO,
        Collider::capsule(BODY_RADIUS_M, if crouching { CROUCH_LENGTH_M } else { STAND_LENGTH_M }),
        GravityScale(if in_cab { 0.0 } else { 1.0 }),
        if in_cab { RigidBody::Kinematic } else { RigidBody::Dynamic },
    ));
    // A solid capsule left in the cab would shove the van over.
    if in_cab {
        body.insert(ColliderDisabled);
    } else {
        body.remove::<ColliderDisabled>();
    }
    let eye = if crouching { CROUCH_EYE_M - CROUCH_FLOAT_M } else { STAND_EYE_M };
    let mut cameras = world.query_filtered::<&mut Transform, With<PlayerCamera>>();
    for mut camera in cameras.iter_mut(world) {
        camera.translation = Vec3::new(0.0, eye, 0.0);
    }
}

pub(crate) fn update_player_controls(
    mut commands: Commands,
    spatial: SpatialQuery,
    sensors: Query<(), With<Sensor>>,
    doorways: Query<&DoorwayCollider>,
    actions: Actions,
    capture: Res<LookCaptureState>,
    hands: Res<HandsState>,
    sim: Res<EngineSimState>,
    mut query: Query<(
        Entity,
        &mut FirstPersonPlayer,
        &mut TnuaController<PlayerControlScheme>,
        &Transform,
        &TnuaConfig<PlayerControlScheme>,
        &mut BodyMemory,
    )>,
    slicks_q: Query<(&SpillDecal, &Transform)>,
    configs: Option<ResMut<Assets<PlayerControlSchemeConfig>>>,
) {
    let Ok((me, mut player, mut controller, body, config, mut memory)) = query.single_mut() else {
        return;
    };
    let walking = !(sim.driving_mode || capture.menu_open || bevy_atmos::editor::open());
    if walking {
        let key = actions.pressed(Action::Crouch);
        // How far below the middle of the body the floor is.
        let filter = SpatialQueryFilter::from_mask(super::detach::SOLID_LAYERS).with_excluded_entities([me]);
        let solid = |e: Entity| super::detach::stops_items(e, &sensors, &doorways);
        let floor = spatial
            .cast_ray_predicate(body.translation, Dir3::NEG_Y, 1.2, true, &filter, &solid)
            .map(|hit| hit.distance);
        // Getting up needs the room to stand in.
        let mut blocked = false;
        if memory.short && !key {
            let up = STAND_FLOAT_M - floor.unwrap_or(CROUCH_FLOAT_M);
            let standing = Collider::capsule(BODY_RADIUS_M - 0.01, STAND_LENGTH_M);
            spatial.shape_intersections_callback(
                &standing,
                body.translation + Vec3::Y * up,
                Quat::IDENTITY,
                &filter,
                |e| {
                    blocked |= solid(e);
                    !blocked
                },
            );
        }
        player.crouching = key || blocked;
        if player.crouching != memory.short {
            // The long capsule goes back once the legs have lifted the body clear of the floor.
            let clear = floor.is_none_or(|d| d >= BODY_RADIUS_M + STAND_LENGTH_M * 0.5 + 0.01);
            if player.crouching || clear {
                let length = if player.crouching { CROUCH_LENGTH_M } else { STAND_LENGTH_M };
                commands.entity(me).insert(Collider::capsule(BODY_RADIUS_M, length));
                memory.short = player.crouching;
            }
        }
    }
    if let Some(mut configs) = configs {
        let float = if player.crouching { CROUCH_FLOAT_M } else { STAND_FLOAT_M };
        // On oil boots get away and stop no harder than the grip allows.
        let feet = body.translation - Vec3::Y * float;
        let slippery = super::fluids::oil_at(feet, &slicks_q);
        let want = if slippery { OIL_WALK_ACCELERATION } else { player_walk_config().basis.acceleration };
        if configs.get(&config.0).is_some_and(|c| c.basis.acceleration != want || c.basis.float_height != float)
            && let Some(mut c) = configs.get_mut(&config.0)
        {
            c.basis.acceleration = want;
            c.basis.float_height = float;
        }
    }
    controller.initiate_action_feeding();
    if !walking {
        controller.basis = TnuaBuiltinWalk {
            desired_motion: Vec3::ZERO,
            desired_forward: None,
        };
        return;
    }

    let mut local_move = Vec3::ZERO;
    if actions.pressed(Action::Forward) {
        local_move.z -= 1.0;
    }
    if actions.pressed(Action::Back) {
        local_move.z += 1.0;
    }
    if actions.pressed(Action::Left) {
        local_move.x -= 1.0;
    }
    if actions.pressed(Action::Right) {
        local_move.x += 1.0;
    }
    let stick = actions.left_stick();
    local_move += Vec3::new(stick.x, 0.0, -stick.y);

    let dragging = hands.dragging.is_some();
    let speed_mul = move_factor(
        hands.held_kg,
        hands.carried_weight_kg,
        dragging,
        actions.pressed(Action::Run),
        player.crouching,
    );

    let rot = Quat::from_rotation_y(player.yaw);
    // A stick pushed part of the way walks at part of the speed.
    let way = rot * local_move;
    let way = if stick == Vec2::ZERO { way.normalize_or_zero() } else { way.clamp_length_max(1.0) };
    let desired_motion = way * speed_mul;

    controller.basis = TnuaBuiltinWalk {
        desired_motion,
        desired_forward: None,
    };

    if actions.pressed(Action::Jump) && !player.crouching && can_jump(hands.held_kg, dragging) {
        controller.action(PlayerControlScheme::Jump(Default::default()));
    }
}

#[derive(SystemParam)]
struct RaycastWorldQueries<'w, 's> {
    parts_q: Query<'w, 's, (&'static DetachablePart, Option<&'static PartCondition>)>,
    tires_q: Query<'w, 's, &'static super::tire_physics::TireState>,
    bolts_q: Query<'w, 's, &'static BoltSocket>,
    conns_q: Query<'w, 's, &'static WiringConnector>,
    plugs_q: Query<'w, 's, &'static CablePlug>,
    displays_q: Query<'w, 's, &'static ShopDisplay>,
    names_q: Query<'w, 's, &'static Name>,
    conds_q: Query<'w, 's, &'static PartCondition>,
    harness: Res<'w, Harness>,
    held_cable: Res<'w, HeldCable>,
    items_q: Query<'w, 's, (&'static PhysicalItem, Option<&'static FluidContainer>, Option<&'static StorageContainer>)>,
    hinges_q: Query<'w, 's, &'static HingePart>,
    ctrls_q: Query<'w, 's, &'static CabControl>,
    asm_q: Query<'w, 's, &'static PartAssemblySocket>,
    gates_q: Query<'w, 's, &'static GarageGate>,
    switch_q: Query<'w, 's, &'static GarageLightSwitch>,
    hoist_q: Query<'w, 's, (), With<super::body_lift::BodyHoistButton>>,
    lift: Option<Res<'w, super::body_lift::BodyLift>>,
    hooks_q: Query<'w, 's, &'static WorkLampHook>,
    fpts_q: Query<'w, 's, &'static FluidServicePoint>,
    spills_q: Query<'w, 's, &'static SpillDecal>,
    door_handles_q: Query<'w, 's, &'static super::socket_behaviour::DoorHandleTarget>,
    children_q: Query<'w, 's, &'static Children>,
    sensors_q: Query<'w, 's, (), With<Sensor>>,
    gtf_q: Query<'w, 's, &'static GlobalTransform>,
    tf_q: Query<'w, 's, &'static Transform>,
    shapes_q: Query<'w, 's, &'static Collider>,
    root_marker_q: Query<'w, 's, (), With<super::assets::BukhankaRoot>>,
    registry: Res<'w, BukhankaRegistry>,
    lids_q: Query<'w, 's, &'static LidPick>,
    loose_q: Query<'w, 's, &'static LooseFastener>,
    bodies_q: Query<'w, 's, &'static RigidBody>,
}

/// Opaque installed body/mechanical panels that hide everything mounted BEHIND them from the crosshair ray.
fn is_opaque_panel(name: &str) -> bool {
    name.contains("Part_Body_Door_")
        || name.contains("Part_Body_CargoDoor")
        || name.contains("Part_Body_RearDoor")
        || name.contains("Part_Body_Bumper")
        || name.contains("Part_Body_FrontGrille")
        || name.contains("Part_Body_EngineDoghouse")
        || name.contains("Part_Body_GloveboxLid")
        || name.contains("Part_Drive_Gearbox_TopCover")
        || name.contains("Part_UMZ417_AirFilter_Lid")
}

#[allow(clippy::too_many_arguments)]
fn update_interaction_raycast(
    spatial_query: SpatialQuery,
    cam_q: Query<&GlobalTransform, With<PlayerCamera>>,
    player_q: Query<Entity, With<FirstPersonPlayer>>,
    parents_q: Query<&ChildOf>,
    rq: RaycastWorldQueries,
    fluids: Res<VehicleFluids>,
    sim: Res<EngineSimState>,
    hands: Res<HandsState>,
    jack_preview: Res<super::socket_behaviour::JackPreviewState>,
    jack: Res<super::inventory::JackState>,
    socket_hint: Res<super::socket_behaviour::SocketHudHint>,
    mut target: ResMut<InteractionTarget>,
) {
    let Ok(cam_gtf) = cam_q.single() else {
        return;
    };
    // While holding any Jack (2T, 5T, or Trolley) and aiming at the floor/axle, show GREEN/RED placement prompt!
    if jack_preview.active && !sim.driving_mode {
        *target = InteractionTarget {
            kind: InteractKind::JackPlacement,
            title: jack_preview.zone.into(),
            info: vec![jack_preview.reason.clone()],
            valid: jack_preview.valid,
            ..default()
        };
        return;
    }
    let origin = cam_gtf.translation();
    let dir = Dir3::new(cam_gtf.forward().as_vec3()).unwrap_or(Dir3::NEG_Z);
    let max_dist = if sim.driving_mode { 2.4 } else { 3.6 };

    let mut excluded = Vec::with_capacity(2);
    if let Ok(pe) = player_q.single() {
        excluded.push(pe);
    }
    if let Some(held) = hands.carried() {
        // Exclude the held part AND all its child collider/socket sensors so they never steal the crosshair ray!
        let mut stack = vec![held];
        stack.extend(hands.off_hand);
        while let Some(e) = stack.pop() {
            excluded.push(e);
            if let Ok(chs) = rq.children_q.get(e) {
                stack.extend(chs.iter());
            }
        }
    }
    // Doorway and cargo bay colliders are not things: the ray passes them.
    let walls = LayerMask::from([SimLayer::Doorway, SimLayer::CargoBay]);
    let filter = SpatialQueryFilter::from_mask(!walls).with_excluded_entities(excluded);

    // Collect plenty of hits with solid=true so close-up cameras inside a bolt sensor sphere
    // and dense engine-bay clusters NEVER silently drop bolts behind Col_* hulls!
    let mut all_hits = spatial_query.ray_hits(origin, dir, max_dist, 128, true, &filter);
    all_hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));

    // What goes into a socket: its own part, or a service part or tyre of its sort.
    let fits = |held: Entity, a: &PartAssemblySocket| {
        held == a.part_entity || rq.names_q.get(held).is_ok_and(|n| fits_socket(n, &a.part_name))
    };
    let holding_part = hands
        .carried()
        .and_then(|e| rq.items_q.get(e).ok())
        .is_some_and(|(p, _, _)| p.kind == WorkshopKind::VehiclePart);
    // Re-install sockets are ONLY interactable (and visible) while a part is actually in the hands,
    // and to a thing off the shelf only those that take it.
    all_hits.retain(|h| {
        rq.asm_q.get(h.entity).map_or(true, |a| holding_part || hands.carried().is_some_and(|held| fits(held, a)))
    });
    // The part a hit belongs to. A `Col_*` proxy is a node with a primitive child, both of them
    // sensors, so the part can be two levels up.
    let part_of = |mut e: Entity| -> Option<Entity> {
        for _ in 0..4 {
            if rq.parts_q.get(e).is_ok() {
                return Some(e);
            }
            e = parents_q.get(e).ok()?.parent();
        }
        None
    };
    // The held part's own socket wins over the others its sphere overlaps: the gears sit 4 cm
    // apart under the larger socket of the top cover.
    let own_socket = |e: Entity| rq.asm_q.get(e).is_ok_and(|a| hands.carried().is_some_and(|h| fits(h, a)));
    if all_hits.iter().any(|h| own_socket(h.entity)) {
        all_hits.retain(|h| own_socket(h.entity) || rq.asm_q.get(h.entity).is_err());
    }
    // Bare hands turn no bolt. Once every bolt of a part is slack, they give way to the part under
    // them, which can now be pulled: a drain plug or a wingnut could not be taken otherwise.
    if hands.main_hand.is_none() && !sim.driving_mode {
        let slack = |b: Entity| rq.bolts_q.get(b).is_ok_and(|b| b.tightness < 0.05);
        // Parts the ray meets by a volume of their own, not merely by one of their bolts.
        let under: Vec<Entity> = all_hits
            .iter()
            .filter(|h| rq.bolts_q.get(h.entity).is_err())
            .filter_map(|h| part_of(h.entity))
            .collect();
        all_hits.retain(|h| {
            let part = rq.bolts_q.get(h.entity).ok().and_then(|b| b.parent_part);
            part.filter(|p| under.contains(p))
                .and_then(|p| rq.parts_q.get(p).ok())
                .is_none_or(|(p, _)| !p.required_bolts.iter().all(|&b| slack(b)))
        });
    }
    // A lowered pane hangs inside its door: only what is still above its closed lower edge shows.
    all_hits.retain(|h| {
        let pane = part_of(h.entity).unwrap_or(h.entity);
        let Ok((part, _)) = rq.parts_q.get(pane) else {
            return true;
        };
        if !part.installed || !part.name.starts_with("Part_Door_Glass_") {
            return true;
        }
        let (Ok(tf), Ok(gtf), Ok(shape)) = (rq.tf_q.get(pane), rq.gtf_q.get(pane), rq.shapes_q.get(h.entity)) else {
            return true;
        };
        let moved = part.mount_local_tf.rotation.inverse() * (tf.translation - part.mount_local_tf.translation);
        let at = gtf.affine().inverse().transform_point3(origin + *dir * h.distance);
        at.y + moved.y >= shape.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0).min.y - 1e-3
    });

    let is_descendant_of = |mut c: Entity, anc: Entity| -> bool {
        for _ in 0..8 {
            if c == anc {
                return true;
            }
            match parents_q.get(c) {
                Ok(p) => c = p.parent(),
                Err(_) => return false,
            }
        }
        false
    };
    // The part that was hit decides, not a panel it hangs on: a mirror is not its door.
    let panel_root = |start: Entity| -> Option<Entity> {
        let mut c = start;
        for _ in 0..4 {
            if let Ok((p, _)) = rq.parts_q.get(c) {
                return (p.installed && is_opaque_panel(&p.name)).then_some(c);
            }
            match parents_q.get(c) {
                Ok(pp) => c = pp.parent(),
                Err(_) => break,
            }
        }
        None
    };

    // Taken off the van. Such a door is an item: it has no working hinge or handle.
    let is_loose = |e: Entity| rq.parts_q.get(e).is_ok_and(|(p, _)| !p.installed);
    // Bolt of a part that hangs on panel `p` (mirror, number plate), seen from behind: `p` is in the way.
    let behind_own_panel = |ent: Entity, p: Entity| {
        rq.bolts_q.get(ent).is_ok_and(|b| b.parent_part != Some(p))
            && rq.gtf_q.get(ent).is_ok_and(|g| g.up().dot(*dir) > 0.0)
    };

    let veh_inv = rq
        .registry
        .root
        .and_then(|r| rq.gtf_q.get(r).ok())
        .map(|g| g.compute_transform().compute_affine().inverse());
    let cam_local = veh_inv.map(|inv| inv.transform_point3(origin)).unwrap_or(Vec3::new(0.0, 1.5, 1.2));
    // The folding table hides what is behind it, and from the cargo bay so does the partition: the
    // cab seats and latches behind them take no click, not even the controls no panel can hide.
    if !sim.driving_mode {
        let table = all_hits.iter().find_map(|h| {
            let part = part_of(h.entity)?;
            let (p, _) = rq.parts_q.get(part).ok()?;
            (p.installed && p.name == "Part_Body_FoldingTable").then_some((part, h.distance))
        });
        all_hits.retain(|h| {
            table.is_none_or(|(table, d)| h.distance <= d || is_descendant_of(h.entity, table))
        });
    }
    let wall = veh_inv
        .filter(|_| !sim.driving_mode && !rq.lift.as_ref().is_some_and(|l| l.up()))
        .and_then(|inv| layout::partition_in_view(cam_local, inv.transform_vector3(*dir).normalize_or_zero()));
    all_hits.retain(|h| wall.is_none_or(|w| h.distance <= w));
    // An empty terminal is only there for a wire in the hand: otherwise what it sits on is meant.
    let holding_wire = rq.held_cable.held.is_some();
    // A terminal none of whose wires can be pulled is not in the way either: the other ends hang.
    let pullable_at = |terminal: &str| {
        rq.harness.ends_at(terminal).any(|e| rq.harness.at(e.cable, e.end.other()).is_some())
    };
    all_hits.retain(|h| holding_wire || rq.conns_q.get(h.entity).map_or(true, |c| pullable_at(&c.name)));
    // With the body on the hoist everything on the frame is in the open.
    let lifted = rq.lift.as_ref().is_some_and(|l| l.up());
    let doghouse_accessible = lifted || rq.registry.doghouse.is_none_or(|de| {
        let open = rq.hinges_q.get(de).is_ok_and(|h| h.progress > 0.35);
        let removed = rq.parts_q.get(de).is_ok_and(|(p, _)| !p.installed);
        open || removed
    });
    let door_open = |nm: &str| {
        rq.registry
            .parts_by_name
            .get(nm)
            .is_none_or(|e| rq.hinges_q.get(*e).is_ok_and(|h| h.progress > 0.25) || rq.parts_q.get(*e).is_ok_and(|(p, _)| !p.installed))
    };
    let in_pit_or_under = lifted || cam_local.y < 0.72;
    let outside_closed_sides = (cam_local.x > layout::OUTSIDE_X && !door_open("Part_Body_Door_FR"))
        || (cam_local.x < -layout::OUTSIDE_X && !door_open("Part_Body_Door_FL") && !door_open("Part_Body_CargoDoor_R"))
        || cam_local.z > layout::OUTSIDE_FRONT_Z
        || (cam_local.z < layout::OUTSIDE_REAR_Z && !door_open("Part_Body_RearDoor_L") && !door_open("Part_Body_RearDoor_R"));

    let can_reach_name = |nm: &str| -> bool {
        if sim.driving_mode || in_pit_or_under {
            return true;
        }
        // Engine-bay wiring & internal engine parts strictly require opening/removing the doghouse (or working from the pit)!
        if nm.starts_with("Conn_Coil_")
            || nm.starts_with("Conn_Dist_")
            || nm.starts_with("Conn_SparkPlug_")
            || nm == "Conn_Alternator"
            || nm == "Conn_Starter"
            || (nm.starts_with("Part_UMZ417_")
                && !nm.contains("Radiator")
                && !nm.contains("HeadlightBulb")
                && !nm.contains("DrainPlug"))
        {
            return doghouse_accessible;
        }
        // Cab battery, fuse box & relays strictly require being inside the cab (or through an open door)!
        if nm.starts_with("Conn_Battery_")
            || nm == "Conn_FuseBox"
            || nm == "Part_Elec_Battery_12V"
            || nm == "Part_Elec_FuseBox"
            || nm == "Part_Elec_VoltageRegulator"
            || nm == "Part_Elec_StarterRelay"
        {
            return !outside_closed_sides;
        }
        // Rear taillights & fuel senders cannot be grabbed from the front cab seats!
        if (nm.starts_with("Conn_Taillight_") || nm.starts_with("Conn_FuelSender_"))
            && cam_local.z > 0.75
            && cam_local.y > 0.78
        {
            return false;
        }
        true
    };

    // Walk hits front-to-back. Solid world geometry, installed opaque panels AND physical shell checks
    // hide everything behind them so wiring, bolts & parts can NEVER be grabbed through closed textures!
    // Among all unoccluded BoltSockets along the ray, pick the one closest to the crosshair CENTER ray
    // (not the first overlapping outer sphere surface) so bolts on OilFilterHousing / OilPan are crisp!
    let held_kind = hands
        .main_hand
        .and_then(|e| rq.items_q.get(e).ok().map(|(p, _, _)| p.kind));
    let occlude = !sim.driving_mode;
    // The element lies wholly inside the pick volume of its housing: with the lid off it is the
    // element that is meant, not the housing around it or the bolts under it.
    let open_housing = rq
        .registry
        .parts_by_name
        .get("Part_UMZ417_AirFilter_Lid")
        .is_some_and(|&lid| rq.parts_q.get(lid).is_ok_and(|(p, _)| !p.installed));
    let mut solid_blocked = false;
    let mut panels: Vec<Entity> = Vec::new();
    let mut first_hard_prio: Option<(Entity, f32)> = None;
    let mut first_soft_prio: Option<(Entity, f32)> = None;
    let mut best_bolt: Option<(Entity, f32, f32, f32)> = None; // (ent, score, perp_dist, ray_t)
    // Terminals crowd together: of those under the crosshair, the one nearest its middle.
    let mut best_wire: Option<(Entity, f32)> = None; // (ent, perp_dist)
    let holds = |collider: Entity, point: Vec3| {
        rq.shapes_q.get(collider).ok().zip(rq.gtf_q.get(collider).ok()).is_some_and(|(shape, at)| {
            let at = at.compute_transform();
            shape.contains_point(at.translation, at.rotation, point)
        })
    };
    // A part met nearer along the ray is in the way, unless it is a housing around this one.
    let part_in_front = |hit: Entity, part: Entity| {
        let Some((shape, at)) = rq.shapes_q.get(hit).ok().zip(rq.gtf_q.get(hit).ok()) else {
            return false;
        };
        let at = at.compute_transform();
        let centre = shape.aabb(at.translation, at.rotation, 0.0).center();
        all_hits.iter().take_while(|e| e.entity != hit).any(|e| {
            rq.root_marker_q.get(e.entity).is_err()
                && rq.bolts_q.get(e.entity).is_err()
                && part_of(e.entity).is_some_and(|p| p != part)
                && !holds(e.entity, centre)
        })
    };
    for h in &all_hits {
        if occlude && solid_blocked {
            break;
        }
        let mut c = h.entity;
        let mut kind_prio: Option<(Entity, u8, bool)> = None; // (ent, 0=hard/1=soft/2=bolt, occludable)
        for _ in 0..3 {
            if rq.ctrls_q.get(c).is_ok()
                || rq.door_handles_q.get(c).is_ok_and(|dh| !is_loose(dh.door_entity))
                || rq.asm_q.get(c).is_ok()
            {
                kind_prio = Some((c, 0, false));
                break;
            }
            if !sim.driving_mode {
                if hands.main_hand.is_none()
                    && rq.parts_q.get(c).is_ok_and(|(p, _)| {
                        p.installed
                            && meant_by_a_bare_hand(
                                &p.name,
                                |n| {
                                    let part = rq.registry.parts_by_name.get(n)?;
                                    rq.parts_q.get(*part).ok().map(|(p, _)| p.installed)
                                },
                                |bolts| {
                                    rq.registry
                                        .sockets_by_name
                                        .iter()
                                        .filter(|(name, _)| name.contains(bolts))
                                        .all(|(_, &b)| rq.bolts_q.get(b).is_ok_and(|b| b.tightness < 0.05))
                                },
                            )
                    })
                    && !part_in_front(h.entity, c)
                {
                    kind_prio = Some((c, 0, true));
                    break;
                }
                if open_housing
                    && rq.parts_q.get(c).is_ok_and(|(p, _)| p.installed && p.name == "Part_UMZ417_AirFilter_Element")
                {
                    kind_prio = Some((c, 0, true));
                    break;
                }
                if rq.bolts_q.get(c).is_ok() {
                    kind_prio = Some((c, 2, true));
                    break;
                }
                if let Ok(conn) = rq.conns_q.get(c) {
                    if can_reach_name(&conn.name) {
                        kind_prio = Some((c, 1, true));
                    }
                    break;
                }
                if rq.plugs_q.contains(c) {
                    kind_prio = Some((c, 1, true));
                    break;
                }
                if rq.fpts_q.get(c).is_ok() {
                    kind_prio = Some((c, 1, true));
                    break;
                }
            }
            if !sim.driving_mode
                && rq.parts_q.get(c).is_ok_and(|(p, _)| p.name == "Part_Body_Seat_Driver")
            {
                kind_prio = Some((c, 0, false));
                break;
            }
            if let Ok(p) = parents_q.get(c) {
                c = p.parent();
            } else {
                break;
            }
        }
        if let Some((ent, tier, occludable)) = kind_prio {
            let blocked = occlude
                && (solid_blocked
                    || (occludable && panels.iter().any(|&p| !is_descendant_of(ent, p) || behind_own_panel(ent, p))));
            if !blocked {
                match tier {
                    0 => {
                        if first_hard_prio.is_none() {
                            first_hard_prio = Some((ent, h.distance));
                        }
                    }
                    1 => {
                        let wire = rq.conns_q.contains(ent) || rq.plugs_q.contains(ent);
                        if wire && let Ok(at) = rq.gtf_q.get(ent) {
                            let delta = at.translation() - origin;
                            let perp = (delta - *dir * delta.dot(*dir)).length();
                            if best_wire.is_none_or(|(_, best)| perp < best) {
                                best_wire = Some((ent, perp));
                            }
                        }
                        if first_soft_prio.is_none() {
                            first_soft_prio = Some((ent, h.distance));
                        }
                    }
                    _ => {
                        if let Ok(bolt) = rq.bolts_q.get(ent)
                            && let Ok(bgtf) = rq.gtf_q.get(ent)
                        {
                            let delta = bgtf.translation() - origin;
                            let ray_t = delta.dot(*dir);
                            if ray_t >= 0.02 {
                                let perp = (delta - *dir * ray_t).length();
                                let tool_matches = tool_fits(held_kind, bolt) == Fit::Yes;
                                let score = perp - if tool_matches { 0.007 } else { 0.0 };
                                if best_bolt.is_none_or(|(_, bs, _, _)| score < bs) {
                                    best_bolt = Some((ent, score, perp, ray_t));
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        if !occlude || h.distance <= 0.001 {
            continue;
        }
        if rq.sensors_q.get(h.entity).is_ok() {
            if let Some(p) = panel_root(h.entity) {
                panels.push(p);
            }
        } else if rq.root_marker_q.get(h.entity).is_err() {
            // Real solid collider (garage wall, floor, workbench, dropped item) — nothing behind it is reachable.
            solid_blocked = true;
        }
    }

    if let Some((first, d)) = first_soft_prio
        && let Some((wire, _)) = best_wire
        && (rq.conns_q.contains(first) || rq.plugs_q.contains(first))
    {
        first_soft_prio = Some((wire, d));
    }

    let prioritized = if let Some((hard_ent, hard_d)) = first_hard_prio {
        if let Some((b_ent, _, b_perp, b_t)) = best_bolt
            && b_t + 0.03 < hard_d
            && b_perp < 0.030
        {
            Some(b_ent)
        } else {
            Some(hard_ent)
        }
    } else if let Some((b_ent, _, b_perp, _)) = best_bolt
        && (first_soft_prio.is_none() || b_perp < 0.034)
    {
        Some(b_ent)
    } else {
        first_soft_prio.map(|(ent, _)| ent)
    };

    // The hollow chassis collider has no window openings and its nose box covers most of the windscreen.
    // A pane is picked through it, anything else behind it stays hidden.
    let is_chassis = |e: Entity| rq.root_marker_q.get(e).is_ok();
    let is_pane = |e: Entity| {
        part_of(e)
            .and_then(|part| rq.parts_q.get(part).ok())
            .is_some_and(|(p, _)| p.installed && super::inventory::is_sealed_glass(&p.name))
    };
    // The lamps sit inside the body's boxes too: whoever stands beyond that end of the van means
    // the lamp, or the empty place for it.
    let ahead = cam_local.z > layout::OUTSIDE_FRONT_Z;
    let astern = cam_local.z < layout::OUTSIDE_REAR_Z;
    let lamp_seen = |name: &str| {
        let front = ["Part_Body_Headlight_", "Part_UMZ417_HeadlightBulb_", "Part_Body_TurnSignal_"];
        (ahead && front.iter().any(|p| name.starts_with(p))) || (astern && name.starts_with("Part_Body_Taillight_"))
    };
    let is_lamp = |e: Entity| {
        rq.asm_q.get(e).is_ok_and(|a| lamp_seen(&a.part_name))
            || part_of(e)
                .and_then(|part| rq.parts_q.get(part).ok())
                .is_some_and(|(p, _)| p.installed && lamp_seen(&p.name))
    };
    // Its floor is one slab, laid over what hangs under it: from below or from the pit the running
    // gear, the drivetrain and the engine are meant.
    let from_below = !sim.driving_mode && in_pit_or_under;
    let hangs_under = |e: Entity| {
        use super::assets::VehicleModule::{EngineUmz417, FrameSuspension, TransmissionDrivetrain};
        from_below
            && part_of(e).and_then(|part| rq.parts_q.get(part).ok()).is_some_and(|(p, _)| {
                p.installed && matches!(p.module, FrameSuspension | EngineUmz417 | TransmissionDrivetrain)
            })
    };
    let first_hit = all_hits.first().map(|first| {
        all_hits
            .iter()
            .map(|h| h.entity)
            .find(|&e| !is_chassis(e))
            .filter(|&e| is_pane(e) || is_lamp(e) || hangs_under(e))
            .unwrap_or(first.entity)
    });

    // The frame runs across the engine, and the block's proxy is one box round all that is
    // bolted to it: with the engine bay open or from below, what is behind them is meant.
    let mounted_name = |e: Entity| {
        part_of(e)
            .and_then(|part| rq.parts_q.get(part).ok())
            .filter(|(p, _)| p.installed)
            .map(|(p, _)| p.name.as_str())
    };
    // From under the van the boxes of the axles, the leaf springs and the tail pipe, and the
    // frame itself, cover the shocks: a shock further along the ray is meant.
    let first_hit = first_hit.map(|first| {
        let covers = mounted_name(first).is_some_and(|n| {
            matches!(n, "Part_Frame_Ladder" | "Part_Drive_Tailpipe" | "Part_Drive_Muffler")
                || n.starts_with("Part_Axle_")
                || n.starts_with("Part_Susp_LeafSpring_")
        });
        if sim.driving_mode || !in_pit_or_under || !covers {
            return first;
        }
        all_hits
            .iter()
            .map(|h| h.entity)
            .find(|&e| mounted_name(e).is_some_and(|n| n.starts_with("Part_Susp_Shock_")))
            .unwrap_or(first)
    });
    let engine_in_reach = !sim.driving_mode && (in_pit_or_under || (doghouse_accessible && !outside_closed_sides));
    let first_hit = first_hit.map(|first| {
        if !engine_in_reach || !matches!(mounted_name(first), Some("Part_Frame_Ladder" | ENGINE_BLOCK)) {
            return first;
        }
        let behind = |wanted: &dyn Fn(&str) -> bool| {
            all_hits.iter().map(|h| h.entity).find(|&e| mounted_name(e).is_some_and(wanted))
        };
        // A thing lying loose in the bay, or else an engine part, whichever the ray meets first.
        all_hits
            .iter()
            .map(|h| h.entity)
            .find(|&e| {
                rq.items_q.contains(e)
                    || mounted_name(e).is_some_and(|n| n.starts_with("Part_UMZ417_") && n != ENGINE_BLOCK)
            })
            .or_else(|| behind(&|n| n == ENGINE_BLOCK))
            .unwrap_or(first)
    });

    // A slick lies a hair over what is lying in it: without the rag in hand the thing is meant.
    let is_item = |e: Entity| rq.items_q.contains(e) || parents_q.iter_ancestors(e).any(|p| rq.items_q.contains(p));
    let first_hit = first_hit.map(|first| {
        if held_kind == Some(WorkshopKind::Rag) || !rq.spills_q.contains(first) {
            return first;
        }
        let near = all_hits.iter().find(|h| h.entity == first).map_or(0.0, |h| h.distance);
        all_hits
            .iter()
            .find(|h| h.distance <= near + 0.15 && is_item(h.entity))
            .map_or(first, |h| h.entity)
    });

    // A cab door's proxy spans its window. With the screwdriver in hand the pane behind it is meant.
    let pane_in_door = first_hit
        .filter(|_| !sim.driving_mode && held_kind == Some(WorkshopKind::Screwdriver))
        .and_then(|first| {
            let door = part_of(first)?;
            all_hits.iter().filter(|h| is_pane(h.entity)).find_map(|h| {
                let pane = part_of(h.entity)?;
                (parents_q.get(pane).is_ok_and(|p| p.parent() == door)).then_some(h.entity)
            })
        });

    let hit_entity = prioritized
        .or(pane_in_door)
        .or(first_hit)
        .or_else(|| {
            if sim.driving_mode {
                return None;
            }
            let sphere = Collider::sphere(0.05);
            spatial_query
                .cast_shape(
                    &sphere,
                    origin + dir * 0.12,
                    Quat::IDENTITY,
                    dir,
                    // Not past the partition: the cast starts 0.12 ahead with a radius of 0.05.
                    &ShapeCastConfig::from_max_distance(wall.map_or(3.5, |w| (w - 0.17).clamp(0.0, 3.5))),
                    &filter,
                )
                .map(|h| h.entity)
        });
    let Some(hit_ent) = hit_entity else {
        if target.entity.is_some() {
            *target = InteractionTarget::default();
        }
        return;
    };

    // A shut lid lies within its box's own shape: the crosshair takes the lid where it is as near.
    let box_at = all_hits
        .iter()
        .find(|h| h.entity == hit_ent && rq.items_q.get(hit_ent).is_ok_and(|(_, _, store)| store.is_some()))
        .map(|h| h.distance);
    let lid = box_at.and_then(|near| {
        all_hits.iter().find(|h| h.distance <= near + 0.03 && rq.lids_q.get(h.entity).is_ok_and(|l| l.0 == hit_ent))
    });
    let hit_ent = lid.map_or(hit_ent, |h| h.entity);

    let named = |id: &str| LocKey::HoverName.with(Arg::name(id));
    let kg = |kg: f32| LocKey::HoverMass.with(format!("{kg:.1}"));
    let mut cur = hit_ent;
    for _ in 0..4 {
        // A tyre and its rim are one wheel to the crosshair: the tyre's proxy covers the rim.
        if rq.parts_q.get(cur).is_ok_and(|(p, _)| p.installed && super::wheels::is_tyre(&p.name))
            && let Ok(rim) = parents_q.get(cur)
        {
            cur = rim.parent();
        }
        if let Ok((part, _)) = rq.parts_q.get(cur)
            && !sim.driving_mode
            && part.name == "Part_Body_Seat_Driver"
        {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::DriverSeat,
                title: LocKey::HoverDriverSeat.into(),
                actions: vec![LocKey::HoverActionEnterCab.into()],
                ..default()
            };
            return;
        }
        if let Ok(ctrl) = rq.ctrls_q.get(cur) {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::CabControl,
                title: ctrl.kind.key().into(),
                actions: vec![LocKey::HoverActionOperate.into(), LocKey::HoverActionReverse.into()],
                ..default()
            };
            return;
        }
        if let Ok(dh) = rq.door_handles_q.get(cur)
            && !is_loose(dh.door_entity)
        {
            let title = match dh.kind {
                HingeKind::DoorFL => LocKey::HoverHandlePassenger,
                HingeKind::DoorFR => LocKey::HoverHandleDriver,
                HingeKind::CargoDoorR => LocKey::HoverHandleCargo,
                HingeKind::RearDoorL => LocKey::HoverHandleRearLeft,
                HingeKind::RearDoorR => LocKey::HoverHandleRearRight,
                _ => LocKey::HoverHandleDoor,
            };
            let is_open = rq.hinges_q.get(dh.door_entity).is_ok_and(|h| h.is_open);
            let action = if is_open { LocKey::HoverActionLatchClose } else { LocKey::HoverActionPullOpen };
            *target = InteractionTarget {
                entity: Some(dh.door_entity),
                kind: InteractKind::DoorHandle,
                title: title.into(),
                actions: vec![action.into()],
                ..default()
            };
            return;
        }
        if let Ok(asm) = rq.asm_q.get(cur)
            && (holding_part || hands.carried().is_some_and(|held| fits(held, asm)))
        {
            let title = socket_hint
                .label
                .clone()
                .unwrap_or_else(|| LocKey::HoverSocket.with(Arg::name(asm.part_name.as_str())));
            let sub = socket_hint.sub.clone().unwrap_or_else(|| LocKey::HoverActionInstallHeld.into());
            // Amber waits for another part first, red is the wrong socket: neither takes what is held.
            let valid = !matches!(socket_hint.color_kind, SocketColorKind::Amber | SocketColorKind::Red);
            let (info, actions) = if valid { (Vec::new(), vec![sub]) } else { (vec![sub], Vec::new()) };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::AssemblySocket,
                title,
                info,
                actions,
                valid,
                ..default()
            };
            return;
        }
        if !sim.driving_mode
            && let Ok(bolt) = rq.bolts_q.get(cur)
        {
            let parent = bolt.parent_part.and_then(|pe| rq.parts_q.get(pe).ok()).map(|(p, _)| p.name.as_str());
            if !bolt.occupied {
                let title = match parent {
                    Some(name) => LocKey::HoverEmptySocketOf.with(bolt.size()).with(Arg::name(name)),
                    None => LocKey::HoverEmptySocket.with(bolt.size()),
                };
                // Bolts in the hands, and none of them of this size.
                let mut sizes = [hands.main_hand, hands.off_hand]
                    .into_iter()
                    .flatten()
                    .filter_map(|e| rq.loose_q.get(e).ok())
                    .map(|f| f.size)
                    .peekable();
                let valid = sizes.peek().is_none() || sizes.any(|size| size == bolt.size());
                *target = InteractionTarget {
                    entity: Some(cur),
                    kind: InteractKind::Bolt,
                    title,
                    actions: vec![LocKey::HoverActionFitBolt.with(bolt.size())],
                    tool: Some(bolt_tool(bolt)),
                    valid,
                    ..default()
                };
                return;
            }
            let title = match parent {
                Some(name) => LocKey::HoverBoltOf.with(Arg::name(name)),
                None => LocKey::HoverBolt.into(),
            };
            let pct = (bolt.tightness * 100.0).round() as u32;
            let (state, actions) = if pct == 0 {
                (Some(LocKey::HoverBoltLoose), vec![LocKey::HoverActionTighten, LocKey::HoverActionPullOut])
            } else if pct >= 100 {
                (Some(LocKey::HoverBoltTight), vec![LocKey::HoverActionLoosenTight])
            } else {
                (None, vec![LocKey::HoverActionTighten, LocKey::HoverActionLoosen])
            };
            let jack_too = bolt.is_wheel_lug.map(|_| LocKey::HoverNeedsJack);
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Bolt,
                title,
                info: state.into_iter().chain(jack_too).map(Msg::from).collect(),
                actions: actions.into_iter().map(Msg::from).collect(),
                tool: Some(bolt_tool(bolt)),
                ..default()
            };
            return;
        }
        if let Ok(fp) = rq.fpts_q.get(cur) {
            let oil_leak = fluids.oil_leak_rate_lps > 0.0;
            let fuel_leak = fluids.fuel_leak_rate_lps > 0.0;
            let fuel = |liters: f32| {
                LocKey::HoverFuelLevel.with(format!("{liters:.1}")).with(format!("{:.0}", fluids.fuel_tank_max))
            };
            let (title, level, action, leak) = match fp.kind {
                ServicePointKind::OilFiller => (LocKey::HoverOilFiller, None, LocKey::HoverActionPourOil, oil_leak),
                ServicePointKind::OilDipstick => (LocKey::HoverDipstick, None, LocKey::HoverActionDipstick, false),
                ServicePointKind::RadiatorCap => (
                    LocKey::HoverRadiatorCap,
                    Some(
                        LocKey::HoverCoolantLevel
                            .with(format!("{:.1}", fluids.coolant_liters))
                            .with(format!("{:.1}", fluids.coolant_max_liters)),
                    ),
                    LocKey::HoverActionPourCoolant,
                    fluids.coolant_leak_rate_lps > 0.0,
                ),
                ServicePointKind::FuelFillerLeft => (
                    LocKey::HoverFuelNeckLeft,
                    Some(fuel(fluids.fuel_left_liters)),
                    LocKey::HoverActionPourFuel,
                    fuel_leak,
                ),
                ServicePointKind::FuelFillerRight => (
                    LocKey::HoverFuelNeckRight,
                    Some(fuel(fluids.fuel_right_liters)),
                    LocKey::HoverActionPourFuel,
                    fuel_leak,
                ),
                ServicePointKind::WasteDrum => (LocKey::HoverWasteDrum, None, LocKey::HoverActionEmptyPan, false),
            };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::FluidPoint,
                title: title.into(),
                info: level.into_iter().collect(),
                actions: vec![action.into()],
                leak,
                ..default()
            };
            return;
        }
        if let Ok(spill) = rq.spills_q.get(cur) {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Spill,
                title: LocKey::HoverSpill.with(spill.kind.key()),
                actions: vec![LocKey::HoverActionWipe.into()],
                tool: Some(ToolReq::Rag),
                ..default()
            };
            return;
        }
        if rq.hoist_q.get(cur).is_ok()
            && let Some(lift) = rq.lift.as_deref()
        {
            let action = if lift.raised { LocKey::HoverActionLowerBody } else { LocKey::HoverActionRaiseBody };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::BodyHoist,
                title: LocKey::HoverBodyHoist.into(),
                info: vec![super::body_lift::hoist_hint(lift, rq.parts_q.iter().map(|(p, _)| p))],
                actions: vec![action.into()],
                ..default()
            };
            return;
        }
        if rq.switch_q.get(cur).is_ok() {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::LightSwitch,
                title: LocKey::HoverLightSwitch.into(),
                actions: vec![LocKey::HoverActionToggleLamps.into()],
                ..default()
            };
            return;
        }
        if let Ok(gate) = rq.gates_q.get(cur) {
            let action = if gate.is_open { LocKey::HoverActionClose } else { LocKey::HoverActionOpen };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Gate,
                title: LocKey::HoverGate.into(),
                actions: vec![action.into()],
                ..default()
            };
            return;
        }
        if let Ok(hook) = rq.hooks_q.get(cur) {
            let action =
                if hook.occupied.is_some() { LocKey::HoverActionLampDown } else { LocKey::HoverActionLampHang };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::LampHook,
                title: hook.label.into(),
                actions: vec![action.into()],
                ..default()
            };
            return;
        }
        if let Ok(hinge) = rq.hinges_q.get(cur)
            && !is_loose(cur)
        {
            let is_door = matches!(hinge.kind, HingeKind::DoorFL | HingeKind::DoorFR | HingeKind::CargoDoorR | HingeKind::RearDoorL | HingeKind::RearDoorR);
            let is_doghouse = hinge.kind == HingeKind::EngineDoghouse;
            let held_by: Vec<&BoltSocket> = rq
                .parts_q
                .get(cur)
                .map(|(p, _)| p.required_bolts.iter().filter_map(|&b| rq.bolts_q.get(b).ok()).collect())
                .unwrap_or_default();
            let total = rq.parts_q.get(cur).map_or(0, |(p, _)| p.required_bolts.len());
            let tight = held_by.iter().filter(|b| b.tightness >= 0.05).count();
            let all_bolts_loose = total > 0 && held_by.len() == total && tight == 0;
            let title = match hinge.kind {
                HingeKind::DoorFL => LocKey::HoverDoorPassenger,
                HingeKind::DoorFR => LocKey::HoverDoorDriver,
                HingeKind::CargoDoorR => LocKey::HoverDoorCargo,
                HingeKind::RearDoorL => LocKey::HoverDoorRearLeft,
                HingeKind::RearDoorR => LocKey::HoverDoorRearRight,
                HingeKind::EngineDoghouse => LocKey::HoverDoghouse,
                HingeKind::GloveboxLid => LocKey::HoverGlovebox,
                HingeKind::ToolboxLid => LocKey::HoverToolbox,
                HingeKind::BackpackFlap => LocKey::HoverBackpackFlap,
                HingeKind::FoldingTable => LocKey::HoverFoldingTable,
            };
            let is_table = hinge.kind == HingeKind::FoldingTable;
            // Deployed is the rest pose; "open" is stowed, hanging down behind the partition.
            let fold = if hinge.is_open { LocKey::HoverActionRaiseTable } else { LocKey::HoverActionFoldTable };
            let close_or_open = if hinge.is_open { LocKey::HoverActionClose } else { LocKey::HoverActionOpen };
            let (info, actions) = if (is_door || is_doghouse) && all_bolts_loose {
                (Some(LocKey::HoverUnbolted), vec![LocKey::HoverActionTakeOff, LocKey::HoverActionHandle])
            } else if is_table && all_bolts_loose {
                (Some(LocKey::HoverUnbolted), vec![LocKey::HoverActionTakeOff])
            } else if is_table {
                (None, vec![fold])
            } else if is_doghouse {
                let action = if hinge.is_open { LocKey::HoverActionClose } else { LocKey::HoverActionUnlatch };
                (None, vec![action])
            } else if tight > 0 {
                (Some(LocKey::HoverBoltsStillTight), vec![LocKey::HoverActionOpenClose])
            } else if is_door {
                let action =
                    if hinge.is_open { LocKey::HoverActionHandleClose } else { LocKey::HoverActionHandleOpen };
                (None, vec![action])
            } else {
                (None, vec![close_or_open])
            };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Hinge,
                title: title.into(),
                info: info.into_iter().map(Msg::from).collect(),
                actions: actions.into_iter().map(Msg::from).collect(),
                tool: (tight > 0).then(|| holding_tool(&held_by)).flatten(),
                bolts: (total > 0).then_some((tight as u8, total as u8)),
                ..default()
            };
            return;
        }
        if let Ok((item, fc_opt, sc_opt)) = rq.items_q.get(cur) {
            let lift: Msg = if carry(item.weight_kg) == CarryClass::Drag {
                LocKey::HoverActionDrag.into()
            } else {
                LocKey::HoverActionPickUp.into()
            };
            let mut info = vec![kg(item.weight_kg)];
            let mut actions = vec![lift];
            if let Some(fc) = fc_opt
                && item.kind == WorkshopKind::Rag
            {
                let state = match fc.liters / fc.max_liters {
                    f if f <= 0.0 => LocKey::HoverRagClean,
                    f if f < 0.999 => LocKey::HoverRagDirty,
                    _ => LocKey::HoverRagSoaked,
                };
                info = vec![state.into()];
                actions = vec![LocKey::HoverActionPickUp.into()];
            } else if let Some(fc) = fc_opt {
                info = vec![
                    LocKey::HoverFluidHeld
                        .with(format!("{:.1}", fc.liters))
                        .with(format!("{:.1}", fc.max_liters))
                        .with(fc.kind.key()),
                ];
                actions = vec![LocKey::HoverActionPickUp.into()];
            } else if let Some(sc) = sc_opt {
                let stored_kg: f32 = sc
                    .stored_items
                    .iter()
                    .filter_map(|e| rq.items_q.get(*e).ok().map(|(p, _, _)| p.weight_kg))
                    .sum();
                let shut = rq
                    .children_q
                    .get(cur)
                    .is_ok_and(|c| c.iter().any(|lid| rq.hinges_q.get(lid).is_ok_and(|h| !h.is_open)));
                let pack = if shut { LocKey::HoverActionOpenThenPack } else { LocKey::HoverActionPack };
                info = vec![
                    LocKey::HoverStored
                        .with(sc.stored_items.len())
                        .with(sc.slots.len())
                        .with(format!("{stored_kg:.1}"))
                        .with(format!("{:.0}", sc.max_kg)),
                ];
                actions.push(pack.into());
                if item.kind == WorkshopKind::Backpack {
                    actions.push(LocKey::HoverActionWear.into());
                }
            }
            // A part off the van says how far gone it is, so a worn one is not taken for new.
            let mut condition = rq.conds_q.get(cur).ok().map(|c| c.condition.clamp(0.0, 1.0));
            let held = hands.main_hand.and_then(|e| rq.items_q.get(e).ok()).map(|(p, _, _)| p.kind);
            if matches!((held, item.kind), (Some(WorkshopKind::Ratchet(_)), WorkshopKind::Socket(_))) {
                info = vec![LocKey::HoverMass.with(format!("{:.2}", item.weight_kg))];
                actions = vec![LocKey::HoverActionOnRatchet.into()];
                condition = None;
            }
            // Only a jack that stands is worked.
            if item.kind.is_jack() && rq.bodies_q.get(cur).ok() == Some(&RigidBody::Static) {
                actions.push(LocKey::HoverActionJack.into());
            }
            if rq.parts_q.get(cur).is_ok_and(|(p, _)| super::wheels::is_wheel(&p.name)) {
                actions.push(LocKey::HoverActionTyreOff.into());
            }
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Item,
                title: LocKey::HoverName.with(item_name(&item.label)),
                info,
                actions,
                condition,
                ..default()
            };
            return;
        }
        if let Ok(display) = rq.displays_q.get(cur) {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::ShopItem,
                title: LocKey::HoverName.with(item_name(&display.label)),
                info: vec![LocKey::HoverShopPrice.with(display.price)],
                actions: vec![LocKey::HoverActionBuy.into()],
                ..default()
            };
            return;
        }
        if let Ok(plug) = rq.plugs_q.get(cur) {
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Connector,
                title: named(cable_id(plug.cable)),
                info: vec![LocKey::HoverLooseWire.into()],
                actions: vec![LocKey::HoverActionPickUp.into()],
                ..default()
            };
            return;
        }
        if let Ok(conn) = rq.conns_q.get(cur) {
            let bare = rq.held_cable.held.is_none() && !rq.harness.occupied(&conn.name);
            if bare || !can_reach_name(&conn.name) {
                continue;
            }
            let mut info: Vec<Msg> = vec![conn.circuit.into()];
            let action = if let Some(end) = rq.held_cable.held {
                LocKey::HoverActionPushWire.with(Arg::name(cable_id(end.cable)))
            } else {
                match rq.harness.ends_at(&conn.name).count() {
                    1 => LocKey::HoverActionPullWire.into(),
                    n => {
                        info.push(LocKey::HoverWireCount.with(n));
                        LocKey::HoverActionPullAimed.into()
                    }
                }
            };
            *target = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Connector,
                title: named(&conn.name),
                info,
                actions: vec![action],
                ..default()
            };
            return;
        }
        if !sim.driving_mode
            && let Ok((part, cond_opt)) = rq.parts_q.get(cur)
        {
            if !can_reach_name(&part.name) {
                if target.entity.is_some() {
                    *target = InteractionTarget::default();
                }
                return;
            }
            if part.name == "Part_Body_Seat_Driver" {
                *target = InteractionTarget {
                    entity: Some(cur),
                    kind: InteractKind::DriverSeat,
                    title: LocKey::HoverDriverSeat.into(),
                    actions: vec![LocKey::HoverActionSitDrive.into()],
                    ..default()
                };
                return;
            }
            // What every part below starts from.
            let base = InteractionTarget {
                entity: Some(cur),
                kind: InteractKind::Part,
                title: named(&part.name),
                condition: cond_opt.map(|c| c.condition.clamp(0.0, 1.0)),
                ..default()
            };
            let mass_and_module = [kg(part.mass_kg), module_key(part.module).into()];
            if part.name.starts_with("Part_Wheel_Rim_") {
                let Ok(t) = rq.tires_q.get(cur) else {
                    *target = InteractionTarget { info: vec![LocKey::HoverWheelRim.into()], ..base };
                    return;
                };
                let mut info = Vec::new();
                if t.punctured {
                    info.push(LocKey::HoverPunctured.into());
                }
                info.push(LocKey::HoverTyre.with(t.compound.key()));
                if t.chains.is_some() {
                    info.push(LocKey::HoverChains.into());
                }
                info.push(LocKey::HoverTargetPressure.with(format!("{:.1}", t.target_bar)));
                // Flat or soft wants the pump, anything else is work for the lug wrench.
                let soft = t.punctured || t.pressure_bar < t.target_bar - 0.05;
                *target = InteractionTarget {
                    info,
                    actions: vec![LocKey::HoverActionPumpOrLug.into()],
                    tool: Some(if soft { ToolReq::FootPump } else { ToolReq::LugWrench }),
                    condition: Some((1.0 - t.tread_wear).clamp(0.0, 1.0)),
                    pressure_bar: Some(t.pressure_bar),
                    leak: t.punctured,
                    ..base
                };
                return;
            }
            if part.name == "Part_UMZ417_OilFilter_Cartridge" {
                let mut info = mass_and_module.to_vec();
                let action = if !part.installed {
                    LocKey::HoverActionScrewOn
                } else {
                    info.insert(0, LocKey::HoverSpinOn.into());
                    LocKey::HoverActionUnscrewFilter
                };
                *target = InteractionTarget {
                    info,
                    actions: vec![action.into()],
                    tool: part.installed.then_some(ToolReq::OilFilterWrench),
                    ..base
                };
                return;
            }
            if part.name == "Part_Axle_Rear" || part.name == "Part_Axle_Front" {
                let is_front = part.name == "Part_Axle_Front";
                let (steps, _, _) = super::inventory::axle_removal_blockers(
                    is_front,
                    &rq.registry,
                    &jack,
                    |nm| {
                        rq.registry
                            .parts_by_name
                            .get(nm)
                            .and_then(|e| rq.parts_q.get(*e).ok())
                            .is_some_and(|(p, _)| p.installed)
                    },
                    |be| rq.bolts_q.get(be).is_ok_and(|b| b.tightness >= 0.05),
                );
                let (info, action) = if !part.installed {
                    (Vec::new(), LocKey::HoverActionInstall)
                } else if steps.is_empty() {
                    (vec![LocKey::HoverReady.into(), kg(part.mass_kg)], LocKey::HoverActionUnmount)
                } else {
                    let steps = Arg::List(steps.into_iter().map(Arg::from).collect());
                    (vec![LocKey::HoverBlockedBy.with(steps)], LocKey::HoverActionXray)
                };
                *target = InteractionTarget { info, actions: vec![action.into()], ..base };
                return;
            }
            if let Some((hover_hint, _)) = super::inventory::structural_part_hint(&part.name) {
                let mut info = vec![hover_hint];
                if part.name == "Part_Frame_Ladder" {
                    info.push(super::gearbox_sim::frame_carries(rq.parts_q.iter().map(|(p, _)| p), 5));
                    info.push(LocKey::FrameHoistHint.into());
                }
                *target = InteractionTarget { info, ..base };
                return;
            }
            if part.installed && super::inventory::is_sealed_glass(&part.name) {
                let mut info: Vec<Msg> = vec![LocKey::HoverRubberSeal.into()];
                let mut actions = Vec::new();
                if held_kind == Some(WorkshopKind::Screwdriver) {
                    actions.push(LocKey::HoverActionPry.into());
                } else {
                    info.push(LocKey::HoverNeedsScrewdriver.into());
                }
                info.extend(mass_and_module);
                *target = InteractionTarget { info, actions, tool: Some(ToolReq::Screwdriver), ..base };
                return;
            }
            // The cover and the retainer are held by sockets that belong to the case.
            let on_case = case_bolt_prefix(&part.name).into_iter().flat_map(|prefix| {
                rq.registry.sockets_by_name.iter().filter(move |(name, _)| name.contains(prefix)).map(|(_, e)| e)
            });
            let block = part.name == ENGINE_BLOCK;
            let bolts: Vec<&Entity> = if block {
                let holds_it = |name: &str| BLOCK_BOLTS.iter().any(|b| name.contains(b));
                rq.registry.sockets_by_name.iter().filter(|(name, _)| holds_it(name)).map(|(_, e)| e).collect()
            } else {
                part.required_bolts.iter().chain(on_case).collect()
            };
            let left_on_it = if block {
                let mounted = |e: &Entity| rq.parts_q.get(*e).is_ok_and(|(p, _)| p.installed);
                rq.registry.parts_by_name.iter().filter(|(n, e)| rides_on_block(n) && mounted(e)).count()
            } else {
                0
            };
            let tot = bolts.len();
            let held_by: Vec<&BoltSocket> = bolts.iter().filter_map(|&&be| rq.bolts_q.get(be).ok()).collect();
            let tight = held_by.iter().filter(|b| b.tightness >= 0.05).count();
            // While engine parts ride on the block no key does anything to it.
            let (state, action): (Option<Msg>, Option<LocKey>) = if !part.installed {
                (None, Some(LocKey::HoverActionInstall))
            } else if left_on_it > 0 {
                (Some(LocKey::HoverStillOnIt.with(left_on_it)), None)
            } else if tot == 0 || tight == 0 {
                (Some(LocKey::HoverUnbolted.into()), Some(LocKey::HoverActionPullOff))
            } else {
                (None, Some(LocKey::HoverActionUnbolt))
            };
            // A spark plug comes out only with its own wrench.
            let tool = if part.installed && part.name.contains("SparkPlug") {
                Some(ToolReq::SparkPlugWrench)
            } else {
                (part.installed && tight > 0).then(|| holding_tool(&held_by)).flatten()
            };
            *target = InteractionTarget {
                info: state.into_iter().chain(mass_and_module).collect(),
                actions: action.into_iter().map(Msg::from).collect(),
                tool,
                bolts: (part.installed && tot > 0).then_some((tight as u8, tot as u8)),
                ..base
            };
            return;
        }
        if let Ok(parent) = parents_q.get(cur) {
            cur = parent.parent();
        } else {
            break;
        }
    }

    if target.entity.is_some() {
        *target = InteractionTarget::default();
    }
}

/// What turns this bolt.
fn bolt_tool(bolt: &BoltSocket) -> ToolReq {
    if bolt.is_wheel_lug.is_some() {
        ToolReq::LugWrench
    } else if bolt.is_hose_clamp {
        ToolReq::Screwdriver
    } else {
        ToolReq::Wrench(bolt.wrench_mm)
    }
}

/// What turns the bolts that hold a thing: a tight one, or else any of them.
fn holding_tool(bolts: &[&BoltSocket]) -> Option<ToolReq> {
    bolts.iter().find(|b| b.tightness >= 0.05).or_else(|| bolts.first()).map(|b| bolt_tool(b))
}

fn module_key(module: VehicleModule) -> LocKey {
    match module {
        VehicleModule::Fasteners => LocKey::HoverModuleFasteners,
        VehicleModule::FrameSuspension => LocKey::HoverModuleFrame,
        VehicleModule::EngineUmz417 => LocKey::HoverModuleEngine,
        VehicleModule::TransmissionDrivetrain => LocKey::HoverModuleDrivetrain,
        VehicleModule::BodyBukhanka => LocKey::HoverModuleBody,
        VehicleModule::WiringElectrical => LocKey::HoverModuleWiring,
        VehicleModule::ToolsWorkshop => LocKey::HoverModuleTools,
        VehicleModule::JackBottle5T => LocKey::HoverModuleBottleJack,
        VehicleModule::JackFloorTrolley => LocKey::HoverModuleTrolleyJack,
    }
}

#[cfg(test)]
mod tests {
    use crate::bukhanka::bolts::LooseFastener;
    use crate::bukhanka::cargo::CargoLocked;
    use crate::bukhanka::detach::loose_layers;
    use super::*;
    use crate::bukhanka::assets::{
        BukhankaRoot, FastenerLibrary, ModuleSceneRoot, ParsedColliderProxy, VehicleModule,
        WorkshopSpawnQueue, on_module_scene_ready,
    };
    use crate::bukhanka::cab_controls::CabControlsState;
    use crate::bukhanka::environment::GarageLightsState;
    use crate::bukhanka::fluids::FluidKind;
    use crate::bukhanka::inventory::{ItemSizeClass, PhysicalInventoryPlugin};
    use crate::bukhanka::inventory::JackState;
    use crate::bukhanka::socket_behaviour as sockets;
    use crate::bukhanka::tire_physics::{FootPumpProp, TireState};
    use bevy::camera::primitives::Aabb;
    use bevy::time::TimeUpdateStrategy;
    use std::f32::consts::FRAC_PI_2;

    const DOOR: Vec3 = Vec3::new(-0.917, 1.0, 1.795);
    const MIRROR: Vec3 = Vec3::new(-0.103, 0.44, -0.215);
    /// On the door skin below the mirror, relative to it.
    const MIRROR_BOLT: Vec3 = Vec3::new(0.05, -0.15, -0.04);
    const SIDE_GLASS: Vec3 = Vec3::new(0.894, 1.57, 0.567);
    const WINDSCREEN: Vec3 = Vec3::new(0.0, 1.615, 1.781);
    /// The pane of the cab door, inside the thickness of the leaf's proxy, relative to the door.
    const DOOR_PANE: Vec3 = Vec3::new(0.0, 0.55, -0.55);
    const TABLE: Vec3 = Vec3::new(0.0, 1.211, 0.59);
    const SEAT: Vec3 = Vec3::new(0.615, 0.74, 1.24);
    const LATCH: Vec3 = Vec3::new(0.308, 0.747, 0.82);
    const GLOVEBOX: Vec3 = Vec3::new(-0.505, 1.158, 1.762);
    const GRAB_HANDLE: Vec3 = Vec3::new(-0.505, 1.326, 1.755);
    const GEAR: Vec3 = Vec3::new(-4.0, 1.0, -3.0);
    const SPARE: Vec3 = Vec3::new(-4.0, 1.0, -1.5);
    const HUB: Vec3 = Vec3::new(-4.0, 1.0, 0.0);
    const PLUG: Vec3 = Vec3::new(-4.0, 1.0, 1.5);
    const DIPSTICK: Vec3 = Vec3::new(-0.24, 1.06, 0.88);
    const HOSE: Vec3 = Vec3::new(-4.0, 1.0, 3.0);
    const PEDAL: Vec3 = Vec3::new(-4.0, 1.0, 4.5);
    /// Eye of someone in the cargo bay.
    const CARGO_EYE: Vec3 = Vec3::new(0.1, 1.85, -0.4);

    struct Rig {
        app: App,
        cam: Entity,
        root: Entity,
    }

    impl Rig {
        /// A cab door with its mirror and two windows, the folding table and the glovebox lid under
        /// its grab handle, each with the proxy of the 0C export. Loaded the way the
        /// glTF loader delivers them (a `Col_*` mesh is a node with a primitive child of the same
        /// name) into a van that is not at the origin, with the real crosshair and click systems.
        fn new() -> Self {
            Self::build(false, false)
        }

        /// With the driver seat and a doghouse latch beyond the table. Only for the tests that need
        /// them: the seat takes clicks through the doors, which no panel hides it from.
        fn with_cab() -> Self {
            Self::build(true, false)
        }

        /// Beside the van: a gear under the gearbox top cover, the spare with its tyre, a front hub
        /// wheel, the drain plug and a radiator hose with its clamps.
        fn with_mechanicals() -> Self {
            Self::build(false, true)
        }

        fn build(cab: bool, mech: bool) -> Self {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                AssetPlugin::default(),
                TransformPlugin,
                bevy::mesh::MeshPlugin,
                bevy::world_serialization::WorldSerializationPlugin,
                PhysicsPlugins::default(),
                PhysicalInventoryPlugin,
            ))
            .add_systems(
                Update,
                (
                    crate::bukhanka::assets::shut_enclosed_proxies,
                    crate::bukhanka::fluids::spawn_vehicle_service_points,
                    crate::bukhanka::fluids::gate_service_points,
                ),
            )
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
            .init_asset::<StandardMaterial>()
            .init_resource::<FastenerLibrary>()
            .init_resource::<BukhankaRegistry>()
            .init_resource::<WorkshopSpawnQueue>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<LookCaptureState>()
            .init_resource::<GarageLightsState>()
            .init_resource::<VehicleFluids>()
            .init_resource::<EngineSimState>()
            .init_resource::<CabControlsState>()
            .init_resource::<sockets::JackPreviewState>()
            .init_resource::<sockets::JackPadHintState>()
            .init_resource::<sockets::RemainingBoltsHighlight>()
            .init_resource::<sockets::SocketHudHint>()
            .init_resource::<sockets::SurfacePlacePreview>()
            .add_systems(Update, update_interaction_raycast)
            .add_observer(on_module_scene_ready);
            app.finish();
            app.cleanup();

            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let mut slab = |size: Vec3, at: Vec3| {
                Mesh3d(meshes.add(Mesh::from(Cuboid::from_size(size)).translated_by(at)))
            };
            let leaf = slab(Vec3::new(0.10, 1.30, 0.95), Vec3::new(0.0, 0.18, -0.475));
            let pane = slab(Vec3::new(0.03, 0.42, 0.38), Vec3::ZERO);
            let screen = slab(Vec3::new(1.58, 0.45, 0.01), Vec3::ZERO);
            let door_pane = slab(Vec3::new(0.01, 0.36, 0.50), Vec3::ZERO);
            let table_top = slab(Vec3::new(0.56, 0.018, 0.268), Vec3::new(0.0, 0.04, -0.126));
            let seat_box = slab(Vec3::new(0.47, 0.637, 0.593), Vec3::new(0.021, 0.44, -0.057));
            let lid = slab(Vec3::new(0.49, 0.146, 0.04), Vec3::new(0.005, 0.076, -0.01));
            // Proxies the size of the boxes the loader used to make up for these parts.
            let mirror_box = slab(Vec3::new(0.26, 0.30, 0.22), Vec3::ZERO);
            let lid_box = slab(Vec3::new(0.50, 0.146, 0.045), Vec3::new(0.0, 0.075, -0.008));
            let handle_box = slab(Vec3::new(0.40, 0.034, 0.08), Vec3::new(0.0, 0.0, -0.022));
            let latch_box = slab(Vec3::new(0.026, 0.078, 0.06), Vec3::new(0.009, 0.029, -0.012));
            let pane_box = slab(Vec3::new(0.01, 0.36, 0.50), Vec3::ZERO);
            // Thicker than the glass, as a hull of the bowed windscreen is.
            let screen_box = slab(Vec3::new(1.58, 0.45, 0.14), Vec3::ZERO);
            let cover_box = slab(Vec3::new(0.24, 0.04, 0.44), Vec3::ZERO);
            let gear_box = slab(Vec3::new(0.09, 0.09, 0.03), Vec3::ZERO);
            let tyre_box = slab(Vec3::new(0.74, 0.23, 0.74), Vec3::ZERO);
            let rim_box = slab(Vec3::new(0.44, 0.20, 0.44), Vec3::ZERO);
            let hub_box = slab(Vec3::new(0.20, 0.44, 0.44), Vec3::ZERO);
            let plug_box = slab(Vec3::new(0.03, 0.02, 0.03), Vec3::ZERO);
            let stick_box = slab(Vec3::new(0.02, 0.10, 0.02), Vec3::ZERO);
            let hose_box = slab(Vec3::new(0.05, 0.05, 0.30), Vec3::ZERO);
            let pedal_box = slab(Vec3::new(0.09, 0.14, 0.05), Vec3::ZERO);
            let mut scene = World::new();
            let top = scene.spawn((Transform::IDENTITY, Visibility::default())).id();
            let mut node = |name: &str, tf: Transform, parent: Entity| {
                scene.spawn((Name::new(name.to_owned()), tf, Visibility::default(), ChildOf(parent))).id()
            };
            // Bolt axes are local +Y and point out of the -X side.
            let bolt = |at: Vec3| Transform::from_translation(at).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
            let door = node("Part_Body_Door_FL", Transform::from_translation(DOOR), top);
            let leaf_node = node("Col_Body_Door_FL", Transform::IDENTITY, door);
            let leaf_prim = node("Col_Body_Door_FL", Transform::IDENTITY, leaf_node);
            node("Socket_Bolt_M8_Door_FL_Hinge_98", bolt(Vec3::new(-0.05, -0.26, -0.036)), door);
            let mirror = node("Part_Body_Mirror_L", Transform::from_translation(MIRROR), door);
            node("Socket_Bolt_M6_Mirror_L_Top", bolt(MIRROR_BOLT), mirror);
            // A `Col_*` mesh: a node with a primitive child of the same name.
            let mut extra = Vec::new();
            let mut proxy = |node: &mut dyn FnMut(&str, Transform, Entity) -> Entity, name: &str, part: Entity, mesh: Mesh3d| {
                let col = node(name, Transform::IDENTITY, part);
                extra.push((node(name, Transform::IDENTITY, col), mesh));
            };
            proxy(&mut node, "Col_Body_Mirror_L", mirror, mirror_box);
            let pane_node = node("Part_Door_Glass_FL", Transform::from_translation(DOOR_PANE), door);
            let pane_prim = node("Part_Door_Glass_FL.Glass", Transform::IDENTITY, pane_node);
            proxy(&mut node, "Col_Door_Glass_FL", pane_node, pane_box);
            let side = node("Part_Body_SideGlass_L1", Transform::from_translation(SIDE_GLASS), top);
            let side_col = node("Col_Body_SideGlass_L1", Transform::IDENTITY, side);
            let side_prim = node("Col_Body_SideGlass_L1", Transform::IDENTITY, side_col);
            let front = node("Part_Body_Windshield", Transform::from_translation(WINDSCREEN), top);
            let front_prim = node("Part_Body_Windshield.Glass", Transform::IDENTITY, front);
            proxy(&mut node, "Col_Body_Windshield", front, screen_box);
            let table = node("Part_Body_FoldingTable", Transform::from_translation(TABLE), top);
            let table_col = node("Col_Body_FoldingTable", Transform::IDENTITY, table);
            let table_prim = node("Col_Body_FoldingTable", Transform::IDENTITY, table_col);
            let seat_prim = cab.then(|| {
                let seat = node("Part_Body_Seat_Driver", Transform::from_translation(SEAT), top);
                let seat_col = node("Col_Body_Seat_Driver", Transform::IDENTITY, seat);
                let latch = node("Part_Doghouse_Latch_2", Transform::from_translation(LATCH), top);
                proxy(&mut node, "Col_Doghouse_Latch_2", latch, latch_box);
                node("Col_Body_Seat_Driver", Transform::IDENTITY, seat_col)
            });
            let glovebox = node("Part_Body_GloveboxLid", Transform::from_translation(GLOVEBOX), top);
            let lid_prim = node("Part_Body_GloveboxLid.Paint", Transform::IDENTITY, glovebox);
            // On the back of the lid, so that the box of the lid is in front of it.
            let screw = Transform::from_xyz(-0.21, 0.016, 0.02).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
            node("Socket_Bolt_M6_Glovebox_L", screw, glovebox);
            proxy(&mut node, "Col_Body_GloveboxLid", glovebox, lid_box);
            let grab = node("Part_Body_GrabHandle", Transform::from_translation(GRAB_HANDLE), top);
            proxy(&mut node, "Col_Body_GrabHandle", grab, handle_box);
            if mech {
                let at = Transform::from_translation;
                let cover = node("Part_Drive_Gearbox_TopCover", at(GEAR + Vec3::Y * 0.12), top);
                proxy(&mut node, "Col_Drive_Gearbox_TopCover", cover, cover_box);
                let gear = node("Part_Drive_Gear_4th", at(GEAR), top);
                proxy(&mut node, "Col_Drive_Gear_4th", gear, gear_box);
                let spare = node("Part_Wheel_Spare", at(SPARE), top);
                proxy(&mut node, "Col_Wheel_Spare", spare, rim_box);
                let tyre = node("Part_Wheel_Tire_Spare", Transform::IDENTITY, spare);
                proxy(&mut node, "Col_Wheel_Tire_Spare", tyre, tyre_box);
                let hub = node("Part_Wheel_Rim_FL", at(HUB), top);
                proxy(&mut node, "Col_Wheel_Rim_FL", hub, hub_box);
                node("Socket_Bolt_M14_Lug_FL_01", bolt(Vec3::new(-0.12, 0.0, 0.0)), hub);
                let plug = node("Part_UMZ417_DrainPlug", at(PLUG), top);
                proxy(&mut node, "Col_UMZ417_DrainPlug", plug, plug_box);
                // The axis points down, out of the pan.
                node("Socket_Bolt_M10_DrainPlug", Transform::from_xyz(0.0, -0.01, 0.0).with_rotation(Quat::from_rotation_x(2.0 * FRAC_PI_2)), plug);
                node("Anchor_DrainPlug", at(PLUG), top);
                let stick = node("Part_UMZ417_Dipstick", at(DIPSTICK), top);
                proxy(&mut node, "Col_UMZ417_Dipstick", stick, stick_box);
                let pedal = node("Part_Pedal_Brake", at(PEDAL), top);
                proxy(&mut node, "Col_Pedal_Brake", pedal, pedal_box);
                let hose = node("Part_UMZ417_RadiatorHose_Upper", at(HOSE), top);
                proxy(&mut node, "Col_UMZ417_RadiatorHose_Upper", hose, hose_box);
                for (end, z) in [("01", -0.13), ("02", 0.13)] {
                    node(&format!("Socket_Bolt_M6_HoseClamp_Upper_{end}"), at(Vec3::new(0.0, 0.0, z)), hose);
                }
            }
            for (ent, mesh) in extra {
                scene.entity_mut(ent).insert(mesh);
            }
            for (ent, mesh) in [
                (leaf_prim, leaf),
                (side_prim, pane),
                (front_prim, screen),
                (pane_prim, door_pane),
                (table_prim, table_top),
                (lid_prim, lid),
            ] {
                scene.entity_mut(ent).insert(mesh);
            }
            if let Some(ent) = seat_prim {
                scene.entity_mut(ent).insert(seat_box);
            }
            let scene = app.world_mut().resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));

            let world = app.world_mut();
            let place = Transform::from_xyz(3.0, 0.02, -2.0).with_rotation(Quat::from_rotation_y(0.4));
            let root = world
                .spawn((
                    BukhankaRoot,
                    place,
                    Visibility::default(),
                    // Dynamic and awake as in the game, but held in the air.
                    (RigidBody::Dynamic, SleepingDisabled, GravityScale(0.0), LockedAxes::ALL_LOCKED),
                    layout::chassis_collider(),
                    CollisionLayers::new(SimLayer::Vehicle, [SimLayer::World, SimLayer::Player]),
                ))
                .id();
            world.spawn((
                ModuleSceneRoot { module: VehicleModule::BodyBukhanka, parsed: false },
                WorldAssetRoot(scene),
                Transform::IDENTITY,
                Visibility::default(),
                ChildOf(root),
            ));
            world.resource_mut::<BukhankaRegistry>().root = Some(root);
            let cam = world.spawn((PlayerCamera, Transform::IDENTITY)).id();
            let mut rig = Self { app, cam, root };
            rig.run(5);
            // Only the body is loaded here. The service points wait for the whole van.
            rig.app.world_mut().resource_mut::<BukhankaRegistry>().vehicle_ready = true;
            rig.run(3);
            rig
        }

        fn run(&mut self, frames: usize) {
            for _ in 0..frames {
                self.app.update();
                self.app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset_all();
                self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
            }
        }

        fn part(&self, name: &str) -> Entity {
            self.app.world().resource::<BukhankaRegistry>().parts_by_name[name]
        }

        fn global(&self, ent: Entity) -> Transform {
            self.app.world().get::<GlobalTransform>(ent).unwrap().compute_transform()
        }

        /// Looks from `eye` at `at`, both relative to `frame`, and returns what the crosshair reports.
        fn aim(&mut self, frame: Entity, eye: Vec3, at: Vec3) -> InteractionTarget {
            let f = self.global(frame);
            let view = Transform::from_translation(f.transform_point(eye)).looking_at(f.transform_point(at), Vec3::Y);
            *self.app.world_mut().get_mut::<Transform>(self.cam).unwrap() = view;
            self.run(3);
            self.app.world().resource::<InteractionTarget>().clone()
        }

        /// Pushes the van to another place, as the suspension does all the time.
        fn move_van(&mut self) {
            self.app.world_mut().get_mut::<Position>(self.root).unwrap().0 += Vec3::new(1.5, 0.3, -0.8);
            self.run(3);
        }

        fn click(&mut self) {
            self.app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
            self.run(3);
        }

        /// Puts a flat screwdriver in the hand.
        fn take_screwdriver(&mut self) -> Entity {
            let tool = PhysicalItem {
                label: "Screwdriver Flat".to_owned(),
                kind: WorkshopKind::Screwdriver,
                weight_kg: 0.2,
                volume_l: 0.2,
                size: ItemSizeClass::Small,
                stowed_in: None,
                hung_on: None,
            };
            let tool = self.app.world_mut().spawn((tool, Transform::IDENTITY, Visibility::default())).id();
            self.app.world_mut().resource_mut::<HandsState>().main_hand = Some(tool);
            tool
        }

        fn hand(&self) -> Option<Entity> {
            self.app.world().resource::<HandsState>().main_hand
        }

        fn installed(&self, ent: Entity) -> bool {
            self.app.world().get::<DetachablePart>(ent).unwrap().installed
        }

        fn loosen(&mut self, part: Entity) {
            let bolts = self.app.world().get::<DetachablePart>(part).unwrap().required_bolts.clone();
            assert_eq!(bolts.len(), 1, "a part owns its own bolts and not those of a nested part");
            for b in bolts {
                self.app.world_mut().get_mut::<BoltSocket>(b).unwrap().tightness = 0.0;
            }
        }
    }

    const OUT: Vec3 = Vec3::new(-1.6, 0.1, 0.0);

    #[test]
    fn a_mirror_on_a_door_comes_off_and_goes_back() {
        let mut r = Rig::new();
        let (door, mirror) = (r.part("Part_Body_Door_FL"), r.part("Part_Body_Mirror_L"));
        let root = r.root;
        let at = DOOR + MIRROR;
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(mirror)), "{t:?}");
        // The leaf itself, below the mirror.
        let leaf = DOOR + Vec3::new(-0.05, -0.2, -0.5);
        let t = r.aim(root, leaf + OUT, leaf);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");
        // Its bolt can be reached from outside, not through the closed door.
        let bolt = at + MIRROR_BOLT;
        let low = Vec3::new(-1.2, -0.5, 0.0);
        let t = r.aim(root, bolt + low, bolt);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
        let t = r.aim(root, bolt + Vec3::X * 0.7, bolt);
        assert_ne!(t.kind, InteractKind::Bolt, "mirror bolt through the closed door: {t:?}");

        r.loosen(mirror);
        r.aim(root, at + OUT, at);
        r.click();
        assert_eq!(r.hand(), Some(mirror));
        assert!(!r.installed(mirror) && r.installed(door));
        let t = r.aim(root, at + OUT, at);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(mirror));
        assert_eq!(r.app.world().get::<ChildOf>(mirror).unwrap().parent(), door);
        let back = r.global(root).compute_affine().inverse().transform_point3(r.global(mirror).translation);
        assert!(back.abs_diff_eq(at, 1e-3), "mirror went back to {back}, not {at}");
        r.move_van();
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(mirror)), "{t:?}");
    }

    #[test]
    fn a_slack_bolt_comes_out_and_one_of_its_size_goes_back() {
        let mut r = Rig::new();
        let mirror = r.part("Part_Body_Mirror_L");
        let root = r.root;
        let socket = r.app.world().get::<DetachablePart>(mirror).unwrap().required_bolts[0];
        let mesh = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default(), ChildOf(socket))).id();
        r.app.world_mut().get_mut::<BoltSocket>(socket).unwrap().bolt_entity = Some(mesh);
        r.loosen(mirror);
        let bolt = DOOR + MIRROR + MIRROR_BOLT;
        let eye = bolt + Vec3::new(-1.2, -0.5, 0.0);
        let empty = |r: &Rig| !r.app.world().get::<BoltSocket>(socket).unwrap().occupied;
        let pull = |r: &mut Rig| {
            r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
            r.click();
        };

        // One more turn out draws a slack bolt, which becomes a thing of its own.
        hold(&mut r, Some(WorkshopKind::Wrench(10)));
        assert_eq!(r.aim(root, eye, bolt).kind, InteractKind::Bolt);
        pull(&mut r);
        assert!(empty(&r));
        assert_eq!(r.app.world().get::<Visibility>(mesh), Some(&Visibility::Hidden));
        let mut loose = r.app.world_mut().query::<(Entity, &LooseFastener)>();
        let (dropped, fastener) = loose.single(r.app.world()).map(|(e, f)| (e, *f)).unwrap();
        assert_eq!(fastener, LooseFastener { size: 10, count: 1 });
        assert_eq!(r.app.world().get::<Mass>(dropped).unwrap().0, 0.008);

        // The socket stays where the crosshair finds it, and takes no bolt of another size.
        let wrong = r.app.world_mut().spawn((LooseFastener { size: 13, count: 1 }, Transform::IDENTITY)).id();
        let item = LooseFastener { size: 13, count: 1 }.item();
        r.app.world_mut().entity_mut(wrong).insert(item);
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(wrong);
        let t = r.aim(root, eye, bolt);
        assert_eq!((t.kind, t.entity), (InteractKind::Bolt, Some(socket)), "{t:?}");
        r.click();
        assert!(empty(&r));
        assert_eq!(r.hand(), Some(wrong));

        // Two of its size: one goes in finger-loose, one stays in the hand.
        let pair = LooseFastener { size: 10, count: 2 };
        let held = r.app.world_mut().spawn((pair, pair.item(), Transform::IDENTITY)).id();
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(held);
        r.aim(root, eye, bolt);
        r.click();
        assert!(!empty(&r));
        assert_eq!(r.app.world().get::<BoltSocket>(socket).unwrap().tightness, 0.0);
        assert_eq!(r.app.world().get::<Visibility>(mesh), Some(&Visibility::Inherited));
        assert_eq!(r.app.world().get::<LooseFastener>(held).unwrap().count, 1);
        assert_eq!(r.hand(), Some(held));
    }

    #[test]
    fn bolts_taken_from_a_stack_riding_as_cargo_leave_it_its_right_weight() {
        let mut r = Rig::new();
        let root = r.root;
        let at = Vec3::new(-4.0, 1.0, 6.0);
        let lying = LooseFastener { size: 13, count: 12 };
        let cargo = CargoLocked {
            local: Transform::from_translation(at),
            mass_kg: lying.mass_kg(),
            com: Vec3::ZERO,
            inertia: Vec3::splat(0.001),
        };
        let stack = r
            .app
            .world_mut()
            .spawn((lying, lying.item(), cargo, cargo.local, Collider::sphere(0.06), loose_layers(), ChildOf(root)))
            .id();
        let held = LooseFastener { size: 13, count: 6 };
        let held = r.app.world_mut().spawn((held, held.item(), Transform::IDENTITY)).id();
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(held);
        r.run(3);
        r.aim(root, at + OUT, at);
        r.click();
        assert_eq!(r.app.world().get::<LooseFastener>(held).unwrap().count, 8);
        assert_eq!(r.app.world().get::<LooseFastener>(stack).unwrap().count, 10);
        assert!(r.app.world().get::<CargoLocked>(stack).is_none());
        assert!((r.app.world().get::<Mass>(stack).unwrap().0 - 0.2).abs() < 1e-6);
    }

    #[test]
    fn a_door_comes_off_with_its_mirror_on() {
        let mut r = Rig::new();
        let (door, mirror) = (r.part("Part_Body_Door_FL"), r.part("Part_Body_Mirror_L"));
        let root = r.root;
        let leaf = Vec3::new(-0.05, -0.2, -0.5);
        r.loosen(door);
        // The usual order in play: the first click on a bolted door opens it, then the bolts come out.
        r.app.world_mut().get_mut::<HingePart>(door).unwrap().is_open = true;
        r.run(200);
        let t = r.aim(door, leaf + OUT, leaf);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");
        r.click();
        assert_eq!(r.hand(), Some(door));
        assert!(!r.installed(door) && r.installed(mirror));
        assert_eq!(r.app.world().get::<ChildOf>(mirror).unwrap().parent(), door);

        // Put down somewhere else. It stands still, so that the test knows where to look.
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyQ);
        r.run(3);
        assert!(r.hand().is_none());
        let spot = Vec3::new(-6.0, 1.0, 5.0);
        r.app.world_mut().entity_mut(door).insert((
            RigidBody::Static,
            Position(spot),
            Rotation::default(),
            Transform::from_translation(spot),
        ));
        r.run(3);
        let t = r.aim(door, MIRROR + OUT, MIRROR);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(mirror)), "mirror of a dropped door: {t:?}");
        let bolt = MIRROR + MIRROR_BOLT;
        let t = r.aim(door, bolt + Vec3::new(-1.2, -0.5, 0.0), bolt);
        assert_eq!(t.kind, InteractKind::Bolt, "mirror bolt of a dropped door: {t:?}");
        let t = r.aim(door, leaf + OUT, leaf);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(door)), "dropped door: {t:?}");
        r.click();
        assert_eq!(r.hand(), Some(door), "a dropped door can be picked up again");

        let t = r.aim(root, DOOR + OUT, DOOR);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(door) && r.installed(mirror));
        let h = r.app.world().get::<HingePart>(door).unwrap();
        assert!(!h.is_open && h.progress == 0.0, "the door goes back closed: {h:?}");
        r.move_van();
        let at = DOOR + MIRROR;
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(mirror)), "mirror after reinstall: {t:?}");
        let t = r.aim(root, DOOR + leaf + OUT, DOOR + leaf);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");
        // The door is picked by its leaf, not by the box it had as a loose item.
        let ahead = DOOR + Vec3::new(0.0, 0.1, 0.30);
        let t = r.aim(root, ahead + OUT, ahead);
        assert_ne!(t.entity, Some(door), "the door reaches ahead of its hinge: {t:?}");
    }

    #[test]
    fn glass_needs_the_screwdriver() {
        for (name, at, out) in [
            ("Part_Body_SideGlass_L1", SIDE_GLASS, Vec3::X * 1.5),
            ("Part_Body_Windshield", WINDSCREEN, Vec3::Z * 1.8),
        ] {
            let mut r = Rig::new();
            let (glass, root) = (r.part(name), r.root);
            // The exported proxies are a node and its primitive, the pane and the windscreen get one.
            let proxies: Vec<String> = r
                .app
                .world_mut()
                .query::<&ParsedColliderProxy>()
                .iter(r.app.world())
                .map(|p| p.source_name.clone())
                .collect();
            for (proxy, n) in [("Col_Body_SideGlass_L1", 2), ("Part_Body_Windshield", 1), ("Col_Door_Glass_FL", 2)] {
                assert_eq!(proxies.iter().filter(|p| *p == proxy).count(), n, "{proxy}");
            }
            // The windscreen keeps its triangles: its exported proxy gets no collider.
            let mut shapes = r.app.world_mut().query::<(&ParsedColliderProxy, Has<Collider>)>();
            let hulls = shapes.iter(r.app.world()).filter(|(p, solid)| p.source_name == "Col_Body_Windshield" && *solid);
            assert_eq!(hulls.count(), 0);
            // Also low, where the chassis collider stands in front of the pane, and from inside.
            for view in [out - Vec3::Y * 0.12, -out * 0.5, out] {
                let spot = at - Vec3::Y * 0.12;
                let t = r.aim(root, spot + view, spot);
                assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(glass)), "{name} from {view}: {t:?}");
            }
            let t = r.aim(root, at + out, at);
            assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(glass)), "{name}: {t:?}");
            assert_eq!(t.tool, Some(ToolReq::Screwdriver), "{name}: {t:?}");
            assert!(t.info.iter().any(|m| m.key == LocKey::HoverNeedsScrewdriver), "{name}: {t:?}");
            r.click();
            assert!(r.installed(glass) && r.hand().is_none(), "{name} came off with bare hands");

            let tool = r.take_screwdriver();
            r.aim(root, at + out, at);
            r.click();
            assert!(!r.installed(glass), "{name} stayed in its seal");
            assert_eq!(r.hand(), Some(tool), "the screwdriver stays in the hand");
            assert!(r.app.world().get::<PhysicalItem>(glass).is_some());

            // Back in with the glass in the hands.
            r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(glass);
            let t = r.aim(root, at + out, at);
            assert_eq!(t.kind, InteractKind::AssemblySocket, "{name}: {t:?}");
            r.click();
            assert!(r.installed(glass) && r.hand().is_none());
            let t = r.aim(root, at + out, at);
            assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(glass)), "{name}: {t:?}");
        }
    }

    #[test]
    fn a_lowered_pane_is_not_picked_through_the_door_skin() {
        let mut r = Rig::new();
        let (door, pane, root) = (r.part("Part_Body_Door_FL"), r.part("Part_Door_Glass_FL"), r.root);
        r.take_screwdriver();
        let rest = r.app.world().get::<Transform>(pane).unwrap().translation;
        let aim_at = |r: &mut Rig, lowered: f32, height: f32| {
            r.app.world_mut().get_mut::<Transform>(pane).unwrap().translation = rest - Vec3::Y * lowered;
            r.run(3);
            let at = DOOR + DOOR_PANE.with_y(height);
            let t = r.aim(root, at + OUT, at);
            (t.kind, t.entity)
        };
        // The closed pane spans 0.37 to 0.73 above the door's origin.
        let (glass, leaf) = ((InteractKind::Part, Some(pane)), (InteractKind::Hinge, Some(door)));
        assert_eq!(aim_at(&mut r, 0.0, 0.40), glass);
        // Half down: what still shows is glass, what has gone below the closed edge is door.
        assert_eq!(aim_at(&mut r, 0.18, 0.45), glass);
        assert_eq!(aim_at(&mut r, 0.18, 0.28), leaf);
        assert_eq!(aim_at(&mut r, 0.36, 0.20), leaf);
        assert_eq!(aim_at(&mut r, 0.36, 0.55), leaf);
    }

    #[test]
    fn a_door_pane_is_the_door_to_a_hand_and_glass_to_a_screwdriver() {
        let mut r = Rig::new();
        let (door, pane, root) = (r.part("Part_Body_Door_FL"), r.part("Part_Door_Glass_FL"), r.root);
        let at = DOOR + DOOR_PANE;
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "bare hands: {t:?}");
        let tool = r.take_screwdriver();
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(pane)), "{t:?}");
        // Below the window the screwdriver still finds the door.
        let low = DOOR + Vec3::new(-0.05, -0.2, -0.5);
        let t = r.aim(root, low + OUT, low);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");
        r.aim(root, at + OUT, at);
        r.click();
        assert!(!r.installed(pane) && r.installed(door));
        assert_eq!(r.hand(), Some(tool));

        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(pane);
        let t = r.aim(root, at + OUT, at);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(pane));
        assert_eq!(r.app.world().get::<ChildOf>(pane).unwrap().parent(), door);
        // The box of the loose pane is gone: with bare hands the window is the door again.
        assert!(r.app.world().get::<Collider>(pane).is_none());
        let t = r.aim(root, at + OUT, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");

        // A door that is taken off takes its pane along.
        r.loosen(door);
        r.app.world_mut().get_mut::<HingePart>(door).unwrap().is_open = true;
        r.run(200);
        let leaf = Vec3::new(-0.05, -0.2, -0.5);
        r.aim(door, leaf + OUT, leaf);
        r.click();
        assert_eq!(r.hand(), Some(door));
        assert!(r.installed(pane));
        assert_eq!(r.app.world().get::<ChildOf>(pane).unwrap().parent(), door);
    }

    /// The door proxy is two sensors, at the same distance: whichever sorts first, a screwdriver
    /// aimed at the window finds the pane.
    #[test]
    fn a_screwdriver_finds_the_pane_through_both_sensors_of_the_door_proxy() {
        let mut r = Rig::new();
        let (door, pane, root) = (r.part("Part_Body_Door_FL"), r.part("Part_Door_Glass_FL"), r.root);
        r.take_screwdriver();
        for up in [-0.12, 0.0, 0.12] {
            for along in [-0.18, 0.0, 0.18] {
                let at = DOOR + DOOR_PANE + Vec3::new(0.0, up, along);
                for eye in [at + OUT, at - OUT * 0.5, at + Vec3::new(-0.6, 0.2, -0.4)] {
                    let t = r.aim(root, eye, at);
                    assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(pane)), "{at} from {eye}: {t:?}");
                }
            }
        }
        let low = DOOR + Vec3::new(-0.05, -0.2, -0.5);
        let t = r.aim(root, low + OUT, low);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(door)), "{t:?}");
    }

    #[test]
    fn the_table_prompt_offers_the_other_position() {
        let mut r = Rig::new();
        let (table, root) = (r.part("Part_Body_FoldingTable"), r.root);
        let t = r.aim(root, CARGO_EYE, TABLE + Vec3::new(0.1, 0.049, -0.14));
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(table)), "{t:?}");
        assert_eq!(t.actions, [Msg::from(LocKey::HoverActionFoldTable)]);
        r.click();
        r.run(150);
        assert!(r.app.world().get::<HingePart>(table).unwrap().is_open);
        // Folded, it hangs below its hinge.
        let t = r.aim(root, CARGO_EYE, TABLE + Vec3::new(0.1, -0.14, -0.049));
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(table)), "{t:?}");
        assert_eq!(t.actions, [Msg::from(LocKey::HoverActionRaiseTable)]);
        r.click();
        r.run(150);
        assert!(!r.app.world().get::<HingePart>(table).unwrap().is_open);
    }

    #[test]
    fn the_table_and_the_partition_hide_the_cab_from_the_cargo_bay() {
        let mut r = Rig::with_cab();
        let [table, seat, latch] =
            ["Part_Body_FoldingTable", "Part_Body_Seat_Driver", "Part_Doghouse_Latch_2"].map(|n| r.part(n));
        let root = r.root;
        for eye in [CARGO_EYE, Vec3::new(0.0, 2.0, -0.3), Vec3::new(0.3, 1.85, -0.5), Vec3::new(-0.3, 1.85, -0.4)] {
            for x in [-0.25, -0.1, 0.0, 0.1, 0.25] {
                for z in [0.34, 0.42, 0.5, 0.58] {
                    let t = r.aim(root, eye, Vec3::new(x, 1.26, z));
                    assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(table)), "x {x} z {z} from {eye}: {t:?}");
                }
            }
        }
        // Crouched, looking up at the underside: the seat back is beyond the table.
        let t = r.aim(root, Vec3::new(-0.1, 1.1, 0.0), Vec3::new(0.25, 1.245, 0.45));
        assert_eq!(t.entity, Some(table), "from below: {t:?}");
        // Below the top of the partition the latch and the seat are out of reach from the bay.
        for at in [LATCH, SEAT + Vec3::new(0.0, 0.2, -0.1)] {
            let t = r.aim(root, Vec3::new(0.2, 1.6, -0.2), at);
            assert!(t.entity != Some(seat) && t.entity != Some(latch), "through the partition at {at}: {t:?}");
        }
        // Over its top the seat is in reach, and in the cab and outside nothing has changed.
        let back = SEAT + Vec3::new(0.0, 0.72, -0.1);
        assert_eq!(r.aim(root, Vec3::new(0.5, 1.75, -0.2), back).entity, Some(seat));
        assert_eq!(r.aim(root, Vec3::new(0.0, 1.6, 1.1), LATCH).entity, Some(latch));
        assert_eq!(r.aim(root, Vec3::new(1.6, 1.6, 0.3), SEAT + Vec3::Y * 0.5).entity, Some(seat));
    }

    #[test]
    fn the_glovebox_lid_and_the_grab_handle_are_picked_where_they_are() {
        let mut r = Rig::new();
        let (lid, handle, root) = (r.part("Part_Body_GloveboxLid"), r.part("Part_Body_GrabHandle"), r.root);
        // Level with the top of the lid: from higher up the handle covers that edge.
        let eye = Vec3::new(-0.45, 1.29, 1.1);
        let lid_top_to_bottom = |r: &mut Rig| {
            for up in [0.01, 0.075, 0.14] {
                // The left screw of the lid has the bottom corner to itself.
                for along in [-0.23, 0.0, 0.23].into_iter().filter(|x| up > 0.05 || *x > -0.2) {
                    let t = r.aim(root, eye, GLOVEBOX + Vec3::new(along, up, -0.03));
                    assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(lid)), "{up} {along}: {t:?}");
                }
            }
            let t = r.aim(root, eye, GLOVEBOX + Vec3::new(0.0, -0.03, -0.03));
            assert_ne!(t.entity, Some(lid), "below the hinge: {t:?}");
        };
        lid_top_to_bottom(&mut r);
        for along in [-0.18, 0.0, 0.18] {
            let t = r.aim(root, eye, GRAB_HANDLE + Vec3::new(along, 0.0, -0.06));
            assert_eq!(t.entity, Some(handle), "{along}: {t:?}");
        }
        // Taken off and put back, the lid is still picked over its whole face.
        r.loosen(lid);
        lid_top_to_bottom(&mut r);
        r.aim(root, eye, GLOVEBOX + Vec3::new(0.0, 0.075, -0.03));
        r.click();
        assert_eq!(r.hand(), Some(lid));
        r.run(20);
        let t = r.aim(root, eye, GLOVEBOX + Vec3::new(0.0, 0.01, -0.01));
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(lid));
        r.run(20);
        lid_top_to_bottom(&mut r);
    }

    /// Looks away from everything and puts down what is in the hand.
    fn put_down(r: &mut Rig) {
        r.aim(r.root, Vec3::new(-9.0, 1.5, -6.0), Vec3::new(-12.0, 1.5, -6.0));
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyQ);
        r.run(3);
        assert!(r.hand().is_none());
    }

    fn hold(r: &mut Rig, kind: Option<WorkshopKind>) {
        let tool = kind.map(|kind| {
            let tool = PhysicalItem {
                label: "Tool".to_owned(),
                kind,
                weight_kg: 0.2,
                volume_l: 0.2,
                size: ItemSizeClass::Small,
                stowed_in: None,
                hung_on: None,
            };
            r.app.world_mut().spawn((tool, Transform::IDENTITY, Visibility::default())).id()
        });
        r.app.world_mut().resource_mut::<HandsState>().main_hand = tool;
    }

    fn set_bolts(r: &mut Rig, part: Entity, tightness: f32) {
        for b in r.app.world().get::<DetachablePart>(part).unwrap().required_bolts.clone() {
            r.app.world_mut().get_mut::<BoltSocket>(b).unwrap().tightness = tightness;
        }
    }

    const SIDE: Vec3 = Vec3::new(-1.2, 0.0, 0.0);
    const ABOVE: Vec3 = Vec3::new(-0.3, 1.0, 0.0);
    const BELOW: Vec3 = Vec3::new(-0.3, -0.8, 0.0);

    #[test]
    fn a_gear_is_out_of_reach_until_the_top_cover_is_off() {
        let mut r = Rig::with_mechanicals();
        let (cover, gear, root) = (r.part("Part_Drive_Gearbox_TopCover"), r.part("Part_Drive_Gear_4th"), r.root);
        // Through where the case walls are: it has no collider to stop the ray.
        let t = r.aim(root, GEAR + SIDE, GEAR);
        assert_ne!(t.entity, Some(gear), "a gear through the closed case: {t:?}");
        r.aim(root, GEAR + ABOVE + Vec3::Y * 0.12, GEAR + Vec3::Y * 0.12);
        r.click();
        assert_eq!(r.hand(), Some(cover));
        put_down(&mut r);
        let t = r.aim(root, GEAR + SIDE, GEAR);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(gear)), "{t:?}");
        r.click();
        assert_eq!(r.hand(), Some(gear));
        // Back in from above, through the larger socket left by the cover.
        let t = r.aim(root, GEAR + ABOVE, GEAR);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(gear));
    }

    #[test]
    fn the_spare_is_one_wheel_and_goes_onto_a_bare_hub() {
        let mut r = Rig::with_mechanicals();
        let (spare, tyre, hub, root) = (
            r.part("Part_Wheel_Spare"),
            r.part("Part_Wheel_Tire_Spare"),
            r.part("Part_Wheel_Rim_FL"),
            r.root,
        );
        let nut = r.app.world().get::<DetachablePart>(hub).unwrap().required_bolts[0];
        r.loosen(hub);
        r.aim(root, HUB + SIDE + Vec3::Y * 0.3, HUB + Vec3::Y * 0.12);
        r.click();
        assert_eq!(r.hand(), Some(hub));
        put_down(&mut r);
        assert_eq!(r.app.world().get::<Visibility>(nut), Some(&Visibility::Hidden));
        // Aimed at its tyre, far outside the rim.
        r.app.world_mut().entity_mut(spare).insert(TireState { installed: false, ..default() });
        r.app.world_mut().entity_mut(hub).insert(TireState { punctured: true, pressure_bar: 0.0, ..default() });
        let at = SPARE + Vec3::new(0.0, 0.0, 0.30);
        let t = r.aim(root, at + ABOVE, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(spare)), "{t:?}");
        r.click();
        assert_eq!(r.hand(), Some(spare));
        assert!(r.installed(tyre));
        assert_eq!(r.app.world().get::<ChildOf>(tyre).unwrap().parent(), spare);
        let lay = r.global(hub).translation;
        let t = r.aim(root, HUB + SIDE, HUB);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        r.run(5);
        assert!(r.hand().is_none() && r.installed(hub) && !r.installed(spare));
        assert!(r.app.world().get::<PhysicalItem>(hub).is_none(), "the wheel on the hub is no loose item");
        assert_eq!(r.app.world().get::<BoltSocket>(nut).unwrap().tightness, 0.0);
        assert_eq!(r.app.world().get::<Visibility>(nut), Some(&Visibility::Inherited));
        // The flat one is not mended: it lies where the good one's rim lay, as the new spare.
        let state = |e| r.app.world().get::<TireState>(e).unwrap().clone();
        assert!(!state(hub).punctured && state(hub).pressure_bar == 2.2);
        assert!(state(spare).punctured && state(spare).pressure_bar == 0.0);
        assert!(r.app.world().get::<PhysicalItem>(spare).is_some());
        assert!(r.global(spare).translation.xz().distance(lay.xz()) < 0.2, "{} {lay}", r.global(spare).translation);
    }

    #[test]
    fn a_pedal_is_picked_but_stays_on_its_bracket() {
        let mut r = Rig::with_mechanicals();
        let (pedal, root) = (r.part("Part_Pedal_Brake"), r.root);
        let t = r.aim(root, PEDAL + OUT, PEDAL);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(pedal)), "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(pedal));
    }

    #[test]
    fn a_slack_drain_plug_comes_out_and_goes_back() {
        let mut r = Rig::with_mechanicals();
        let (plug, root) = (r.part("Part_UMZ417_DrainPlug"), r.root);
        let bolt = PLUG - Vec3::Y * 0.01;
        // A 19 mm wrench slips on it; a ratchet with its 17 mm socket draws it.
        let socket = {
            let mut q = r.app.world_mut().query::<(Entity, &BoltSocket)>();
            q.iter(r.app.world()).find(|(_, b)| b.name.contains("DrainPlug")).unwrap().0
        };
        let tightness = |r: &Rig| r.app.world().get::<BoltSocket>(socket).unwrap().tightness;
        for (kind, left) in [(WorkshopKind::Wrench(19), 1.0), (WorkshopKind::Ratchet(Some(17)), 0.75)] {
            hold(&mut r, Some(kind));
            r.aim(root, bolt + BELOW, bolt);
            r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
            r.click();
            r.run(30);
            assert_eq!(tightness(&r), left, "{kind:?}");
        }
        set_bolts(&mut r, plug, 1.0);
        hold(&mut r, Some(WorkshopKind::Wrench(17)));
        let t = r.aim(root, bolt + BELOW, bolt);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
        set_bolts(&mut r, plug, 0.0);
        // With the wrench the slack bolt can still be turned back.
        let t = r.aim(root, bolt + BELOW, bolt);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
        hold(&mut r, None);
        let t = r.aim(root, bolt + BELOW, bolt);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(plug)), "{t:?}");
        // A slack bolt with nothing but itself under the crosshair stays a target.
        let lone = bolt - Vec3::Y * 0.03;
        let t = r.aim(root, lone + Vec3::Z, lone);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
        r.aim(root, bolt + BELOW, bolt);
        r.click();
        assert_eq!(r.hand(), Some(plug));
        let t = r.aim(root, bolt + BELOW, bolt);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(plug));
    }

    #[test]
    fn a_radiator_hose_needs_its_clamps_undone() {
        let mut r = Rig::with_mechanicals();
        let (hose, root) = (r.part("Part_UMZ417_RadiatorHose_Upper"), r.root);
        let clamps = r.app.world().get::<DetachablePart>(hose).unwrap().required_bolts.clone();
        assert_eq!(clamps.len(), 2);
        assert!(clamps.iter().all(|&c| r.app.world().get::<BoltSocket>(c).unwrap().is_hose_clamp));
        let t = r.aim(root, HOSE + SIDE, HOSE);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(hose)), "{t:?}");
        r.click();
        assert!(r.installed(hose) && r.hand().is_none(), "the hose came off with its clamps tight");
        hold(&mut r, Some(WorkshopKind::Screwdriver));
        let end = HOSE + Vec3::Z * 0.13;
        let t = r.aim(root, end + SIDE, end);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
        assert_eq!(t.tool, Some(ToolReq::Screwdriver), "{t:?}");
        set_bolts(&mut r, hose, 0.0);
        hold(&mut r, None);
        let t = r.aim(root, end + SIDE, end);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(hose)), "{t:?}");
        r.click();
        assert_eq!(r.hand(), Some(hose));
        assert!(clamps.iter().all(|&c| r.app.world().get::<Visibility>(c) == Some(&Visibility::Hidden)));
        let t = r.aim(root, HOSE + SIDE, HOSE);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand().is_none() && r.installed(hose));
        for &c in &clamps {
            assert_eq!(r.app.world().get::<Visibility>(c), Some(&Visibility::Inherited));
            assert_eq!(r.app.world().get::<BoltSocket>(c).unwrap().tightness, 0.0);
        }
        hold(&mut r, Some(WorkshopKind::Screwdriver));
        let t = r.aim(root, end + SIDE, end);
        assert_eq!(t.kind, InteractKind::Bolt, "{t:?}");
    }

    /// Nodes of module 06 and the jack files as the glTF loader delivers them, without gravity.
    /// The mesh sizes are not the ones the items are laid out with: a tyre and a plug authored
    /// upright, a pump of another height. Returns an entity at the origin to aim from.
    fn add_workshop(r: &mut Rig) -> Entity {
        r.app
            .register_type::<Aabb>()
            .insert_resource(Gravity(Vec3::ZERO))
            .add_systems(Update, crate::bukhanka::fluids::update_fluid_levels);
        let mut scene = World::new();
        let top = scene.spawn((Transform::IDENTITY, Visibility::default())).id();
        let mut node = |name: &str, tf: Transform, parent: Entity| {
            scene.spawn((Name::new(name.to_owned()), tf, Visibility::default(), ChildOf(parent))).id()
        };
        let mut meshed = Vec::new();
        let mut item = |node: &mut dyn FnMut(&str, Transform, Entity) -> Entity, name: &str, size: Vec3| {
            let item = node(name, Transform::IDENTITY, top);
            meshed.push((node(&format!("{name}.Mat"), Transform::IDENTITY, item), size));
            item
        };
        let pump = item(&mut node, "Item_FootPump", Vec3::new(0.12, 0.16, 0.30));
        item(&mut node, "Item_Spare_Tire_Summer", Vec3::new(0.23, 0.744, 0.744));
        item(&mut node, "Item_Spare_Chains", Vec3::new(0.45, 0.20, 0.45));
        item(&mut node, "Item_Spare_SparkPlug", Vec3::new(0.066, 0.041, 0.02));
        for (jack, suffix) in [("Tool_BottleJack", ""), ("Tool_BottleJack_5T", "_5T")] {
            let body = item(&mut node, jack, Vec3::splat(0.18));
            node(&format!("Part_Jack_Piston{suffix}"), Transform::from_xyz(0.0, 0.11, 0.0), body);
            node(&format!("Part_Jack_Sleeve{suffix}"), Transform::from_xyz(0.0, 0.10, 0.0), body);
        }
        for container in ["Tool_OilDrainPan", "Item_Canister_Coolant_5L"] {
            let body = item(&mut node, container, Vec3::splat(0.2));
            node(&format!("Part_FluidLevel_{container}"), Transform::from_xyz(0.0, 0.01, 0.0), body);
        }
        // A proxy bigger than the pump: it must not count towards its size.
        let proxy = node("Col_Item_FootPump", Transform::IDENTITY, pump);
        meshed.push((node("Col_Item_FootPump", Transform::IDENTITY, proxy), Vec3::ONE));
        for (ent, size) in meshed {
            scene.entity_mut(ent).insert(Aabb::from_min_max(size * -0.5, size * 0.5));
        }
        let scene = r.app.world_mut().resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));
        let world = r.app.world_mut();
        world.spawn((
            ModuleSceneRoot { module: VehicleModule::ToolsWorkshop, parsed: false },
            WorldAssetRoot(scene),
            Transform::IDENTITY,
            Visibility::default(),
        ));
        let origin = world.spawn(Transform::IDENTITY).id();
        r.run(5);
        origin
    }

    fn named(r: &mut Rig, name: &str) -> Entity {
        let mut q = r.app.world_mut().query::<(Entity, &Name)>();
        q.iter(r.app.world())
            .find(|(_, n)| n.as_str() == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .0
    }

    /// Picks up a loose item by clicking it from above.
    fn take(r: &mut Rig, origin: Entity, item: Entity) {
        let at = r.global(item).translation;
        let t = r.aim(origin, at + Vec3::new(-0.3, 1.0, 0.0), at);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(item)), "{t:?}");
        r.click();
        assert_eq!(r.hand(), Some(item));
    }

    /// The toolbox with its lid and slots, the backpack with its flap and slots, and things to
    /// pack, as the workshop scene names them. They float where they are put.
    fn add_storage(r: &mut Rig) -> Entity {
        r.app
            .register_type::<Aabb>()
            .register_type::<Mesh3d>()
            .insert_resource(Gravity(Vec3::ZERO));
        let mut mesh = |size: Vec3| {
            let shape = Mesh::from(Cuboid::from_size(size));
            r.app.world_mut().resource_mut::<Assets<Mesh>>().add(shape)
        };
        let mut scene = World::new();
        let top = scene.spawn((Transform::IDENTITY, Visibility::default())).id();
        let node = |scene: &mut World, name: &str, tf: Transform, parent: Entity| {
            scene.spawn((Name::new(name.to_owned()), tf, Visibility::default(), ChildOf(parent))).id()
        };
        let mut slab = |scene: &mut World, node: Entity, name: &str, at: Vec3, size: Vec3| {
            let part = scene
                .spawn((Name::new(name.to_owned()), Transform::from_translation(at), Visibility::default(), ChildOf(node)))
                .id();
            let (lo, hi) = (size * -0.5, size * 0.5);
            scene.entity_mut(part).insert((Aabb::from_min_max(lo, hi), Mesh3d(mesh(size))));
        };
        let v = Vec3::new;

        let toolbox = node(&mut scene, "Tool_Toolbox_Metal", Transform::from_xyz(-3.0, 1.0, 3.0), top);
        slab(&mut scene, toolbox, "Tool_Toolbox_Metal.Red", v(0.0, 0.09, 0.0), v(0.48, 0.18, 0.249));
        let lid = node(&mut scene, "Part_Toolbox_Lid", Transform::from_xyz(0.0, 0.175, -0.115), toolbox);
        let col = node(&mut scene, "Col_Toolbox_Lid", Transform::IDENTITY, lid);
        slab(&mut scene, col, "Col_Toolbox_Lid.Mat", v(0.0, 0.0545, 0.115), v(0.486, 0.109, 0.236));
        for n in 0..8 {
            let lane = n < 4;
            let at = if lane {
                v(-0.006, 0.033, 0.075 - 0.05 * n as f32)
            } else {
                v(0.15 + 0.055 * ((n - 4) / 2) as f32, 0.114, if n % 2 == 0 { 0.052 } else { -0.052 })
            };
            let turn = Quat::from_rotation_y(if lane { FRAC_PI_2 } else { 0.0 });
            let name = format!("Anchor_Slot_Toolbox_{:02}", n + 1);
            node(&mut scene, &name, Transform::from_translation(at).with_rotation(turn), toolbox);
        }

        let bag = node(&mut scene, "Item_Backpack_Canvas", Transform::from_xyz(-4.5, 1.0, 3.0), top);
        slab(&mut scene, bag, "Item_Backpack_Canvas.Canvas", v(0.0, 0.2215, 0.0), v(0.366, 0.443, 0.283));
        let flap = node(&mut scene, "Part_Backpack_Flap", Transform::from_xyz(0.0, 0.405, -0.085), bag);
        let col = node(&mut scene, "Col_Backpack_Flap", Transform::IDENTITY, flap);
        slab(&mut scene, col, "Col_Backpack_Flap.Mat", v(0.0, -0.0585, 0.1025), v(0.355, 0.195, 0.216));
        for n in 0..10 {
            let at = v(-0.119 + 0.0595 * (n % 5) as f32, 0.2, if n < 5 { 0.056 } else { 0.019 });
            let name = format!("Anchor_Slot_Backpack_{:02}", n + 1);
            node(&mut scene, &name, Transform::from_translation(at).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), bag);
        }

        for (name, x, size) in [
            ("Tool_Wrench_13mm", -2.0, v(0.03, 0.02, 0.18)),
            ("Tool_Socket_13mm", -1.4, v(0.03, 0.03, 0.03)),
            ("Tool_Hammer", -0.8, v(0.15, 0.03, 0.33)),
        ] {
            let tool = node(&mut scene, name, Transform::from_xyz(x, 1.0, 3.0), top);
            slab(&mut scene, tool, &format!("{name}.Steel"), Vec3::ZERO, size);
        }

        let scene = r.app.world_mut().resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));
        let world = r.app.world_mut();
        world.spawn((
            ModuleSceneRoot { module: VehicleModule::ToolsWorkshop, parsed: false },
            WorldAssetRoot(scene),
            Transform::IDENTITY,
            Visibility::default(),
        ));
        let origin = world.spawn(Transform::IDENTITY).id();
        r.run(5);
        origin
    }

    fn press(r: &mut Rig, key: KeyCode) {
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        r.run(3);
    }

    /// Aims at a point of a thing from above and in front of it.
    fn look_at(r: &mut Rig, thing: Entity, local: Vec3) -> InteractionTarget {
        r.aim(thing, local + Vec3::new(0.0, 0.7, 0.6), local)
    }

    fn switched_off(r: &Rig, e: Entity) -> bool {
        r.app.world().get::<ColliderDisabled>(e).is_some()
    }

    fn inside(r: &Rig, thing: Entity, container: Entity) -> bool {
        r.app.world().get::<ChildOf>(thing).is_some_and(|c| c.parent() == container)
    }

    #[test]
    fn the_toolbox_opens_by_its_lid_and_holds_what_is_put_in_its_slots() {
        let mut r = Rig::new();
        let origin = add_storage(&mut r);
        let [toolbox, lid, wrench, socket] =
            ["Tool_Toolbox_Metal", "Part_Toolbox_Lid", "Tool_Wrench_13mm", "Tool_Socket_13mm"].map(|n| named(&mut r, n));
        let slot = |r: &Rig, n: usize| r.app.world().get::<StorageContainer>(toolbox).unwrap().slots[n];
        take(&mut r, origin, wrench);

        // Shut, the top of the box is its lid and the side of it the box.
        let (top, side) = (Vec3::new(0.0, 0.28, 0.0), Vec3::new(0.0, 0.09, 0.12));
        let t = look_at(&mut r, toolbox, top);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(lid)), "{t:?}");
        let t = r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), side);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(toolbox)), "{t:?}");

        press(&mut r, KeyCode::KeyF);
        assert_eq!(r.hand(), Some(wrench), "nothing goes into a shut box");
        look_at(&mut r, toolbox, top);
        r.click();
        assert!(r.app.world().get::<HingePart>(lid).unwrap().is_open);
        r.run(90);
        r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), side);
        press(&mut r, KeyCode::KeyF);
        assert_eq!(r.hand(), None);
        assert!(inside(&r, wrench, toolbox));
        assert!(r.app.world().get::<Transform>(wrench).unwrap().translation.distance(slot(&r, 0).translation) < 1e-4);
        assert!(r.app.world().get::<RigidBody>(wrench).is_none() && switched_off(&r, wrench));
        assert_eq!(r.app.world().get::<Visibility>(wrench), Some(&Visibility::Inherited));
        // Looked at straight down into the open box, what lies there does not take the crosshair.
        let t = r.aim(toolbox, Vec3::new(-0.006, 0.8, 0.09), Vec3::new(-0.006, 0.033, 0.075));
        assert_ne!(t.entity, Some(wrench), "{t:?}");

        // A socket goes into the tray.
        take(&mut r, origin, socket);
        look_at(&mut r, toolbox, side);
        press(&mut r, KeyCode::KeyF);
        assert!(r.app.world().get::<Transform>(socket).unwrap().translation.distance(slot(&r, 4).translation) < 1e-4);

        // The last one in comes out first, a thing of its own again.
        r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), side);
        press(&mut r, KeyCode::KeyF);
        assert_eq!(r.hand(), Some(socket));
        assert!(!inside(&r, socket, toolbox) && !switched_off(&r, socket));
        assert!(r.app.world().get::<RigidBody>(socket).is_some());
        put_down(&mut r);
        r.run(5);
        let at = r.global(socket).translation;
        let t = r.aim(origin, at + Vec3::new(0.0, 0.6, 0.5), at);
        assert_eq!(t.entity, Some(socket), "{t:?}");

        // The box goes where it is carried, with what is in it.
        r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), side);
        r.click();
        assert_eq!(r.hand(), Some(toolbox));
        r.aim(origin, Vec3::new(-6.0, 1.6, -4.0), Vec3::new(-9.0, 1.6, -4.0));
        r.run(3);
        let held = r.global(toolbox);
        assert!(r.global(wrench).translation.distance(held.transform_point(slot(&r, 0).translation)) < 0.01);
        assert!(r.app.world().resource::<HandsState>().held_kg > 5.3, "the wrench weighs in the hand");
    }

    #[test]
    fn a_toolbox_full_of_tools_rides_in_the_van_and_stays_packed() {
        let mut r = Rig::new();
        let origin = add_storage(&mut r);
        let [toolbox, lid, wrench] = ["Tool_Toolbox_Metal", "Part_Toolbox_Lid", "Tool_Wrench_13mm"].map(|n| named(&mut r, n));
        r.app.world_mut().get_mut::<HingePart>(lid).unwrap().is_open = true;
        take(&mut r, origin, wrench);
        r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), Vec3::new(0.0, 0.09, 0.12));
        press(&mut r, KeyCode::KeyF);
        assert!(inside(&r, wrench, toolbox));

        // Set down on the floor of the bay, it becomes the van's cargo.
        let van = r.global(r.root);
        let at = van.transform_point(Vec3::new(0.0, layout::FLOOR_Y + 0.005, -0.9));
        r.app.world_mut().get_mut::<Position>(toolbox).unwrap().0 = at;
        r.app.world_mut().get_mut::<Rotation>(toolbox).unwrap().0 = van.rotation;
        r.run(120);
        assert!(r.app.world().get::<CargoLocked>(toolbox).is_some());
        r.move_van();
        assert!(inside(&r, wrench, toolbox) && switched_off(&r, wrench));

        // F at the box near the driver's seat packs and unpacks, it does not sit the player down.
        let t = r.aim(toolbox, Vec3::new(0.0, 0.8, -0.7), Vec3::new(0.0, 0.09, -0.1));
        assert!(t.entity.is_some(), "{t:?}");
        press(&mut r, KeyCode::KeyF);
        assert_eq!(r.hand(), Some(wrench), "{t:?}");
        assert!(!r.app.world().resource::<EngineSimState>().driving_mode);
        assert!(!switched_off(&r, wrench));
    }

    #[test]
    fn the_pump_and_the_spares_are_loose_items_that_lie_on_their_broad_side() {
        let mut r = Rig::new();
        add_workshop(&mut r);
        let [pump, tyre, plug] = ["Item_FootPump", "Item_Spare_Tire_Summer", "Item_Spare_SparkPlug"].map(|n| named(&mut r, n));
        let w = r.app.world();
        let item = |e| w.get::<PhysicalItem>(e).unwrap().clone();
        assert_eq!((item(pump).kind, item(pump).weight_kg), (WorkshopKind::FootPump, 1.8));
        assert!(w.get::<FootPumpProp>(pump).is_some());
        let at = w.get::<Transform>(pump).unwrap();
        assert!((at.translation.y - 0.085).abs() < 1e-3, "the pump stands at {}", at.translation);
        assert!(at.rotation.abs_diff_eq(Quat::from_rotation_y(0.5), 1e-4));
        for (e, label, thin_axis, half) in
            [(tyre, "Summer Tyre", Vec3::X, 0.115), (plug, "Spare Spark Plug", Vec3::Z, 0.02)]
        {
            assert_eq!((item(e).kind, item(e).label.as_str()), (WorkshopKind::Spare, label));
            assert!(w.get::<DetachablePart>(e).is_none(), "{label} is a vehicle part");
            let at = w.get::<Transform>(e).unwrap();
            assert!((at.rotation * thin_axis).y.abs() > 0.999, "{label} stands on edge");
            let shelf = crate::bukhanka::shelf_items::SHELF_ITEMS.iter().find(|i| i.label == label).unwrap();
            assert!((at.translation.y - shelf.rests_on.y - half - 0.005).abs() < 1e-3, "{label} at {}", at.translation);
        }
    }

    #[test]
    fn the_pump_from_the_glb_patches_and_inflates_a_tyre() {
        let mut r = Rig::with_mechanicals();
        let (hub, root) = (r.part("Part_Wheel_Rim_FL"), r.root);
        r.app.world_mut().entity_mut(hub).insert(TireState {
            punctured: true,
            leak_rate_bar_s: 0.26,
            pressure_bar: 0.3,
            ..default()
        });
        let origin = add_workshop(&mut r);
        let pump = named(&mut r, "Item_FootPump");
        take(&mut r, origin, pump);
        // Beside the lug nut in the middle of the test hub.
        let face = HUB + Vec3::new(0.0, 0.14, 0.12);
        let t = r.aim(root, face + SIDE, face);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(hub)), "{t:?}");
        let tyre = |r: &Rig| {
            let t = r.app.world().get::<TireState>(hub).unwrap();
            (t.punctured, t.pressure_bar)
        };
        r.click();
        assert!(!tyre(&r).0 && (tyre(&r).1 - 0.85).abs() < 1e-4, "{:?}", tyre(&r));
        r.click();
        assert!((tyre(&r).1 - 1.30).abs() < 1e-4, "{:?}", tyre(&r));
        assert!(r.installed(hub) && r.hand() == Some(pump));
    }

    #[test]
    fn a_spare_tyre_off_the_floor_does_not_go_on_a_hub() {
        let mut r = Rig::with_mechanicals();
        let (hub, spare_wheel, root) = (r.part("Part_Wheel_Rim_FL"), r.part("Part_Wheel_Spare"), r.root);
        let origin = add_workshop(&mut r);
        r.loosen(hub);
        r.aim(root, HUB + SIDE + Vec3::Y * 0.3, HUB + Vec3::Y * 0.12);
        r.click();
        assert_eq!(r.hand(), Some(hub));
        put_down(&mut r);
        let tyre = named(&mut r, "Item_Spare_Tire_Summer");
        take(&mut r, origin, tyre);
        let t = r.aim(root, HUB + SIDE, HUB);
        assert_ne!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.hand() == Some(tyre) && !r.installed(hub));
        // Nor does it take the place of the van's own spare wheel.
        r.aim(root, SPARE + ABOVE, SPARE);
        r.click();
        assert!(r.hand() == Some(tyre) && r.installed(spare_wheel));
        put_down(&mut r);
        let rot = r.app.world().get::<Transform>(tyre).unwrap().rotation;
        assert!((rot * Vec3::X).y.abs() > 0.99, "put down on its edge");
        assert!(r.app.world().get::<DetachablePart>(tyre).is_none());
    }

    #[test]
    fn a_tyre_comes_off_a_loose_wheel_only_and_goes_back_on() {
        let mut r = Rig::with_mechanicals();
        let (spare, tyre, root) = (r.part("Part_Wheel_Spare"), r.part("Part_Wheel_Tire_Spare"), r.root);
        let shift_click = |r: &mut Rig| {
            r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
            r.click();
        };
        // On its carrier the wheel keeps its tyre, whatever is pressed: it comes off whole.
        let on_tyre = SPARE + Vec3::new(0.0, 0.0, 0.30);
        r.aim(root, on_tyre + ABOVE, on_tyre);
        shift_click(&mut r);
        assert_eq!(r.hand(), Some(spare));
        put_down(&mut r);
        let both = r.app.world().get::<PhysicalItem>(spare).unwrap().weight_kg;
        let aim_at_wheel = |r: &mut Rig| {
            let at = r.global(spare).translation;
            let origin = r.root;
            let local = r.global(origin).to_matrix().inverse().transform_point3(at);
            r.aim(origin, local + ABOVE, local)
        };
        let t = aim_at_wheel(&mut r);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(spare)), "{t:?}");
        shift_click(&mut r);
        r.run(3);
        assert_eq!(r.hand(), Some(tyre));
        assert!(!r.installed(tyre) && r.app.world().get::<ChildOf>(tyre).is_none());
        let rim_alone = r.app.world().get::<PhysicalItem>(spare).unwrap().weight_kg;
        assert!((both - rim_alone - 15.0).abs() < 0.01, "{both} kg with the tyre, {rim_alone} kg without");
        aim_at_wheel(&mut r);
        r.click();
        r.run(3);
        assert!(r.hand().is_none() && r.installed(tyre));
        assert_eq!(r.app.world().get::<ChildOf>(tyre).unwrap().parent(), spare);
        assert_eq!(r.app.world().get::<PhysicalItem>(spare).unwrap().weight_kg, both);
    }

    #[test]
    fn a_shelf_tyre_goes_onto_a_bare_rim_and_chains_over_it() {
        use crate::bukhanka::tire_physics::{ChainSet, TireCompound, Tyre};
        let mut r = Rig::with_mechanicals();
        let (spare, own, root) = (r.part("Part_Wheel_Spare"), r.part("Part_Wheel_Tire_Spare"), r.root);
        let origin = add_workshop(&mut r);
        r.app.world_mut().entity_mut(spare).insert(TireState { installed: false, tread_wear: 0.6, ..default() });
        let [summer, chains] = ["Item_Spare_Tire_Summer", "Item_Spare_Chains"].map(|n| named(&mut r, n));
        let new = TireState { compound: TireCompound::Summer, tread_wear: 0.0, ..default() }.tyre();
        r.app.world_mut().entity_mut(summer).insert(new);
        r.app.world_mut().entity_mut(chains).insert(ChainSet);
        let shift_click = |r: &mut Rig| {
            r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
            r.click();
        };
        let aim_at_wheel = |r: &mut Rig| {
            let at = r.global(spare).translation;
            let local = r.global(r.root).to_matrix().inverse().transform_point3(at);
            r.aim(r.root, local + ABOVE, local)
        };
        let on_tyre = SPARE + Vec3::new(0.0, 0.0, 0.30);
        r.aim(root, on_tyre + ABOVE, on_tyre);
        r.click();
        put_down(&mut r);
        aim_at_wheel(&mut r);
        shift_click(&mut r);
        r.run(3);
        assert_eq!(r.hand(), Some(own));
        put_down(&mut r);
        // Both were put down in one place: move the tyre aside from its wheel.
        let aside = r.global(spare).translation + Vec3::new(2.0, 0.0, 0.0);
        r.app.world_mut().entity_mut(own).insert((Transform::from_translation(aside), Position(aside)));
        r.run(3);
        let lay = r.global(own).translation;

        take(&mut r, origin, summer);
        aim_at_wheel(&mut r);
        r.click();
        r.run(3);
        assert!(r.hand().is_none() && r.installed(own), "the rim's own tyre is on");
        let wheel = |r: &Rig| r.app.world().get::<TireState>(spare).unwrap().clone();
        assert_eq!(wheel(&r).tyre(), new);
        // What came off is the shelf tyre now, lying where the rim's own tyre lay.
        let old = r.app.world().get::<Tyre>(summer).unwrap();
        assert_eq!((old.compound, old.tread_wear), (TireCompound::Winter, 0.6));
        assert!(r.global(summer).translation.xz().distance(lay.xz()) < 0.2);

        // Their shelf is inside the test van's footprint: bring them out.
        let clear = Vec3::new(-6.0, 1.0, 4.0);
        r.app.world_mut().entity_mut(chains).insert((Transform::from_translation(clear), Position(clear)));
        r.run(3);
        take(&mut r, origin, chains);
        aim_at_wheel(&mut r);
        r.click();
        assert!(r.hand().is_none());
        assert_eq!((wheel(&r).chains, wheel(&r).tread()), (Some(chains), TireCompound::Chains));
        aim_at_wheel(&mut r);
        shift_click(&mut r);
        assert_eq!(r.hand(), Some(chains));
        assert_eq!(wheel(&r).tread(), TireCompound::Summer);
        assert!(r.app.world().get::<ColliderDisabled>(chains).is_none());
    }

    #[test]
    fn a_wheel_nut_turns_with_the_wheel_on_the_ground_and_says_so() {
        let mut r = Rig::with_mechanicals();
        let (hub, root) = (r.part("Part_Wheel_Rim_FL"), r.root);
        let nut = r.app.world().get::<DetachablePart>(hub).unwrap().required_bolts[0];
        hold(&mut r, Some(WorkshopKind::LugWrench));
        let at = HUB + Vec3::new(-0.12, 0.0, 0.0);
        let t = r.aim(root, at + SIDE, at);
        assert_eq!(t.entity, Some(nut), "{t:?}");
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        r.click();
        assert_eq!(r.app.world().get::<BoltSocket>(nut).unwrap().tightness, 0.75);
        let said = r.app.world().resource::<HandsState>().toast.as_ref().map(|m| m.key);
        assert_eq!(said, Some(LocKey::InvWheelOnGround), "{said:?}");
    }

    #[test]
    fn a_jack_sleeve_rises_half_as_far_as_its_piston() {
        let mut r = Rig::new();
        add_workshop(&mut r);
        for (jack, suffix, lift) in [("Tool_BottleJack", "", 0.28), ("Tool_BottleJack_5T", "_5T", 0.38)] {
            let body = named(&mut r, jack);
            let stages = ["Piston", "Sleeve"].map(|s| named(&mut r, &format!("Part_Jack_{s}{suffix}")));
            for h in [lift, 0.0] {
                let mut state = r.app.world_mut().resource_mut::<JackState>();
                state.jacks.iter_mut().find(|j| j.entity == body).unwrap().lift_height = h;
                r.run(2);
                let y = stages.map(|e| r.app.world().get::<Transform>(e).unwrap().translation.y);
                assert!((y[0] - 0.11 - h).abs() < 1e-5 && (y[1] - 0.10 - h * 0.5).abs() < 1e-5, "{jack} {h}: {y:?}");
            }
        }
    }

    #[test]
    fn a_full_pan_is_emptied_into_the_waste_drum_and_nowhere_else() {
        let mut r = Rig::new();
        add_workshop(&mut r);
        let pan = named(&mut r, "Tool_OilDrainPan");
        r.app.world_mut().get_mut::<FluidContainer>(pan).unwrap().liters = 4.0;
        let at = Vec3::new(-8.0, 0.44, 0.0);
        let drum = r.app.world_mut().spawn((
            FluidServicePoint { kind: ServicePointKind::WasteDrum },
            FluidContainer { kind: FluidKind::MotorOil, liters: 0.0, max_liters: 200.0 },
            RigidBody::Static,
            Collider::cylinder(0.29, 0.88),
            Transform::from_translation(at),
        )).id();
        r.run(3);
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(pan);
        let held = |r: &Rig| [pan, drum].map(|e| r.app.world().get::<FluidContainer>(e).unwrap().liters);
        let origin = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default())).id();
        r.run(1);
        // Away from the drum the pan stays level.
        r.aim(origin, at + Vec3::new(0.0, 1.2, 1.0), at + Vec3::new(3.0, 0.0, 0.0));
        hold_button(&mut r, 20);
        assert_eq!(held(&r), [4.0, 0.0]);
        let t = r.aim(origin, at + Vec3::new(0.0, 1.2, 0.7), at + Vec3::Y * 0.2);
        assert_eq!((t.kind, t.entity), (InteractKind::FluidPoint, Some(drum)), "{t:?}");
        hold_button(&mut r, 20);
        let [left, poured] = held(&r);
        assert!(poured > 0.1 && (left + poured - 4.0).abs() < 1e-4, "{left} {poured}");
    }

    /// Holds the button for `frames` frames, then lets it go.
    fn hold_button(r: &mut Rig, frames: usize) {
        r.app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        r.app.update();
        r.app.world_mut().resource_mut::<ButtonInput<MouseButton>>().clear();
        for _ in 0..frames {
            r.app.update();
        }
        r.app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset_all();
        r.run(2);
    }

    #[test]
    fn what_is_poured_goes_in_down_the_outside_or_stays_in_the_can() {
        use crate::bukhanka::fluids::{FluidDroplet, VehicleFluids};
        let mut r = Rig::new();
        add_workshop(&mut r);
        let jug = named(&mut r, "Item_Canister_Coolant_5L");
        let at = Vec3::new(-8.0, 0.5, 0.0);
        let cap = r.app.world_mut().spawn((
            FluidServicePoint { kind: ServicePointKind::RadiatorCap },
            Sensor,
            Collider::sphere(0.13),
            CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
            Transform::from_translation(at),
        )).id();
        let origin = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default())).id();
        r.app.world_mut().resource_mut::<VehicleFluids>().coolant_liters = 9.0;
        r.run(3);
        // The jug, the radiator, and what has fallen beside it.
        let litres = |r: &mut Rig| {
            let held = r.app.world().get::<FluidContainer>(jug).unwrap().liters;
            let inside = r.app.world().resource::<VehicleFluids>().coolant_liters;
            let mut q = r.app.world_mut().query::<&FluidDroplet>();
            let spilt: f32 = q.iter(r.app.world()).map(|d| d.volume_l).sum();
            [held, inside, spilt]
        };
        let pour = |r: &mut Rig, off: f32| {
            r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(jug);
            let t = r.aim(origin, at + Vec3::new(0.0, 0.8, 0.6), at + Vec3::X * off);
            assert_eq!(t.entity, Some(cap), "{t:?}");
            let before = litres(r);
            hold_button(r, 30);
            let after = litres(r);
            assert!((after.iter().sum::<f32>() - before.iter().sum::<f32>()).abs() < 1e-4, "{before:?} {after:?}");
            std::array::from_fn::<f32, 3, _>(|i| after[i] - before[i])
        };
        let [can, inside, spilt] = pour(&mut r, 0.0);
        assert!(can < -0.05 && inside > 0.0, "{can} {inside}");
        assert!((spilt / -can - 0.15).abs() < 1e-3, "without a funnel 15% runs off: {spilt} of {can}");
        // Eight centimetres off the neck, with the cap still named, nothing is tipped.
        assert_eq!(pour(&mut r, 0.08), [0.0; 3]);

        // With the funnel stood in it the same aim is near enough, and nothing is lost.
        hold(&mut r, Some(WorkshopKind::Funnel));
        let funnel = r.hand().unwrap();
        r.aim(origin, at + Vec3::new(0.0, 0.8, 0.6), at);
        r.click();
        assert!(r.hand().is_none());
        assert_eq!(r.app.world().resource::<VehicleFluids>().funnel_at, Some((ServicePointKind::RadiatorCap, funnel)));
        r.run(30);
        let [can, inside, spilt] = pour(&mut r, 0.08);
        assert!(can < -0.05 && (inside + can).abs() < 1e-4 && spilt == 0.0, "{can} {inside} {spilt}");
        // So is its mouth, well over the neck.
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(jug);
        r.aim(origin, at + Vec3::new(0.0, 0.8, 0.6), at + Vec3::new(0.06, 0.11, 0.0));
        let before = litres(&mut r);
        hold_button(&mut r, 30);
        let after = litres(&mut r);
        assert!(after[1] > before[1] && after[2] == before[2], "{before:?} {after:?}");

        // A full radiator takes no more, and nothing leaves the jug.
        r.app.world_mut().resource_mut::<VehicleFluids>().coolant_liters = 12.0;
        assert_eq!(pour(&mut r, 0.0), [0.0; 3]);

        r.app.world_mut().resource_mut::<HandsState>().main_hand = None;
        r.run(30);
        r.aim(origin, at + Vec3::new(0.0, 0.8, 0.6), at);
        r.click();
        assert_eq!(r.hand(), Some(funnel));
        assert_eq!(r.app.world().resource::<VehicleFluids>().funnel_at, None);
    }

    #[test]
    fn a_funnel_drops_out_of_a_filler_that_shuts_and_a_thing_in_a_slick_can_be_picked_up() {
        use crate::bukhanka::fluids::{SpillDecal, puddle_radius, slick_scale};
        let mut r = Rig::new();
        let at = Vec3::new(-8.0, 1.0, 0.0);
        let cap = r.app.world_mut().spawn((
            FluidServicePoint { kind: ServicePointKind::RadiatorCap },
            Sensor,
            Collider::sphere(0.13),
            CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
            Transform::from_translation(at),
        )).id();
        let origin = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default())).id();
        r.run(3);
        hold(&mut r, Some(WorkshopKind::Funnel));
        let funnel = r.hand().unwrap();
        let t = r.aim(origin, at + Vec3::new(0.0, 0.8, 0.6), at);
        assert_eq!(t.entity, Some(cap), "{t:?}");
        r.click();
        assert!(r.app.world().get::<ChildOf>(funnel).is_some());

        // The radiator comes off.
        let radiator = r.app.world_mut().spawn(DetachablePart {
            name: "Part_UMZ417_Radiator".to_owned(),
            module: VehicleModule::EngineUmz417,
            installed: false,
            required_bolts: Vec::new(),
            mass_kg: 10.0,
            mount_parent: None,
            mount_local_tf: Transform::IDENTITY,
        }).id();
        r.app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert("Part_UMZ417_Radiator".to_owned(), radiator);
        r.run(3);
        let world = r.app.world();
        assert_eq!(world.resource::<VehicleFluids>().funnel_at, None);
        assert!(world.get::<ChildOf>(funnel).is_none() && world.get::<RigidBody>(funnel) == Some(&RigidBody::Dynamic));
        assert_eq!(world.get::<PhysicalItem>(funnel).unwrap().stowed_in, None);

        // A wrench lying in a slick is what the crosshair names; the rag still names the slick.
        let floor = Vec3::new(-12.0, 0.0, 0.0);
        let radius = puddle_radius(1.0);
        let slick = r.app.world_mut().spawn((
            SpillDecal { kind: FluidKind::MotorOil, litres: 1.0, radius, aspect: 1.0 },
            Sensor,
            Collider::cylinder(0.54, 0.025),
            CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
            Transform::from_translation(floor + Vec3::Y * 0.01).with_scale(slick_scale(radius, 1.0)),
        )).id();
        r.app.world_mut().resource_mut::<HandsState>().main_hand = None;
        hold(&mut r, Some(WorkshopKind::Wrench(10)));
        let wrench = r.hand().unwrap();
        r.app.world_mut().resource_mut::<HandsState>().main_hand = None;
        r.app.world_mut().entity_mut(wrench).insert((
            RigidBody::Static,
            Collider::cuboid(0.2, 0.02, 0.04),
            CollisionLayers::new(SimLayer::Item, [SimLayer::Player]),
            Transform::from_translation(floor + Vec3::Y * 0.01),
        ));
        r.run(3);
        let eye = floor + Vec3::new(0.0, 1.0, 0.6);
        assert_eq!(r.aim(origin, eye, floor).entity, Some(wrench));
        hold(&mut r, Some(WorkshopKind::Rag));
        assert_eq!(r.aim(origin, eye, floor).entity, Some(slick));
    }

    #[test]
    fn a_rag_held_on_a_slick_takes_it_up_and_is_wrung_into_the_drum() {
        use crate::bukhanka::fluids::{RAG_L, SpillDecal, puddle_radius, slick_scale};
        let mut r = Rig::new();
        let at = Vec3::new(-8.0, 0.0, 0.0);
        let slick = |r: &mut Rig, at: Vec3, litres: f32| {
            let radius = puddle_radius(litres);
            r.app.world_mut().spawn((
                SpillDecal { kind: FluidKind::MotorOil, litres, radius, aspect: 1.0 },
                Sensor,
                Collider::cylinder(0.54, 0.025),
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                Transform::from_translation(at).with_scale(slick_scale(radius, 1.0)),
            )).id()
        };
        let first = slick(&mut r, at, 0.5);
        let origin = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default())).id();
        r.run(3);
        hold(&mut r, Some(WorkshopKind::Rag));
        let rag = r.hand().unwrap();
        r.app.world_mut().entity_mut(rag).insert(FluidContainer { kind: FluidKind::MotorOil, liters: 0.0, max_liters: RAG_L });
        let held = |r: &Rig| r.app.world().get::<FluidContainer>(rag).unwrap().liters;
        let left = |r: &Rig, e: Entity| r.app.world().get::<SpillDecal>(e).map(|s| (s.litres, s.radius));
        let t = r.aim(origin, at + Vec3::new(0.0, 1.3, 0.5), at);
        assert_eq!((t.kind, t.entity), (InteractKind::Spill, Some(first)), "{t:?}");
        // Half a second draws the 28 cm edge in by 12.5.
        hold_button(&mut r, 29);
        let (litres, radius) = left(&r, first).unwrap();
        assert!((puddle_radius(0.5) - radius - 0.125).abs() < 0.015, "{radius}");
        assert!((held(&r) + litres - 0.5).abs() < 1e-5);
        hold_button(&mut r, 90);
        assert!(left(&r, first).is_none() && (held(&r) - 0.5).abs() < 1e-5, "{}", held(&r));

        // It takes a litre and a half and no more.
        let second = slick(&mut r, at + Vec3::X * 2.0, 2.0);
        r.run(3);
        r.aim(origin, at + Vec3::new(2.0, 1.3, 0.5), at + Vec3::X * 2.0);
        hold_button(&mut r, 120);
        assert!((held(&r) - RAG_L).abs() < 1e-5);
        assert!((left(&r, second).unwrap().0 - 1.0).abs() < 1e-5);

        let drum_at = at + Vec3::new(-2.0, 0.44, 0.0);
        let drum = r.app.world_mut().spawn((
            FluidServicePoint { kind: ServicePointKind::WasteDrum },
            FluidContainer { kind: FluidKind::MotorOil, liters: 0.0, max_liters: 200.0 },
            RigidBody::Static,
            Collider::cylinder(0.29, 0.88),
            Transform::from_translation(drum_at),
        )).id();
        r.run(3);
        r.aim(origin, drum_at + Vec3::new(0.0, 1.2, 0.7), drum_at + Vec3::Y * 0.2);
        hold_button(&mut r, 200);
        assert!(held(&r).abs() < 1e-5);
        assert!((r.app.world().get::<FluidContainer>(drum).unwrap().liters - RAG_L).abs() < 1e-5);
    }

    #[test]
    fn a_fluid_surface_stands_as_high_as_its_container_is_full() {
        let mut r = Rig::new();
        add_workshop(&mut r);
        for (container, full) in [("Tool_OilDrainPan", 9.0), ("Item_Canister_Coolant_5L", 5.0)] {
            let body = named(&mut r, container);
            let level = named(&mut r, &format!("Part_FluidLevel_{container}"));
            for liters in [full, full * 0.5, 0.0] {
                r.app.world_mut().get_mut::<FluidContainer>(body).unwrap().liters = liters;
                r.run(2);
                let vis = *r.app.world().get::<Visibility>(level).unwrap();
                if liters == 0.0 {
                    assert_eq!(vis, Visibility::Hidden, "empty {container}");
                } else {
                    let tf = r.app.world().get::<Transform>(level).unwrap();
                    assert_eq!((vis, tf.scale), (Visibility::Inherited, Vec3::new(1.0, liters / full, 1.0)), "{container}");
                    assert_eq!(tf.translation.y, 0.01, "the empty level stays where it was made");
                }
            }
        }
    }

    #[test]
    fn a_wire_end_is_pulled_off_and_pushed_onto_another_terminal() {
        use crate::bukhanka::flexible_wiring::{Harness, HeldCable};
        let mut r = Rig::new();
        let names = ["Conn_Dist_1", "Conn_SparkPlug_1", "Conn_SparkPlug_2"];
        let spots = [0.0, 0.5, 1.0].map(|z| Vec3::new(-8.0, 1.0, z));
        let [dist, one, two] = std::array::from_fn(|i| {
            let conn = r
                .app
                .world_mut()
                .spawn((
                    WiringConnector { name: names[i].to_owned(), circuit: LocKey::Empty },
                    Transform::from_translation(spots[i]),
                    Visibility::default(),
                    Sensor,
                    CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                    Collider::sphere(0.055),
                    ChildOf(r.root),
                ))
                .id();
            r.app.world_mut().resource_mut::<BukhankaRegistry>().connectors_by_name.insert(names[i].to_owned(), conn);
            conn
        });
        r.run(3);
        let look = |r: &mut Rig, i: usize| r.aim(r.root, spots[i] + Vec3::new(-0.8, 0.0, 0.0), spots[i]);
        let harness = |r: &Rig| r.app.world().resource::<Harness>().clone();
        let holding = |r: &Rig| r.app.world().resource::<HeldCable>().held.is_some();

        let t = look(&mut r, 1);
        assert_eq!((t.kind, t.entity), (InteractKind::Connector, Some(one)), "{t:?}");
        r.click();
        assert!(holding(&r) && !harness(&r).made("Conn_Dist_1", "Conn_SparkPlug_1"));

        // Another lead sits on the second plug: the held one is refused and stays in the hand.
        let t = look(&mut r, 2);
        assert_eq!(t.entity, Some(two), "{t:?}");
        r.click();
        assert!(holding(&r));

        // A click on nothing lets go, and the bare terminal is then nothing to aim at.
        r.aim(r.root, Vec3::new(-9.0, 1.5, -6.0), Vec3::new(-12.0, 1.5, -6.0));
        r.click();
        assert!(!holding(&r));
        assert_eq!(harness(&r).loose_count(), 1);
        let t = look(&mut r, 1);
        assert_ne!(t.kind, InteractKind::Connector, "{t:?}");

        // Lead 2 comes off its plug and goes onto the bare one.
        look(&mut r, 2);
        r.click();
        assert!(holding(&r), "nothing pulled off plug 2");
        let t = look(&mut r, 1);
        assert_eq!(t.entity, Some(one), "{t:?}");
        r.click();
        assert!(!holding(&r));
        assert!(!harness(&r).made("Conn_Dist_2", "Conn_SparkPlug_2"));
        // The distributor end of lead 2 is not in this rig, so ask by the plug it is on now.
        assert_eq!(harness(&r).ends_at("Conn_SparkPlug_1").count(), 1);
        assert_eq!(look(&mut r, 0).entity, Some(dist));
    }

    #[test]
    fn a_click_on_the_shelf_buys_one_and_never_on_credit() {
        use crate::bukhanka::orders::OrdersState;
        use crate::bukhanka::shelf_items::{ShopDisplay, SpawnedId};
        let mut r = Rig::new();
        let origin = add_workshop(&mut r);
        r.app.add_systems(Update, crate::bukhanka::shelf_items::stock_shelves);
        r.run(5);
        let display = named(&mut r, "Item_Spare_SparkPlug");
        assert!(r.app.world().get::<ShopDisplay>(display).is_some() && r.app.world().get::<PhysicalItem>(display).is_none());
        let money = |r: &Rig| r.app.world().resource::<OrdersState>().money_uah;
        let bought = |r: &mut Rig| {
            let mut q = r.app.world_mut().query::<(Entity, &SpawnedId, Option<&PhysicalItem>)>();
            q.iter(r.app.world()).map(|(e, id, item)| (e, id.0.clone(), item.is_some())).collect::<Vec<_>>()
        };

        let at = r.global(display).translation;
        let t = r.aim(origin, at + Vec3::new(-0.6, 0.6, 0.0), at);
        assert_eq!((t.kind, t.entity), (InteractKind::ShopItem, Some(display)), "{t:?}");
        assert_eq!(t.info, [LocKey::HoverShopPrice.with(60_i32)], "{t:?}");
        r.click();
        r.run(5);
        assert_eq!(money(&r), 850 - 60, "one click, one charge");
        let new = bought(&mut r);
        assert_eq!(new.len(), 1, "{new:?}");
        assert_eq!((new[0].1.as_str(), new[0].2), ("spawned:sparkplug:1", true));
        assert_eq!(r.app.world().get::<PartCondition>(new[0].0).map(|c| c.condition), Some(1.0));

        // Another one, before the first is moved: it arrives on top of it, not inside it.
        r.aim(origin, at + Vec3::new(-0.6, 0.6, 0.0), at);
        r.click();
        r.run(1);
        let two = bought(&mut r);
        assert_eq!((two.len(), money(&r)), (2, 850 - 120), "{two:?}");
        let (a, b) = (r.global(two[0].0).translation, r.global(two[1].0).translation);
        assert!((a.y - b.y).abs() > 0.2, "{a} {b}");

        r.app.world_mut().resource_mut::<OrdersState>().money_uah = 59;
        r.aim(origin, at + Vec3::new(-0.6, 0.6, 0.0), at);
        r.click();
        r.run(5);
        assert_eq!(money(&r), 59);
        assert_eq!(bought(&mut r).len(), 2);
    }

    #[test]
    fn a_new_filter_goes_into_the_old_ones_place_and_takes_its_name() {
        use crate::bukhanka::gearbox_sim::spawn_assembly_socket;
        let mut r = Rig::new();
        let (root, spot) = (r.root, Vec3::new(-8.0, 1.0, 0.0));
        // The van's own filter, off and lying away, and a socket where it was.
        let lay = Vec3::new(-8.0, 1.0, 3.0);
        let old = r
            .app
            .world_mut()
            .spawn((
                Name::new("Part_UMZ417_FuelFilter"),
                DetachablePart {
                    name: "Part_UMZ417_FuelFilter".to_owned(),
                    module: VehicleModule::EngineUmz417,
                    installed: false,
                    required_bolts: Vec::new(),
                    mass_kg: 0.1,
                    mount_parent: Some(root),
                    mount_local_tf: Transform::from_translation(spot),
                },
                PartCondition { label: "Inline Fuel Filter", condition: 0.2 },
                CenterOfMass(Vec3::new(0.5, 0.0, 0.0)),
                Transform::from_translation(lay),
                Visibility::default(),
            ))
            .id();
        let spare = r
            .app
            .world_mut()
            .spawn((
                Name::new("Item_Spare_FuelFilter"),
                PhysicalItem {
                    label: "Spare Fuel Filter".to_owned(),
                    kind: WorkshopKind::Spare,
                    weight_kg: 0.5,
                    volume_l: 0.3,
                    size: ItemSizeClass::Small,
                    stowed_in: None,
                    hung_on: None,
                },
                PartCondition { label: "Spare Fuel Filter", condition: 1.0 },
                Transform::IDENTITY,
                Visibility::default(),
            ))
            .id();
        spawn_assembly_socket(
            &mut r.app.world_mut().commands(),
            old,
            "Part_UMZ417_FuelFilter".to_owned(),
            Some(root),
            Transform::from_translation(spot),
        );
        r.app.world_mut().flush();
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(spare);
        r.run(3);
        let t = r.aim(root, spot + Vec3::new(-0.8, 0.2, 0.0), spot);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        r.run(3);
        assert!(r.hand().is_none() && r.installed(old), "the van's filter is back on its mount");
        let cond = |e| r.app.world().get::<PartCondition>(e).unwrap().condition;
        assert_eq!((cond(old), cond(spare)), (1.0, 0.2), "with the new one's condition");
        let left = r.global(spare).translation;
        let middle = lay + Vec3::X * 0.5;
        assert!(left.abs_diff_eq(middle, 0.2), "the worn one is where the van's own was seen: {left}");
    }

    #[test]
    fn a_tool_in_the_right_hand_leaves_the_left_for_one_stack_of_bolts() {
        let mut r = Rig::new();
        let origin = add_storage(&mut r);
        let wrench = named(&mut r, "Tool_Wrench_13mm");
        let off = |r: &Rig| r.app.world().resource::<HandsState>().off_hand;
        let count = |r: &Rig, e: Entity| r.app.world().get::<LooseFastener>(e).unwrap().count;
        let at = Vec3::new(-6.0, 1.0, 3.0);
        let grab = |r: &mut Rig, origin: Entity| {
            let t = r.aim(origin, at + Vec3::new(0.0, 0.4, 0.5), at);
            assert_eq!(t.kind, InteractKind::Item, "{t:?}");
            r.click();
        };

        take(&mut r, origin, wrench);
        let stack = bolts(&mut r, 13, 3);
        r.run(3);
        grab(&mut r, origin);
        assert_eq!((r.hand(), off(&r)), (Some(wrench), Some(stack)));
        assert!(r.app.world().resource::<HandsState>().held_kg > 0.2 + 2.9 * 0.02);
        // Held in the left, it is not in the way of the crosshair.
        let left = r.global(stack).translation;
        let eye = r.global(r.cam).translation;
        let t = r.aim(origin, eye, left);
        assert_ne!(t.entity, Some(stack), "{t:?}");

        // More of the same size join it; another size does not.
        let more = bolts(&mut r, 13, 2);
        r.run(3);
        grab(&mut r, origin);
        assert_eq!(count(&r, stack), 5);
        assert!(r.app.world().get_entity(more).is_err());
        let other = bolts(&mut r, 17, 2);
        r.run(3);
        grab(&mut r, origin);
        assert_eq!((r.hand(), off(&r), count(&r, other)), (Some(wrench), Some(stack), 2));

        // The tool put down, the bolts are in the right hand.
        r.aim(r.root, Vec3::new(-9.0, 1.5, -6.0), Vec3::new(-12.0, 1.5, -6.0));
        press(&mut r, KeyCode::KeyQ);
        assert_eq!((r.hand(), off(&r)), (Some(stack), None));
        // And taking a tool moves them over again.
        take(&mut r, origin, wrench);
        assert_eq!(off(&r), Some(stack));
    }

    #[test]
    fn a_bolt_goes_from_the_left_hand_into_its_hole() {
        let mut r = Rig::new();
        let mirror = r.part("Part_Body_Mirror_L");
        let root = r.root;
        let socket = r.app.world().get::<DetachablePart>(mirror).unwrap().required_bolts[0];
        r.loosen(mirror);
        r.app.world_mut().get_mut::<BoltSocket>(socket).unwrap().occupied = false;
        let bolt = DOOR + MIRROR + MIRROR_BOLT;
        let eye = bolt + Vec3::new(-1.2, -0.5, 0.0);
        hold(&mut r, Some(WorkshopKind::Wrench(10)));
        let wrench = r.hand();
        let pair = LooseFastener { size: 10, count: 2 };
        let left = r.app.world_mut().spawn((pair, pair.item(), Transform::IDENTITY, Visibility::default())).id();
        r.app.world_mut().resource_mut::<HandsState>().off_hand = Some(left);
        assert_eq!(r.aim(root, eye, bolt).kind, InteractKind::Bolt);
        // Loosening at an empty hole puts nothing into it.
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        r.click();
        assert!(!r.app.world().get::<BoltSocket>(socket).unwrap().occupied);
        r.run(30);
        r.click();
        let state = |r: &Rig| {
            let b = r.app.world().get::<BoltSocket>(socket).unwrap();
            (b.occupied, b.tightness)
        };
        assert_eq!(state(&r), (true, 0.0));
        assert_eq!(r.app.world().get::<LooseFastener>(left).unwrap().count, 1);
        assert_eq!(r.hand(), wrench);
        // The next click is the wrench's.
        r.run(30);
        r.click();
        assert!((state(&r).1 - 0.25).abs() < 1e-4, "{:?}", state(&r));
    }

    #[test]
    fn what_is_worn_hung_or_packed_takes_no_crosshair() {
        let mut r = Rig::new();
        let origin = add_storage(&mut r);
        let [bag, flap] = ["Item_Backpack_Canvas", "Part_Backpack_Flap"].map(|n| named(&mut r, n));
        let front = Vec3::new(0.0, 0.12, 0.14);
        let found = |r: &mut Rig, at: Vec3| r.aim(origin, at + Vec3::new(0.0, 0.3, 0.9), at).entity;
        let where_it_was = r.global(bag).transform_point(front);
        assert_eq!(found(&mut r, where_it_was), Some(bag));
        press(&mut r, KeyCode::KeyB);
        assert!(switched_off(&r, bag));
        assert_eq!(found(&mut r, where_it_was), None, "a worn bag is not left floating where it was put on");
        press(&mut r, KeyCode::KeyB);
        r.run(5);
        assert!(!switched_off(&r, bag));
        let lid = named(&mut r, "Col_Backpack_Flap");
        assert!(!switched_off(&r, lid) && r.app.world().get::<HingePart>(flap).unwrap().is_open);

        // A lamp on its hook is taken down through the hook.
        let spot = Vec3::new(-8.0, 2.0, 3.0);
        let hook = r
            .app
            .world_mut()
            .spawn((
                WorkLampHook { label: LocKey::Empty, occupied: None },
                RigidBody::Static,
                Sensor,
                crate::bukhanka::environment::lamp_hook_collider(),
                Transform::from_translation(spot).with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
            ))
            .id();
        let lamp = r
            .app
            .world_mut()
            .spawn((
                PhysicalItem {
                    label: "Work Lamp".to_owned(),
                    kind: WorkshopKind::WorkLamp,
                    weight_kg: 0.9,
                    volume_l: 1.4,
                    size: ItemSizeClass::Medium,
                    stowed_in: None,
                    hung_on: None,
                },
                Collider::cuboid(0.1, 0.3, 0.1),
                RigidBody::Kinematic,
                Sensor,
                CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                Transform::from_xyz(-8.0, 1.0, 1.0),
                Visibility::default(),
            ))
            .id();
        r.run(3);
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(lamp);
        assert_eq!(found(&mut r, spot), Some(hook));
        r.click();
        r.run(5);
        assert!(r.hand().is_none() && switched_off(&r, lamp));
        // Aimed at where the lamp hangs, it is the hook that answers.
        assert_eq!(found(&mut r, spot - Vec3::Y * 0.2), Some(hook));
        r.click();
        r.run(3);
        assert_eq!(r.hand(), Some(lamp));
        assert!(!switched_off(&r, lamp));
        assert!(r.app.world().get::<WorkLampHook>(hook).unwrap().occupied.is_none());
    }

    #[test]
    fn a_packed_engine_part_keeps_its_proxies_off() {
        let mut r = Rig::with_mechanicals();
        add_storage(&mut r);
        let [bag, flap] = ["Item_Backpack_Canvas", "Part_Backpack_Flap"].map(|n| named(&mut r, n));
        r.app.world_mut().get_mut::<HingePart>(flap).unwrap().is_open = true;
        r.run(90);
        let gear = r.part("Part_Drive_Gear_4th");
        // Off the van, so that nothing shuts it for being inside the gearbox.
        r.app.world_mut().get_mut::<DetachablePart>(gear).unwrap().installed = false;
        let proxies: Vec<Entity> = r
            .app
            .world()
            .get::<Children>(gear)
            .unwrap()
            .iter()
            .filter(|&c| r.app.world().get::<ParsedColliderProxy>(c).is_some())
            .collect();
        assert!(!proxies.is_empty());
        // Put straight into the bag: what is under test is that it stays off.
        r.app.world_mut().entity_mut(gear).insert((
            PhysicalItem {
                label: "Gear".to_owned(),
                kind: WorkshopKind::VehiclePart,
                weight_kg: 0.9,
                volume_l: 0.4,
                size: ItemSizeClass::Small,
                stowed_in: Some(bag),
                hung_on: None,
            },
            ChildOf(bag),
        ));
        r.run(5);
        assert!(proxies.iter().all(|&p| switched_off(&r, p)));
    }

    fn bolts(r: &mut Rig, size: u8, count: u8) -> Entity {
        let stack = LooseFastener { size, count };
        r.app
            .world_mut()
            .spawn((
                stack.item(),
                stack,
                Collider::cuboid(0.03, 0.03, 0.03),
                RigidBody::Kinematic,
                Sensor,
                CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                Transform::from_xyz(-6.0, 1.0, 3.0),
                Visibility::default(),
            ))
            .id()
    }

    #[test]
    fn the_backpack_shuts_on_the_back_and_opens_where_it_is_set_down() {
        let mut r = Rig::new();
        let origin = add_storage(&mut r);
        let [bag, flap, wrench] = ["Item_Backpack_Canvas", "Part_Backpack_Flap", "Tool_Wrench_13mm"].map(|n| named(&mut r, n));
        let open = |r: &Rig| r.app.world().get::<HingePart>(flap).unwrap().is_open;
        r.app.world_mut().get_mut::<HingePart>(flap).unwrap().is_open = true;
        r.run(90);
        // Open, its flap is aimed at where it stands up behind the bag.
        let top = r.global(flap).transform_point(Vec3::new(0.0, -0.1, 0.1));
        let t = r.aim(origin, top + Vec3::new(0.0, 0.3, 0.6), top);
        assert_eq!((t.kind, t.entity), (InteractKind::Hinge, Some(flap)), "{t:?}");
        press(&mut r, KeyCode::KeyB);
        assert_eq!(r.app.world().resource::<HandsState>().worn_backpack, Some(bag));
        assert_eq!(r.app.world().get::<Visibility>(bag), Some(&Visibility::Hidden));
        assert!(!open(&r));

        take(&mut r, origin, wrench);
        r.aim(origin, Vec3::new(-6.0, 1.6, -4.0), Vec3::new(-9.0, 1.6, -4.0));
        press(&mut r, KeyCode::KeyF);
        assert_eq!(r.hand(), Some(wrench), "nothing goes into a bag on the back");

        press(&mut r, KeyCode::KeyB);
        r.run(90);
        assert_eq!(r.app.world().resource::<HandsState>().worn_backpack, None);
        assert!(open(&r));
        assert!((r.global(bag).rotation * Vec3::Y).y > 0.999, "it stands upright");
        r.aim(bag, Vec3::new(0.0, 0.3, 0.9), Vec3::new(0.0, 0.12, 0.14));
        press(&mut r, KeyCode::KeyF);
        assert!(r.hand().is_none() && inside(&r, wrench, bag) && switched_off(&r, wrench));
        let held = r.app.world().resource::<HandsState>().carried_weight_kg;
        assert!(held < 0.01, "{held}");
        press(&mut r, KeyCode::KeyB);
        let held = r.app.world().resource::<HandsState>().carried_weight_kg;
        assert!((held - 1.4).abs() < 0.01, "the bag and the wrench on the back: {held}");
    }

    #[test]
    fn bolts_pack_eight_to_a_slot_by_size() {
        let mut r = Rig::new();
        add_storage(&mut r);
        let [bag, flap] = ["Item_Backpack_Canvas", "Part_Backpack_Flap"].map(|n| named(&mut r, n));
        r.app.world_mut().get_mut::<HingePart>(flap).unwrap().is_open = true;
        r.run(90);
        let pack = |r: &mut Rig, stack: Entity| {
            r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(stack);
            r.aim(bag, Vec3::new(0.0, 0.3, 0.9), Vec3::new(0.0, 0.12, 0.14));
            press(r, KeyCode::KeyF);
        };
        let count = |r: &Rig, e: Entity| r.app.world().get::<LooseFastener>(e).unwrap().count;
        let stored = |r: &Rig| r.app.world().get::<StorageContainer>(bag).unwrap().stored_items.clone();
        let [six, five, other] = [(13, 6), (13, 5), (17, 4)].map(|(size, n)| bolts(&mut r, size, n));
        pack(&mut r, six);
        pack(&mut r, other);
        assert_eq!(stored(&r), vec![six, other], "another size takes its own slot");
        pack(&mut r, five);
        assert_eq!((count(&r, six), count(&r, five)), (8, 3));
        assert_eq!(r.hand(), Some(five), "what did not fit stays in the hand");
        assert_eq!(r.app.world().get::<PhysicalItem>(six).unwrap().stowed_in, Some(bag));
        press(&mut r, KeyCode::KeyF);
        assert_eq!(stored(&r), vec![six, other, five]);
        let two = bolts(&mut r, 13, 2);
        pack(&mut r, two);
        assert_eq!(count(&r, five), 5);
        assert!(r.app.world().get_entity(two).is_err() && r.hand().is_none());
    }

    #[test]
    fn a_spare_takes_the_old_parts_slot_and_the_old_part_is_solid_again_on_its_mount() {
        use crate::bukhanka::gearbox_sim::spawn_assembly_socket;
        let mut r = Rig::new();
        add_storage(&mut r);
        let [toolbox, lid] = ["Tool_Toolbox_Metal", "Part_Toolbox_Lid"].map(|n| named(&mut r, n));
        r.app.world_mut().get_mut::<HingePart>(lid).unwrap().is_open = true;
        let (root, spot) = (r.root, Vec3::new(-8.0, 1.0, 0.0));
        let item = |label: &str, kind| PhysicalItem {
            label: label.to_owned(),
            kind,
            weight_kg: 0.1,
            volume_l: 0.1,
            size: ItemSizeClass::Small,
            stowed_in: None,
            hung_on: None,
        };
        // The van's own filter, off and in the hand, and a socket where it was.
        let old = r
            .app
            .world_mut()
            .spawn((
                Name::new("Part_UMZ417_FuelFilter"),
                DetachablePart {
                    name: "Part_UMZ417_FuelFilter".to_owned(),
                    module: VehicleModule::EngineUmz417,
                    installed: false,
                    required_bolts: Vec::new(),
                    mass_kg: 0.1,
                    mount_parent: Some(root),
                    mount_local_tf: Transform::from_translation(spot),
                },
                item("Fuel Filter", WorkshopKind::VehiclePart),
                Collider::cuboid(0.1, 0.1, 0.1),
                RigidBody::Kinematic,
                Sensor,
                CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                Transform::from_xyz(-3.0, 1.6, 3.0),
                Visibility::default(),
            ))
            .id();
        let spare = r
            .app
            .world_mut()
            .spawn((
                Name::new("Item_Spare_FuelFilter"),
                item("Spare Fuel Filter", WorkshopKind::Spare),
                Collider::cuboid(0.1, 0.1, 0.1),
                RigidBody::Kinematic,
                Sensor,
                CollisionLayers::new(SimLayer::Item, LayerMask::NONE),
                Transform::from_xyz(-1.0, 1.6, 3.0),
                Visibility::default(),
            ))
            .id();
        spawn_assembly_socket(
            &mut r.app.world_mut().commands(),
            old,
            "Part_UMZ417_FuelFilter".to_owned(),
            Some(root),
            Transform::from_translation(spot),
        );
        r.app.world_mut().flush();

        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(old);
        r.aim(toolbox, Vec3::new(0.0, 0.12, 0.9), Vec3::new(0.0, 0.09, 0.12));
        press(&mut r, KeyCode::KeyF);
        assert!(inside(&r, old, toolbox) && switched_off(&r, old));
        let slot = *r.app.world().get::<Transform>(old).unwrap();

        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(spare);
        r.run(3);
        let t = r.aim(root, spot + Vec3::new(-0.8, 0.2, 0.0), spot);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        r.run(5);
        assert!(r.hand().is_none() && r.installed(old));
        assert!(!inside(&r, old, toolbox) && !switched_off(&r, old));
        assert!(inside(&r, spare, toolbox) && switched_off(&r, spare));
        assert_eq!(*r.app.world().get::<Transform>(spare).unwrap(), slot);
        assert_eq!(r.app.world().get::<StorageContainer>(toolbox).unwrap().stored_items, vec![spare]);
        let t = r.aim(root, spot + Vec3::new(-0.8, 0.2, 0.0), spot);
        assert_eq!((t.kind, t.entity), (InteractKind::Part, Some(old)), "{t:?}");
    }

    #[test]
    fn an_element_in_its_open_housing_is_picked_not_the_housing_around_it() {
        let mut r = Rig::new();
        let (root, spot) = (r.root, Vec3::new(-8.0, 1.0, 0.0));
        // A dish of a base, the element wholly inside its pick volume, and the lid on top.
        let part = |r: &mut Rig, name: &str, size: Vec3, at: Vec3| {
            let e = r
                .app
                .world_mut()
                .spawn((
                    Name::new(name.to_owned()),
                    DetachablePart {
                        name: name.to_owned(),
                        module: VehicleModule::EngineUmz417,
                        installed: true,
                        required_bolts: Vec::new(),
                        mass_kg: 0.4,
                        mount_parent: Some(root),
                        mount_local_tf: Transform::from_translation(at),
                    },
                    Transform::from_translation(at),
                    Visibility::default(),
                    Sensor,
                    CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                    Collider::cuboid(size.x, size.y, size.z),
                    ChildOf(root),
                ))
                .id();
            r.app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert(name.to_owned(), e);
            e
        };
        let base = part(&mut r, "Part_UMZ417_AirFilter_Base", Vec3::new(0.28, 0.12, 0.28), spot);
        let element = part(&mut r, "Part_UMZ417_AirFilter_Element", Vec3::new(0.25, 0.08, 0.25), spot);
        let lid = part(&mut r, "Part_UMZ417_AirFilter_Lid", Vec3::new(0.29, 0.02, 0.29), spot + Vec3::Y * 0.07);
        r.run(3);
        let from = spot + Vec3::new(-0.4, 0.6, 0.0);
        assert_eq!(r.aim(root, from, spot).entity, Some(lid));
        // Lid off, the element is what is meant.
        r.app.world_mut().get_mut::<DetachablePart>(lid).unwrap().installed = false;
        let away = Vec3::new(-8.0, 1.0, 4.0);
        r.app.world_mut().entity_mut(lid).insert((Transform::from_translation(away), Position(away)));
        r.run(3);
        let t = r.aim(root, from, spot);
        assert_eq!(t.entity, Some(element), "{t:?}");
        let _ = base;
    }

    #[test]
    fn a_cover_with_its_bolts_slack_is_picked_over_a_bolt_beside_the_line_of_sight() {
        let mut r = Rig::new();
        let (root, spot) = (r.root, Vec3::new(-8.0, 1.0, 0.0));
        let cover = r
            .app
            .world_mut()
            .spawn((
                DetachablePart {
                    name: "Part_Drive_Gearbox_TopCover".to_owned(),
                    module: VehicleModule::TransmissionDrivetrain,
                    installed: true,
                    required_bolts: Vec::new(),
                    mass_kg: 1.6,
                    mount_parent: Some(root),
                    mount_local_tf: Transform::from_translation(spot),
                },
                Transform::from_translation(spot),
                Visibility::default(),
                Sensor,
                CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                Collider::cuboid(0.22, 0.04, 0.22),
                ChildOf(root),
            ))
            .id();
        let bolt = |r: &mut Rig, name: &str, at: Vec3| {
            let socket = BoltSocket {
                name: name.to_owned(),
                wrench_mm: 17,
                tightness: 1.0,
                occupied: true,
                bolt_entity: None,
                rest_local_pos: at,
                rest_local_rot: Quat::IDENTITY,
                parent_part: None,
                is_wheel_lug: None,
                is_hose_clamp: false,
            };
            let e = r
                .app
                .world_mut()
                .spawn((
                    socket,
                    Transform::from_translation(at),
                    Visibility::default(),
                    Sensor,
                    CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                    Collider::sphere(0.04),
                    ChildOf(root),
                ))
                .id();
            r.app.world_mut().resource_mut::<BukhankaRegistry>().sockets_by_name.insert(name.to_owned(), e);
            e
        };
        // Another housing's bolt in front of the cover, near the line of sight but not on it.
        bolt(&mut r, "Socket_Bolt_M10_Bell_01", spot + Vec3::new(0.0, 0.15, 0.035));
        r.run(3);
        let from = spot + Vec3::Y * 0.6 + Vec3::X * 0.001;
        let t = r.aim(root, from, spot);
        assert_eq!(t.entity, Some(cover), "{t:?}");
        // While one of its own bolts is tight, the bolt wins as it did before.
        bolt(&mut r, "Socket_Bolt_M8_GBTop_01", spot + Vec3::new(0.09, 0.03, 0.09));
        r.run(3);
        let t = r.aim(root, from, spot);
        assert_ne!(t.entity, Some(cover), "{t:?}");
    }

    #[test]
    fn a_nearer_part_keeps_the_click_from_a_gearbox_part_unless_it_is_a_housing_around_it() {
        let mut r = Rig::new();
        let (root, spot) = (r.root, Vec3::new(-8.0, 1.0, 0.0));
        let part = |r: &mut Rig, name: &str, at: Vec3, size: Vec3| {
            let e = r
                .app
                .world_mut()
                .spawn((
                    DetachablePart {
                        name: name.to_owned(),
                        module: VehicleModule::TransmissionDrivetrain,
                        installed: true,
                        required_bolts: Vec::new(),
                        mass_kg: 1.0,
                        mount_parent: Some(root),
                        mount_local_tf: Transform::from_translation(at),
                    },
                    Transform::from_translation(at),
                    Visibility::default(),
                    Sensor,
                    CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
                    Collider::cuboid(size.x, size.y, size.z),
                    ChildOf(root),
                ))
                .id();
            r.app.world_mut().resource_mut::<BukhankaRegistry>().parts_by_name.insert(name.to_owned(), e);
            e
        };
        let cover = part(&mut r, "Part_Drive_Gearbox_TopCover", spot, Vec3::new(0.22, 0.04, 0.22));
        let from = spot + Vec3::Y * 0.9 + Vec3::X * 0.001;
        // A housing whose pick volume takes the cover in is no obstacle, though the ray meets it first.
        part(&mut r, "Part_Drive_Bellhousing", spot + Vec3::Y * 0.1, Vec3::new(0.4, 0.5, 0.4));
        r.run(3);
        assert_eq!(r.aim(root, from, spot).entity, Some(cover));
        // A part that merely stands in front of the cover is what the hand meets.
        let mount = part(&mut r, "Part_Drive_GearboxMount", spot + Vec3::Y * 0.45, Vec3::new(0.2, 0.05, 0.2));
        r.run(3);
        let t = r.aim(root, from, spot);
        assert_ne!(t.entity, Some(cover), "{t:?} {mount:?}");
    }

    #[test]
    fn a_held_thing_is_not_pushed_or_put_through_a_wall() {
        let mut r = Rig::new();
        let origin = add_workshop(&mut r);
        let pump = named(&mut r, "Item_FootPump");
        take(&mut r, origin, pump);
        // A wall 0.45 m ahead of an eye that stands well clear of the van.
        let eye = Vec3::new(-8.0, 1.6, 0.0);
        let face = eye.z - 0.45;
        r.app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.2),
            Transform::from_xyz(eye.x, eye.y, face - 0.1),
        ));
        r.run(3);
        r.aim(origin, eye, eye + Vec3::new(0.0, 0.0, -1.0));
        r.run(3);
        let nearest = |r: &Rig| {
            let collider = r.app.world().get::<Collider>(pump).unwrap();
            let at = r.global(pump);
            collider.aabb(at.translation, at.rotation, 0.0).min.z
        };
        assert!(nearest(&r) > face - 0.005, "held into the wall: {} past {face}", nearest(&r));
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyQ);
        r.run(60);
        assert_eq!(r.hand(), None);
        assert!(nearest(&r) > face - 0.02, "put through the wall: {} past {face}", nearest(&r));
    }

    #[test]
    fn the_drain_pan_is_held_over_the_waste_drum_and_not_in_the_face() {
        let mut r = Rig::new();
        let origin = add_workshop(&mut r);
        let pan = named(&mut r, "Tool_OilDrainPan");
        take(&mut r, origin, pan);
        let at = Vec3::new(-8.0, 0.44, 0.0);
        r.app.world_mut().spawn((
            FluidServicePoint { kind: ServicePointKind::WasteDrum },
            FluidContainer { kind: FluidKind::MotorOil, liters: 0.0, max_liters: 200.0 },
            RigidBody::Static,
            Collider::cylinder(0.29, 0.88),
            Transform::from_translation(at),
        ));
        r.run(3);
        let eye = at + Vec3::new(0.0, 0.7, 0.45);
        r.aim(origin, eye, at + Vec3::Y * 0.2);
        r.run(3);
        let reach = r.global(pan).translation.distance(eye);
        assert!(reach > 0.6, "pulled in to {reach} m from the eye");
    }

    #[test]
    fn a_thing_too_heavy_to_lift_is_dragged_along_the_floor() {
        let mut r = Rig::new();
        let origin = r.app.world_mut().spawn(Transform::IDENTITY).id();
        r.app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(30.0, 1.0, 30.0),
            Transform::from_xyz(-20.0, -0.5, 0.0),
        ));
        // An axle's weight, lying on the floor well clear of the van.
        let at = Vec3::new(-20.0, 0.15, 0.0);
        let axle = r
            .app
            .world_mut()
            .spawn((
                PhysicalItem {
                    label: "Axle".to_owned(),
                    kind: WorkshopKind::VehiclePart,
                    weight_kg: 82.0,
                    volume_l: 30.0,
                    size: ItemSizeClass::Heavy,
                    stowed_in: None,
                    hung_on: None,
                },
                RigidBody::Dynamic,
                Collider::cuboid(1.2, 0.3, 0.3),
                Mass(82.0),
                loose_layers(),
                Transform::from_translation(at),
                Visibility::default(),
            ))
            .id();
        r.run(3);
        let eye = at + Vec3::new(0.0, 1.4, 1.2);
        let t = r.aim(origin, eye, at);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(axle)), "{t:?}");
        assert!(t.actions.iter().any(|m| m.key == LocKey::HoverActionDrag), "{t:?}");
        r.click();
        let hands = r.app.world().resource::<HandsState>();
        assert_eq!((hands.main_hand, hands.dragging), (None, Some(axle)));
        assert_eq!(*r.app.world().get::<RigidBody>(axle).unwrap(), RigidBody::Dynamic);

        // The player steps a metre back: it follows, no faster than a thing is dragged.
        r.aim(origin, eye + Vec3::Z, at + Vec3::Z);
        let mut fastest: f32 = 0.0;
        for _ in 0..45 {
            r.run(1);
            fastest = fastest.max(r.app.world().get::<LinearVelocity>(axle).unwrap().0.xz().length());
        }
        assert!(fastest > 0.6 && fastest < 0.82, "dragged at {fastest} m/s");
        r.run(120);
        let came = r.global(axle).translation.z - at.z;
        assert!(came > 0.8, "came {came} m of 1.0");

        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyQ);
        r.run(3);
        assert_eq!(r.app.world().resource::<HandsState>().dragging, None);
        assert!(r.app.world().get::<crate::bukhanka::hands::Dragged>(axle).is_none());

        // Taken from further off than the hands let go at, it comes in and stays in them.
        let now = r.global(axle).translation;
        r.aim(origin, now + Vec3::new(0.0, 1.2, 3.2), now);
        r.click();
        r.run(240);
        assert_eq!(r.app.world().resource::<HandsState>().dragging, Some(axle));
        assert!(r.global(axle).translation.z > now.z + 0.8, "{} from {now}", r.global(axle).translation);
    }

    #[test]
    fn a_dragged_part_goes_into_its_socket() {
        let mut r = Rig::new();
        let mirror = r.part("Part_Body_Mirror_L");
        let (root, at) = (r.root, DOOR + MIRROR);
        r.loosen(mirror);
        r.aim(root, at + OUT, at);
        r.click();
        assert_eq!(r.hand(), Some(mirror));
        // As if it were too heavy for the hands.
        r.app.world_mut().entity_mut(mirror).insert(crate::bukhanka::hands::Dragged);
        let mut hands = r.app.world_mut().resource_mut::<HandsState>();
        (hands.main_hand, hands.dragging, hands.drag_distance) = (None, Some(mirror), 1.4);
        let t = r.aim(root, at + OUT, at);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.installed(mirror));
        assert_eq!(r.app.world().resource::<HandsState>().dragging, None);
        assert!(r.app.world().get::<crate::bukhanka::hands::Dragged>(mirror).is_none());
    }

    /// A part with a box for its proxy, mounted on the van.
    fn boxed_part(r: &mut Rig, name: &str, at: Vec3, size: Vec3) -> Entity {
        let part = DetachablePart {
            name: name.to_owned(),
            module: VehicleModule::EngineUmz417,
            installed: true,
            required_bolts: Vec::new(),
            mass_kg: 1.0,
            mount_parent: Some(r.root),
            mount_local_tf: Transform::from_translation(at),
        };
        let root = r.root;
        let world = r.app.world_mut();
        let ent = world.spawn((part, Transform::from_translation(at), Visibility::default(), ChildOf(root))).id();
        world.spawn((
            Sensor,
            Collider::cuboid(size.x, size.y, size.z),
            CollisionLayers::new(SimLayer::Vehicle, [SimLayer::Player]),
            Transform::IDENTITY,
            ChildOf(ent),
        ));
        ent
    }

    #[test]
    fn what_the_frame_and_the_block_cover_is_picked_through_them() {
        let mut r = Rig::new();
        let at = Vec3::new(0.0, 0.66, 1.06);
        let frame = boxed_part(&mut r, "Part_Frame_Ladder", at, Vec3::new(1.5, 0.36, 3.0));
        let block = boxed_part(&mut r, "Part_UMZ417_Block", at + Vec3::Y * 0.10, Vec3::new(0.5, 0.46, 0.7));
        let pan = boxed_part(&mut r, "Part_UMZ417_OilPan", at - Vec3::Y * 0.06, Vec3::new(0.2, 0.1, 0.4));
        // The rig's fluid points hang where no part is there to hold them.
        let world = r.app.world_mut();
        let points: Vec<Entity> =
            world.query_filtered::<Entity, With<FluidServicePoint>>().iter(world).collect();
        for point in points {
            world.despawn(point);
        }
        r.run(3);
        let root = r.root;
        // From above, inside the van.
        let above = |r: &mut Rig| r.aim(root, Vec3::new(0.0, 1.75, 1.06), at).entity;
        assert_eq!(above(&mut r), Some(pan));
        r.app.world_mut().get_mut::<DetachablePart>(pan).unwrap().installed = false;
        assert_eq!(above(&mut r), Some(block));
        r.app.world_mut().get_mut::<DetachablePart>(block).unwrap().installed = false;
        assert_eq!(above(&mut r), Some(block), "a block that is off the van covers nothing");
        r.app.world_mut().entity_mut(block).despawn();
        r.app.world_mut().get_mut::<DetachablePart>(pan).unwrap().installed = true;
        assert_eq!(above(&mut r), Some(pan), "through the frame alone");
        // From outside, ahead of the nose, the frame is just the frame.
        let ahead = r.aim(root, Vec3::new(0.0, 1.2, 3.6), at + Vec3::Z * 1.4).entity;
        assert_eq!(ahead, Some(frame));
    }

    #[test]
    fn the_dipstick_is_drawn_out_to_be_read_and_goes_back() {
        let mut r = Rig::with_mechanicals();
        r.run(3);
        let (root, stick) = (r.root, r.part("Part_UMZ417_Dipstick"));
        let eye = DIPSTICK + Vec3::new(0.0, 0.6, 0.0);
        let t = r.aim(root, eye, DIPSTICK);
        assert_eq!(t.kind, InteractKind::FluidPoint, "{t:?}");
        assert!(t.info.is_empty(), "the figure is read off the stick: {t:?}");
        r.click();
        assert_eq!(r.hand(), Some(stick));
        assert!(!r.installed(stick));
        let t = r.aim(root, eye, DIPSTICK);
        assert_eq!(t.kind, InteractKind::AssemblySocket, "{t:?}");
        r.click();
        assert!(r.installed(stick) && r.hand().is_none());
    }

    #[test]
    fn a_container_weighs_what_is_in_it() {
        use crate::bukhanka::cargo::CargoLocked;
        use crate::bukhanka::inventory::ItemMass;
        let mut r = Rig::new();
        add_workshop(&mut r);
        let (can, pan) = (named(&mut r, "Item_Canister_Coolant_5L"), named(&mut r, "Tool_OilDrainPan"));
        let weight = |r: &Rig, e: Entity| {
            (r.app.world().get::<PhysicalItem>(e).unwrap().weight_kg, r.app.world().get::<Mass>(e).unwrap().0)
        };
        let close = |(a, b): (f32, f32), kg: f32| assert!((a - kg).abs() < 1e-3 && (b - kg).abs() < 1e-3, "{a} {b} {kg}");
        close(weight(&r, can), 0.3 + 5.0 * 1.06);
        close(weight(&r, pan), 1.4);
        r.app.world_mut().get_mut::<FluidContainer>(can).unwrap().liters = 1.0;
        let mut full = r.app.world_mut().get_mut::<FluidContainer>(pan).unwrap();
        full.liters = 4.0;
        r.run(2);
        close(weight(&r, can), 0.3 + 1.06);
        close(weight(&r, pan), 1.4 + 4.0 * 0.88);
        // As cargo it has no body: what the van weighs is what the lock holds.
        let locked = CargoLocked { local: Transform::IDENTITY, mass_kg: 1.36, com: Vec3::ZERO, inertia: Vec3::ONE };
        r.app.world_mut().entity_mut(can).remove::<Mass>().insert(locked);
        r.app.world_mut().get_mut::<FluidContainer>(can).unwrap().liters = 3.0;
        r.run(2);
        let locked = r.app.world().get::<CargoLocked>(can).unwrap();
        assert!((locked.mass_kg - 3.48).abs() < 1e-3, "{}", locked.mass_kg);
        assert!(r.app.world().get::<Mass>(can).is_none());
        assert_eq!(r.app.world().get::<ItemMass>(can).unwrap().empty_kg, 0.3);
    }

    #[test]
    fn g_works_only_a_jack_that_is_standing() {
        let mut r = Rig::new();
        let origin = add_workshop(&mut r);
        let (two, five) = (named(&mut r, "Tool_BottleJack"), named(&mut r, "Tool_BottleJack_5T"));
        // By the front left wheel of a van at the origin, the eye over the 2T one.
        let corner = crate::bukhanka::wheels::WHEEL_SPECS[0].mount_local.with_y(0.1);
        let beyond = corner + Vec3::new(0.0, 0.0, 0.4);
        for (jack, at) in [(two, corner), (five, beyond)] {
            *r.app.world_mut().get_mut::<Transform>(jack).unwrap() = Transform::from_translation(at);
        }
        r.aim(origin, corner + Vec3::new(-0.3, 0.9, -0.3), corner);
        let targets = |r: &Rig| {
            let jacks = &r.app.world().resource::<JackState>().jacks;
            [two, five].map(|e| jacks.iter().find(|j| j.entity == e).unwrap().lift_target > 0.0)
        };
        press(&mut r, KeyCode::KeyG);
        assert_eq!(targets(&r), [false, false], "both only lie there");

        r.app.world_mut().entity_mut(five).insert(crate::bukhanka::inventory::stood_body(beyond, Quat::IDENTITY));
        r.app.world_mut().entity_mut(two).insert((RigidBody::Kinematic, Sensor));
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(two);
        r.run(3);
        press(&mut r, KeyCode::KeyG);
        assert_eq!(targets(&r), [false, true], "the one in the hand holds nothing up");
    }

    #[test]
    fn a_full_jerrycan_weighs_nineteen_kilos_and_an_empty_one_four() {
        let density = crate::bukhanka::fluids::FluidKind::Gasoline.density_kg_per_l();
        assert_eq!((4.0 + 20.0 * density, density), (19.0, 0.75));
    }

    #[test]
    fn a_wrench_sits_on_its_bolt_sweeps_and_turns_it() {
        use crate::bukhanka::wrench::{ToolAnchors, bolt_mesh_pose, seat};
        let mut r = Rig::new();
        let mirror = r.part("Part_Body_Mirror_L");
        let root = r.root;
        let socket = r.app.world().get::<DetachablePart>(mirror).unwrap().required_bolts[0];
        let mesh = r.app.world_mut().spawn((Transform::IDENTITY, Visibility::default(), ChildOf(socket))).id();
        r.app.world_mut().get_mut::<BoltSocket>(socket).unwrap().bolt_entity = Some(mesh);
        let bolt = DOOR + MIRROR + MIRROR_BOLT;
        let eye = bolt + Vec3::new(-1.2, -0.5, 0.0);
        hold(&mut r, Some(WorkshopKind::Wrench(10)));
        let tool = r.hand().unwrap();
        let head = Transform::from_xyz(0.0, 0.0, -0.0695);
        r.app.world_mut().entity_mut(tool).insert(ToolAnchors { head: Some(head), grip: Some(Transform::IDENTITY) });
        assert_eq!(r.aim(root, eye, bolt).kind, InteractKind::Bolt);

        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        r.click();
        let tightness = |r: &Rig| r.app.world().get::<BoltSocket>(socket).unwrap().tightness;
        assert_eq!(tightness(&r), 0.75, "the count changes at once");
        r.run(6);
        // Mid-stroke: the head anchor is on the bolt, its axis along the bolt's.
        let socket_of = |r: &Rig| {
            (r.global(socket), r.app.world().get::<BoltSocket>(socket).unwrap().clone())
        };
        let shown = r.app.world().resource::<HandsState>().stroke.unwrap().shown();
        assert!(shown < 1.0 && shown > 0.75, "{shown}");
        let (at, info) = socket_of(&r);
        let (point, axis) = seat(&info, &at, shown);
        let held = r.global(tool);
        assert!(held.transform_point(head.translation).distance(point) < 0.004);
        assert!((held.rotation * Vec3::Y).dot(axis) > 0.999);

        r.run(30);
        assert!(r.app.world().resource::<HandsState>().stroke.is_none());
        let (_, info) = socket_of(&r);
        let turned = *r.app.world().get::<Transform>(mesh).unwrap();
        assert!(turned.translation.abs_diff_eq(bolt_mesh_pose(&info, 0.75).translation, 1e-6));
        assert!(r.global(tool).translation.distance(r.global(socket).translation) > 0.3, "back to the hand");

        // The wrong size slips and turns nothing.
        hold(&mut r, Some(WorkshopKind::Wrench(17)));
        r.aim(root, eye, bolt);
        r.click();
        assert_eq!(tightness(&r), 0.75);
        assert!(r.app.world().resource::<HandsState>().stroke.is_some_and(|s| s.slipped));
        let said = r.app.world().resource::<HandsState>().toast.as_ref().map(|m| m.key);
        assert_eq!(said, Some(LocKey::InvBoltSlips));
    }

    #[test]
    fn a_socket_goes_onto_the_ratchet_and_off_again() {
        use crate::bukhanka::wrench::{FittedSocket, ToolAnchors};
        let mut r = Rig::new();
        let origin = add_workshop(&mut r);
        let mirror = r.part("Part_Body_Mirror_L");
        let root = r.root;
        let tool = |r: &mut Rig, label: &str, kind, kg: f32, head: Vec3| {
            let item = PhysicalItem {
                label: label.to_owned(),
                kind,
                weight_kg: kg,
                volume_l: 0.1,
                size: ItemSizeClass::Small,
                stowed_in: None,
                hung_on: None,
            };
            let anchors = ToolAnchors { head: Some(Transform::from_translation(head)), grip: None };
            r.app
                .world_mut()
                .spawn((item, anchors, Collider::cuboid(0.03, 0.03, 0.03), Transform::IDENTITY, Visibility::default()))
                .id()
        };
        let ratchet = tool(&mut r, "Ratchet", WorkshopKind::Ratchet(None), 0.55, Vec3::new(0.0, -0.024, -0.145));
        let socket = tool(&mut r, "Socket 10", WorkshopKind::Socket(10), 0.08, Vec3::Y * 0.014);
        r.app.world_mut().resource_mut::<HandsState>().main_hand = Some(ratchet);

        // A bare ratchet turns nothing.
        let bolt_at = DOOR + MIRROR + MIRROR_BOLT;
        let eye = bolt_at + Vec3::new(-1.2, -0.5, 0.0);
        let nut = r.app.world().get::<DetachablePart>(mirror).unwrap().required_bolts[0];
        let tightness = |r: &Rig| r.app.world().get::<BoltSocket>(nut).unwrap().tightness;
        assert_eq!(r.aim(root, eye, bolt_at).kind, InteractKind::Bolt);
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        r.click();
        assert_eq!(tightness(&r), 1.0);

        // Lay the socket in front of the camera and click it with the ratchet in hand.
        let spot = Vec3::new(-8.0, 1.0, 0.0);
        *r.app.world_mut().get_mut::<Transform>(socket).unwrap() = Transform::from_translation(spot);
        r.run(2);
        r.app.world_mut().entity_mut(socket).insert((RigidBody::Static, CollisionLayers::new(SimLayer::Item, [SimLayer::World])));
        // It lay somewhere clear of the van. On the ratchet that says nothing about where it goes next.
        r.app.world_mut().entity_mut(socket).insert(crate::bukhanka::detach::ClearOfVehicle);
        r.run(3);
        let t = r.aim(origin, spot + Vec3::new(0.0, 0.5, 0.4), spot);
        assert_eq!((t.kind, t.entity), (InteractKind::Item, Some(socket)), "{t:?}");
        assert!(t.actions.iter().any(|m| m.key == LocKey::HoverActionOnRatchet), "{t:?}");
        r.click();
        let item = |r: &Rig, e: Entity| r.app.world().get::<PhysicalItem>(e).unwrap().clone();
        assert_eq!(item(&r, ratchet).kind, WorkshopKind::Ratchet(Some(10)));
        assert!((item(&r, ratchet).weight_kg - 0.63).abs() < 1e-5);
        assert_eq!(r.app.world().get::<ChildOf>(socket).unwrap().parent(), ratchet);
        assert!(r.app.world().get::<RigidBody>(socket).is_none());
        assert!(r.app.world().get::<crate::bukhanka::detach::ClearOfVehicle>(socket).is_none());
        assert!(r.app.world().get::<ColliderDisabled>(socket).is_some());
        assert_eq!(item(&r, socket).stowed_in, Some(ratchet));
        let head = |r: &Rig| r.app.world().get::<ToolAnchors>(ratchet).unwrap().head.unwrap().translation;
        assert!(head(&r).abs_diff_eq(Vec3::new(0.0, -0.038, -0.145), 1e-6), "{}", head(&r));

        r.aim(root, eye, bolt_at);
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        r.click();
        assert_eq!(tightness(&r), 0.75);

        r.run(30);
        r.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyH);
        r.run(3);
        assert_eq!(item(&r, ratchet).kind, WorkshopKind::Ratchet(None));
        assert!((item(&r, ratchet).weight_kg - 0.55).abs() < 1e-5);
        assert!(r.app.world().get::<ChildOf>(socket).is_none() && item(&r, socket).stowed_in.is_none());
        assert_eq!(*r.app.world().get::<RigidBody>(socket).unwrap(), RigidBody::Dynamic);
        assert!(r.app.world().get::<ColliderDisabled>(socket).is_none());
        assert!(r.app.world().get::<FittedSocket>(ratchet).is_none());
        assert!(head(&r).abs_diff_eq(Vec3::new(0.0, -0.024, -0.145), 1e-6));
    }
}

