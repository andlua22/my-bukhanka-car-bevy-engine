use avian3d::prelude::LinearVelocity;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::hands::{CarryClass, carry};
use super::assets::BukhankaRegistry;
use super::engine_sim::EngineSimState;
use super::flexible_wiring::HeldCable;
use super::inventory::{HandsState, ItemSizeClass, PhysicalItem, WorkshopKind};
use super::player::{FirstPersonPlayer, PlayerCamera};

/// Articulated first-person lower body root (boots, shins, thighs, work jacket torso hem).
#[derive(Component)]
pub struct FpBodyRig;

#[derive(Component)]
pub struct FpLegHip {
    pub is_left: bool,
}

#[derive(Component)]
pub struct FpLegKnee {
    pub is_left: bool,
}

/// First-person arms & hands rig synced cleanly in PostUpdate with the player camera & driving steering wheel.
#[derive(Component)]
pub struct FpHandsRig;

#[derive(Component)]
pub struct FpArm {
    pub is_left: bool,
}

#[derive(Component)]
pub struct FpForearm {
    pub is_left: bool,
}

/// Real procedural Soviet mechanic body & articulated animated hands visible in first-person:
/// - Look down to see work jacket hem, denim/canvas trousers, bending knees & leather boots.
/// - Walk/run/crouch smooth leg & body motion with idle breathing sway.
/// - Hands physically grip held tools/canisters/parts, turn wrenches on bolts, tilt when pouring,
///   reach out toward unplugged wires, and hold & rotate the steering wheel while driving!
pub struct PlayerCharacterPlugin;

impl Plugin for PlayerCharacterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                spawn_fp_character_rig,
                animate_fp_body_and_hands,
            )
                .chain()
                .after(bevy::transform::TransformSystems::Propagate),
        );
    }
}

fn spawn_fp_character_rig(
    mut commands: Commands,
    player_q: Query<Entity, With<FirstPersonPlayer>>,
    cam_q: Query<Entity, With<PlayerCamera>>,
    existing_body: Query<Entity, With<FpBodyRig>>,
    existing_hands: Query<Entity, With<FpHandsRig>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    // Grounded Soviet mechanic clothing PBR palette (matte cloth, scuffed boots, warm skin).
    let jacket_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.24, 0.27, 0.20),
        perceptual_roughness: 0.88,
        ..default()
    });
    let pants_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.19, 0.24),
        perceptual_roughness: 0.90,
        ..default()
    });
    let boot_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.08, 0.06),
        perceptual_roughness: 0.68,
        ..default()
    });
    let skin_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.76, 0.58, 0.46),
        perceptual_roughness: 0.64,
        ..default()
    });
    let glove_cuff_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.28, 0.24, 0.19),
        perceptual_roughness: 0.86,
        ..default()
    });

    if existing_body.is_empty()
        && let Ok(player_ent) = player_q.single()
    {
        let torso_m = meshes.add(Capsule3d::new(0.17, 0.26));
        let thigh_m = meshes.add(Capsule3d::new(0.082, 0.28));
        let shin_m = meshes.add(Capsule3d::new(0.066, 0.28));
        let boot_m = meshes.add(Cuboid::new(0.105, 0.085, 0.24));

        commands.entity(player_ent).with_children(|p| {
            p.spawn((
                Name::new("FpBodyRig"),
                FpBodyRig,
                Transform::from_xyz(0.0, 0.0, 0.0),
                Visibility::Visible,
            ))
            .with_children(|body| {
                // Torso hem positioned slightly behind view center so looking straight down sees belt & legs!
                body.spawn((
                    Mesh3d(torso_m),
                    MeshMaterial3d(jacket_mat.clone()),
                    NotShadowCaster,
                    Transform::from_xyz(0.0, 0.16, 0.11).with_scale(Vec3::new(1.1, 1.0, 0.72)),
                ));

                for (is_left, sx) in [(true, -0.11_f32), (false, 0.11_f32)] {
                    body.spawn((
                        FpLegHip { is_left },
                        Transform::from_xyz(sx, -0.06, 0.08),
                        Visibility::Visible,
                    ))
                    .with_children(|hip| {
                        hip.spawn((
                            Mesh3d(thigh_m.clone()),
                            MeshMaterial3d(pants_mat.clone()),
                            NotShadowCaster,
                            Transform::from_xyz(0.0, -0.19, 0.0),
                        ));
                        hip.spawn((
                            FpLegKnee { is_left },
                            Transform::from_xyz(0.0, -0.39, 0.0),
                            Visibility::Visible,
                        ))
                        .with_children(|knee| {
                            knee.spawn((
                                Mesh3d(shin_m.clone()),
                                MeshMaterial3d(pants_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, -0.20, 0.0),
                            ));
                            knee.spawn((
                                Mesh3d(boot_m.clone()),
                                MeshMaterial3d(boot_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, -0.40, -0.065),
                            ));
                        });
                    });
                }
            });
        });
    }

    if existing_hands.is_empty()
        && let Ok(cam_ent) = cam_q.single()
    {
        let upper_m = meshes.add(Capsule3d::new(0.044, 0.22));
        let cuff_m = meshes.add(Cylinder::new(0.046, 0.05));
        let palm_m = meshes.add(Cuboid::new(0.072, 0.036, 0.088));
        let finger_m = meshes.add(Capsule3d::new(0.010, 0.042));
        let thumb_m = meshes.add(Capsule3d::new(0.011, 0.030));

        commands.entity(cam_ent).with_children(|cam| {
            cam.spawn((
                Name::new("FpHandsRig"),
                FpHandsRig,
                Transform::IDENTITY,
                Visibility::Visible,
            ))
            .with_children(|rig| {
                for is_left in [true, false] {
                    let sx = if is_left { -1.0_f32 } else { 1.0_f32 };
                    rig.spawn((
                        FpArm { is_left },
                        Transform::from_xyz(sx * 0.26, -0.28, -0.30),
                        Visibility::Visible,
                    ))
                    .with_children(|arm| {
                        // Forearm sleeve
                        arm.spawn((
                            FpForearm { is_left },
                            Transform::IDENTITY,
                            Visibility::Visible,
                        ))
                        .with_children(|fa| {
                            fa.spawn((
                                Mesh3d(upper_m.clone()),
                                MeshMaterial3d(jacket_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, 0.0, 0.14)
                                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                            ));
                            fa.spawn((
                                Mesh3d(cuff_m.clone()),
                                MeshMaterial3d(glove_cuff_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, 0.0, 0.025)
                                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                            ));
                            // Palm
                            fa.spawn((
                                Mesh3d(palm_m.clone()),
                                MeshMaterial3d(skin_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(0.0, 0.0, -0.045),
                            ));
                            // 4 articulated curled grip fingers
                            for fi in 0..4 {
                                let fx = (fi as f32 - 1.5) * 0.017;
                                fa.spawn((
                                    Mesh3d(finger_m.clone()),
                                    MeshMaterial3d(skin_mat.clone()),
                                    NotShadowCaster,
                                    Transform::from_xyz(fx, -0.012, -0.095)
                                        .with_rotation(Quat::from_rotation_x(1.15)),
                                ));
                            }
                            // Thumb
                            fa.spawn((
                                Mesh3d(thumb_m.clone()),
                                MeshMaterial3d(skin_mat.clone()),
                                NotShadowCaster,
                                Transform::from_xyz(-sx * 0.040, 0.004, -0.056)
                                    .with_rotation(Quat::from_euler(EulerRot::XYZ, 0.85, 0.0, sx * 0.45)),
                            ));
                        });
                    });
                }
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn animate_fp_body_and_hands(
    time: Res<Time>,
    sim: Res<EngineSimState>,
    hands: Res<HandsState>,
    held_cable: Res<HeldCable>,
    registry: Res<BukhankaRegistry>,
    _unused: Local<f32>,
    items_q: Query<&PhysicalItem>,
    player_q: Query<(&FirstPersonPlayer, &LinearVelocity)>,
    mut body_q: Query<&mut Transform, With<FpBodyRig>>,
    mut hips_q: Query<(&FpLegHip, &mut Transform), Without<FpBodyRig>>,
    mut knees_q: Query<(&FpLegKnee, &mut Transform), (Without<FpBodyRig>, Without<FpLegHip>)>,
    mut arms_q: Query<(&FpArm, &mut Transform), (Without<FpBodyRig>, Without<FpLegHip>, Without<FpLegKnee>)>,
    mut prev_gear: Local<i8>,
    mut shift_anim: Local<f32>,
) {
    let _ = registry;
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();

    let Ok((player, vel)) = player_q.single() else {
        return;
    };
    let speed = Vec2::new(vel.0.x, vel.0.z).length();
    let walk_amt = (speed / 4.2).clamp(0.0, 1.3);

    // Track brief gearshift reach animation while driving!
    if sim.gear != *prev_gear {
        *prev_gear = sim.gear;
        *shift_anim = 0.36;
    }
    if *shift_anim > 0.0 {
        *shift_anim = (*shift_anim - dt).max(0.0);
    }

    // Orient lower body toward player's camera yaw (independent of physics body rotation!).
    if let Ok(mut body_tf) = body_q.single_mut() {
        let crouch_y = if sim.driving_mode {
            -0.36
        } else if player.crouching {
            -0.32
        } else {
            0.0
        };
        body_tf.translation.y = body_tf.translation.y.lerp(crouch_y, (dt * 10.0).min(1.0));
        body_tf.rotation = Quat::from_rotation_y(player.yaw);
    }

    // Smooth animated walk / run / crouch / seated driving legs!
    for (hip, mut tf) in &mut hips_q {
        let phase = if hip.is_left { player.bob_phase } else { player.bob_phase + std::f32::consts::PI };
        let want_x = if sim.driving_mode {
            1.28 // seated thighs forward toward pedals
        } else if player.crouching {
            0.78 + phase.sin() * 0.25 * walk_amt
        } else {
            phase.sin() * 0.48 * walk_amt
        };
        tf.rotation = tf.rotation.slerp(Quat::from_rotation_x(want_x), (dt * 12.0).min(1.0));
    }
    for (knee, mut tf) in &mut knees_q {
        let phase = if knee.is_left { player.bob_phase } else { player.bob_phase + std::f32::consts::PI };
        let swing_bend = (-phase.cos().max(0.0)) * 0.55 * walk_amt;
        let want_x = if sim.driving_mode {
            -1.15
        } else if player.crouching {
            -1.10 + swing_bend * 0.3
        } else {
            swing_bend - 0.05
        };
        tf.rotation = tf.rotation.slerp(Quat::from_rotation_x(want_x), (dt * 12.0).min(1.0));
    }

    // Procedural breathing sway + dynamic hand poses (empty / wrench turn / canister pour / heavy carry / driving wheel!).
    let breath_y = (t * 1.9).sin() * 0.0055;
    let breath_x = (t * 0.95).cos() * 0.003;
    let held_item = hands.main_hand.and_then(|e| items_q.get(e).ok());

    for (arm, mut tf) in &mut arms_q {
        let sx = if arm.is_left { -1.0_f32 } else { 1.0_f32 };
        let walk_swing_z = (player.bob_phase * 1.0 + if arm.is_left { 0.0 } else { std::f32::consts::PI }).sin()
            * 0.024
            * walk_amt;

        let (want_pos, want_rot) = if sim.driving_mode {
            // Two hands physically gripping the rotating steering wheel rim!
            let wheel_ang = sim.steer_angle * 2.4;
            let base_c = Vec3::new(0.0, -0.24, -0.44);
            let rim_r = 0.19;
            let grip_a = if arm.is_left {
                std::f32::consts::PI - 0.25 + wheel_ang
            } else {
                0.25 + wheel_ang
            };
            let mut pos = base_c + Vec3::new(grip_a.cos() * rim_r, grip_a.sin() * rim_r * 0.72, 0.0);
            let mut rot = Quat::from_euler(EulerRot::XYZ, -0.22, -sx * 0.28, grip_a * 0.35);
            // Right hand briefly drops down to shift the main gear lever!
            if !arm.is_left && *shift_anim > 0.0 {
                let k = (*shift_anim / 0.36).sin();
                pos = pos.lerp(Vec3::new(-0.12, -0.44, -0.46), k);
                rot = rot.slerp(Quat::from_euler(EulerRot::XYZ, -0.55, 0.2, 0.0), k);
            }
            (pos, rot)
        } else if let Some(item) = held_item {
            let is_heavy = item.size == ItemSizeClass::Heavy || carry(item.weight_kg) != CarryClass::OneHand;
            let is_pour = matches!(
                item.kind,
                WorkshopKind::Jerrycan20L | WorkshopKind::MotorOil5L | WorkshopKind::Coolant5L
            );
            let use_osc = if hands.use_anim_timer > 0.0 {
                (hands.use_anim_timer * std::f32::consts::TAU * 2.4).sin() * 0.55
            } else {
                0.0
            };

            if is_pour {
                let tilt = -hands.pour_tilt * 0.85;
                let pos = Vec3::new(
                    sx * 0.17 + breath_x,
                    -0.25 + breath_y + hands.pour_tilt * 0.05,
                    -0.46,
                );
                let rot = Quat::from_euler(EulerRot::XYZ, tilt - 0.12, -sx * 0.25, 0.0);
                (pos, rot)
            } else if is_heavy {
                let weight_drop = (item.weight_kg / 35.0).clamp(0.0, 0.12);
                let pos = Vec3::new(sx * 0.21 + breath_x, -0.32 - weight_drop + breath_y, -0.47);
                let rot = Quat::from_euler(EulerRot::XYZ, 0.18, -sx * 0.34, 0.0);
                (pos, rot)
            } else if !arm.is_left {
                // Right hand actively grips wrench/socket/screwdriver & twists bolts!
                let pos = Vec3::new(
                    0.22 + breath_x,
                    -0.22 + breath_y + use_osc.abs() * 0.04,
                    -0.44 + walk_swing_z * 0.3,
                );
                let rot = Quat::from_euler(EulerRot::XYZ, -0.10 + use_osc * 0.22, -0.18, use_osc * 0.72);
                (pos, rot)
            } else if hands.off_hand.is_some() {
                // Left hand holds the bolts up beside the tool.
                let pos = Vec3::new(-0.24 + breath_x, -0.24 + breath_y, -0.42 + walk_swing_z * 0.3);
                let rot = Quat::from_euler(EulerRot::XYZ, -0.10, 0.20, 0.05);
                (pos, rot)
            } else {
                // Left hand relaxes low off-side while working with one-hand tool.
                let pos = Vec3::new(-0.32 + breath_x, -0.40 + breath_y, -0.34 + walk_swing_z);
                let rot = Quat::from_euler(EulerRot::XYZ, -0.35, 0.25, 0.10);
                (pos, rot)
            }
        } else if held_cable.held.is_some() && !arm.is_left {
            // Right hand reaches slightly forward while holding/routing an unplugged wire!
            let pos = Vec3::new(0.24 + breath_x, -0.24 + breath_y, -0.52);
            let rot = Quat::from_euler(EulerRot::XYZ, -0.05, -0.22, 0.0);
            (pos, rot)
        } else {
            // Relaxed empty-hands low-ready stance swaying gently with footsteps.
            let pos = Vec3::new(
                sx * 0.31 + breath_x,
                -0.38 + breath_y,
                -0.32 + walk_swing_z,
            );
            let rot = Quat::from_euler(EulerRot::XYZ, -0.32, -sx * 0.22, sx * 0.08);
            (pos, rot)
        };

        tf.translation = tf.translation.lerp(want_pos, (dt * 14.0).min(1.0));
        tf.rotation = tf.rotation.slerp(want_rot, (dt * 14.0).min(1.0));
    }
}
