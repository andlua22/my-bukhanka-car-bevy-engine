use crate::car_loader::{
    BoltFastener, CarAssemblyRegistry, CarPart, CollisionProxyMarker, WiringConnector,
    installed_part_set,
};
use crate::catalog::{self, WrenchSize};
use crate::powertrain::EngineFluids;
use crate::world::GarageLift;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::PointerInteraction;
use bevy::prelude::*;
use std::collections::HashSet;

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTool {
    #[default]
    Hand,
    RatchetWrench,
    WiringFluids,
    ImpactGun,
}

impl ActiveTool {
    pub fn label_uk(self) -> &'static str {
        match self {
            ActiveTool::Hand => "1: Рука",
            ActiveTool::RatchetWrench => "2: Тріскачка",
            ActiveTool::WiringFluids => "3: Проводка і рідини",
            ActiveTool::ImpactGun => "4: Гайковерт",
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct MechanicState {
    pub exploded_target: f32,
    pub exploded_current: f32,
    pub orbit_mode: bool,
    pub orbit_yaw: f32,
    pub orbit_pitch: f32,
    pub orbit_dist: f32,
    pub orbit_focus: Vec3,
    pub walk_yaw: f32,
    pub walk_pitch: f32,
    pub crouch: bool,
    pub selected_part: Option<String>,
    pub hovered_part: Option<String>,
    pub hovered_bolt: Option<Entity>,
    pub hovered_connector: Option<Entity>,
    pub workbench_inventory: Vec<String>,
    pub toast_text: String,
    pub toast_timer: f32,
    pub show_help: bool,
}

impl Default for MechanicState {
    fn default() -> Self {
        Self {
            exploded_target: 0.0,
            exploded_current: 0.0,
            orbit_mode: false,
            orbit_yaw: std::f32::consts::PI - 0.65,
            orbit_pitch: 0.26,
            orbit_dist: 4.5,
            orbit_focus: Vec3::new(0.0, 0.78, -0.75),
            walk_yaw: 0.62,
            walk_pitch: -0.18,
            crouch: false,
            selected_part: None,
            hovered_part: None,
            hovered_bolt: None,
            hovered_connector: None,
            workbench_inventory: Vec::new(),
            toast_text: "Готово до роботи! [1] Рука відкриває капот, [2] Тріскачка, [4] Гайковерт, [TAB/ПКМ] огляд.".to_owned(),
            toast_timer: 7.0,
            show_help: false,
        }
    }
}

impl MechanicState {
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_timer = 4.2;
    }
}

#[derive(Message, Debug, Clone)]
pub enum MechanicAction {
    ToggleLift,
    SetExploded(f32),
    ReinstallPart(String),
    FillOil,
    FillCoolant,
    FillFuel,
    ChargeBattery,
    LoadChallengePreset,
    AssembleFull100,
    ToggleColliders,
    PlayWrenchSfx,
}

#[derive(Component)]
pub struct MainCamera;

pub fn update_mechanic_camera(
    time: Res<Time>,
    mode: Res<State<crate::GameMode>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    mut mech: ResMut<MechanicState>,
    lift: Res<GarageLift>,
    mut cam_q: Query<&mut Transform, With<MainCamera>>,
) {
    if *mode.get() != crate::GameMode::Mechanic {
        return;
    }
    let Ok(mut cam_tf) = cam_q.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);

    if keys.just_pressed(KeyCode::KeyV) {
        mech.orbit_mode = !mech.orbit_mode;
        let msg = if mech.orbit_mode {
            "Камера орбіти шоуруму (ПКМ + колесо миші)"
        } else {
            "Камера механіка від першої особи (WASD + ПКМ)"
        };
        mech.notify(msg);
    }

    if mech.orbit_mode {
        if mouse_btn.pressed(MouseButton::Right) || keys.pressed(KeyCode::Tab) {
            mech.orbit_yaw -= mouse_motion.delta.x * 0.006;
            mech.orbit_pitch = (mech.orbit_pitch + mouse_motion.delta.y * 0.005).clamp(-0.08, 1.32);
        }
        mech.orbit_dist = (mech.orbit_dist - mouse_scroll.delta.y * 0.35).clamp(1.25, 11.5);
        let focus = mech.orbit_focus + Vec3::Y * (lift.current_height * 0.85);
        let offset = Quat::from_euler(EulerRot::YXZ, mech.orbit_yaw, -mech.orbit_pitch, 0.0)
            * Vec3::new(0.0, 0.0, mech.orbit_dist);
        cam_tf.translation = focus + offset;
        cam_tf.look_at(focus, Vec3::Y);
        return;
    }

    // First-person walk/crouch camera
    if mouse_btn.pressed(MouseButton::Right) || keys.pressed(KeyCode::Tab) {
        mech.walk_yaw -= mouse_motion.delta.x * 0.0045;
        mech.walk_pitch = (mech.walk_pitch - mouse_motion.delta.y * 0.0045).clamp(-1.35, 1.25);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        mech.crouch = !mech.crouch;
    }

    let speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        5.5
    } else {
        3.0
    };
    let mut move_dir = Vec3::ZERO;
    let rot_y = Quat::from_rotation_y(mech.walk_yaw);
    let forward = rot_y * -Vec3::Z;
    let right = rot_y * Vec3::X;
    if keys.pressed(KeyCode::KeyW) {
        move_dir += forward;
    }
    if keys.pressed(KeyCode::KeyS) {
        move_dir -= forward;
    }
    if keys.pressed(KeyCode::KeyD) {
        move_dir += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        move_dir -= right;
    }
    if move_dir.length_squared() > 0.001 {
        cam_tf.translation += move_dir.normalize() * speed * dt;
    }

    // Clamp inside workshop apron area so player doesn't get lost outside walls
    cam_tf.translation.x = cam_tf.translation.x.clamp(-5.2, 5.2);
    cam_tf.translation.z = cam_tf.translation.z.clamp(-9.5, 5.9);
    let target_eye_y = if mech.crouch { 0.85 } else { 1.60 };
    cam_tf.translation.y = cam_tf.translation.y.lerp(target_eye_y, (10.0 * dt).min(1.0));
    cam_tf.rotation = Quat::from_euler(EulerRot::YXZ, mech.walk_yaw, mech.walk_pitch, 0.0);
}

pub fn update_mechanic_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<State<crate::GameMode>>,
    mut tool: ResMut<ActiveTool>,
    mut mech: ResMut<MechanicState>,
    mut actions: MessageWriter<MechanicAction>,
) {
    if keys.just_pressed(KeyCode::F1) {
        mech.show_help = !mech.show_help;
    }
    if keys.just_pressed(KeyCode::F3) {
        actions.write(MechanicAction::ToggleColliders);
    }
    if *mode.get() != crate::GameMode::Mechanic {
        return;
    }

    if keys.just_pressed(KeyCode::Digit1) {
        *tool = ActiveTool::Hand;
        mech.notify("Інструмент: Рука (капот/двері/зняти відкручену деталь)");
    } else if keys.just_pressed(KeyCode::Digit2) {
        *tool = ActiveTool::RatchetWrench;
        mech.notify("Інструмент: Тріскачка (ЛКМ — відкрутити, ПКМ+Shift — закрутити)");
    } else if keys.just_pressed(KeyCode::Digit3) {
        *tool = ActiveTool::WiringFluids;
        mech.notify("Інструмент: Проводка і рідини (ЛКМ по роз'єму)");
    } else if keys.just_pressed(KeyCode::Digit4) {
        *tool = ActiveTool::ImpactGun;
        mech.notify("Інструмент: Пневмогайковерт (ЛКМ — усі болти деталі)");
    }

    if keys.just_pressed(KeyCode::KeyG) {
        actions.write(MechanicAction::ToggleLift);
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        let v = (mech.exploded_target - 0.25).clamp(0.0, 1.0);
        actions.write(MechanicAction::SetExploded(v));
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        let v = (mech.exploded_target + 0.25).clamp(0.0, 1.0);
        actions.write(MechanicAction::SetExploded(v));
    }
    if keys.just_pressed(KeyCode::F5) {
        actions.write(MechanicAction::LoadChallengePreset);
    }
    if keys.just_pressed(KeyCode::F6) {
        actions.write(MechanicAction::AssembleFull100);
    }
}

pub fn update_hover_and_interaction(
    mode: Res<State<crate::GameMode>>,
    active_tool: Res<ActiveTool>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    pointer_q: Query<&PointerInteraction>,
    ui_hover_q: Query<&Hovered, With<Node>>,
    child_of_q: Query<&ChildOf>,
    mut mech: ResMut<MechanicState>,
    registry: Res<CarAssemblyRegistry>,
    mut parts_q: Query<(&mut CarPart, &mut Visibility)>,
    mut bolts_q: Query<&mut BoltFastener>,
    mut conns_q: Query<&mut WiringConnector>,
    mut fluids: ResMut<EngineFluids>,
    mut actions: MessageWriter<MechanicAction>,
    global_tfs: Query<&GlobalTransform>,
    mut gizmos: Gizmos,
) {
    if *mode.get() != crate::GameMode::Mechanic {
        mech.hovered_part = None;
        mech.hovered_bolt = None;
        mech.hovered_connector = None;
        return;
    }

    let ui_blocked = ui_hover_q.iter().any(|h| h.get());
    let mut found_part: Option<String> = None;
    let mut found_bolt: Option<Entity> = None;
    let mut found_conn: Option<Entity> = None;

    if !ui_blocked {
        for interaction in &pointer_q {
            if let Some((hit_e, _hit_data)) = interaction.get_nearest_hit() {
                let mut curr = *hit_e;
                for _ in 0..8 {
                    if found_bolt.is_none() && bolts_q.get(curr).is_ok() {
                        found_bolt = Some(curr);
                    }
                    if found_conn.is_none() && conns_q.get(curr).is_ok() {
                        found_conn = Some(curr);
                    }
                    if found_part.is_none()
                        && let Ok((part, _)) = parts_q.get(curr)
                        && part.installed
                    {
                        found_part = Some(part.id.clone());
                    }
                    if let Ok(parent) = child_of_q.get(curr) {
                        curr = parent.parent();
                    } else {
                        break;
                    }
                }
                break;
            }
        }
    }

    mech.hovered_part = found_part.clone();
    mech.hovered_bolt = found_bolt;
    mech.hovered_connector = found_conn;

    // Subtle 3D gizmo highlight on hovered bolt / connector
    if let Some(bolt_e) = found_bolt
        && let Ok(gt) = global_tfs.get(bolt_e)
    {
        gizmos.sphere(
            Isometry3d::from_translation(gt.translation()),
            0.022,
            Color::srgb(0.15, 0.88, 1.0),
        );
    }
    if let Some(conn_e) = found_conn
        && let Ok(gt) = global_tfs.get(conn_e)
    {
        gizmos.sphere(
            Isometry3d::from_translation(gt.translation()),
            0.026,
            Color::srgb(1.0, 0.72, 0.12),
        );
    }

    // Left click executes active mechanic tool
    if ui_blocked || !mouse_btn.just_pressed(MouseButton::Left) {
        return;
    }

    let tighten_mod = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

    if let Some(ref pid) = found_part {
        mech.selected_part = Some(pid.clone());
    }

    // Check hood open state for top-end engine bay parts
    let (hood_installed, hood_angle) = registry
        .parts
        .get("Part_Golf4_Hood")
        .and_then(|e| parts_q.get(*e).ok())
        .map(|(p, _)| (p.installed, p.hinge.map(|h| h.angle).unwrap_or(0.0)))
        .unwrap_or((false, 1.0));
    let hood_ok = catalog::is_hood_accessible(hood_installed, hood_angle);

    match *active_tool {
        ActiveTool::Hand => {
            let Some(part_id) = found_part else {
                return;
            };
            let Some(&part_e) = registry.parts.get(&part_id) else {
                return;
            };
            let meta = catalog::lookup_part(&part_id);
            let tight_bolts = count_tight_bolts(&registry, &part_id, &bolts_q);

            // If it's a hinged body panel and still bolted (or not unbolted), toggle open/close!
            if let Ok((mut part, _)) = parts_q.get_mut(part_e)
                && let Some(ref mut hinge) = part.hinge
                && tight_bolts > 0
            {
                hinge.target_open = !hinge.target_open;
                let nm = meta.map(|m| m.name_uk).unwrap_or(part_id.as_str());
                let state_uk = if hinge.target_open {
                    "відчинено"
                } else {
                    "зачинено"
                };
                mech.notify(format!("{}: {}", nm, state_uk));
                return;
            }

            if let Some(m) = meta {
                if m.is_structural_base {
                    mech.notify(format!("{} — базова несуча деталь (не знімається).", m.name_uk));
                    return;
                }
                if m.requires_hood_open && !hood_ok {
                    mech.notify("Спочатку відкрийте капот! (ЛКМ Рукою по капоту)");
                    return;
                }
            }

            if tight_bolts > 0 {
                let sz = meta
                    .map(|m| m.default_wrench.label_uk())
                    .unwrap_or(WrenchSize::M8_13mm.label_uk());
                mech.notify(format!(
                    "Спочатку відкрутіть болти ({} шт, ключ {})!",
                    tight_bolts, sz
                ));
                return;
            }

            // Build installed set before mutating
            let installed_set = build_installed_from_mut(&registry, &parts_q);
            let blockers = catalog::blocking_parts_for_removal(&part_id, &installed_set);
            if !blockers.is_empty() {
                let names: Vec<&str> = blockers
                    .iter()
                    .take(2)
                    .map(|id| catalog::lookup_part(id).map(|m| m.name_uk).unwrap_or(id))
                    .collect();
                mech.notify(format!("Заважає зняттю: {}", names.join(", ")));
                return;
            }

            if let Ok((mut part, mut vis)) = parts_q.get_mut(part_e) {
                part.installed = false;
                *vis = Visibility::Hidden;
                if let Some(ref mut h) = part.hinge {
                    h.angle = 0.0;
                    h.target_open = false;
                }
            }
            if let Some(conns) = registry.part_connectors.get(&part_id) {
                for &ce in conns {
                    if let Ok(mut c) = conns_q.get_mut(ce) {
                        c.connected = false;
                    }
                }
            }
            if !mech.workbench_inventory.contains(&part_id) {
                mech.workbench_inventory.push(part_id.clone());
            }
            apply_fluid_drain_on_removal(&part_id, &mut fluids, &mut mech);
            let nm = meta.map(|m| m.name_uk).unwrap_or(part_id.as_str());
            mech.notify(format!("Знято на верстак: {}", nm));
            actions.write(MechanicAction::PlayWrenchSfx);
        }
        ActiveTool::RatchetWrench => {
            if let Some(bolt_e) = found_bolt {
                let Ok(mut bolt) = bolts_q.get_mut(bolt_e) else {
                    return;
                };
                if let Some(m) = catalog::lookup_part(&bolt.owner_part_id)
                    && m.requires_hood_open
                    && !hood_ok
                {
                    mech.notify("Спочатку відкрийте капот!");
                    return;
                }
                if tighten_mod {
                    bolt.looseness = (bolt.looseness - 0.5).max(0.0);
                    mech.notify(format!(
                        "Закручено {} ({:.0}%)",
                        bolt.wrench.label_uk(),
                        (1.0 - bolt.looseness) * 100.0
                    ));
                } else {
                    bolt.looseness = (bolt.looseness + 0.5).min(1.0);
                    mech.notify(format!(
                        "Відкручено {} ({:.0}%)",
                        bolt.wrench.label_uk(),
                        bolt.looseness * 100.0
                    ));
                }
                actions.write(MechanicAction::PlayWrenchSfx);
            } else if let Some(part_id) = found_part {
                // Convenient fallback: turn the first unloosened/tightened bolt on this part
                if let Some(m) = catalog::lookup_part(&part_id)
                    && m.requires_hood_open
                    && !hood_ok
                {
                    mech.notify("Спочатку відкрийте капот!");
                    return;
                }
                if let Some(list) = registry.part_bolts.get(&part_id) {
                    let mut acted = false;
                    for &be in list {
                        if let Ok(mut b) = bolts_q.get_mut(be) {
                            if tighten_mod && b.looseness > 0.01 {
                                b.looseness = 0.0;
                                acted = true;
                                break;
                            } else if !tighten_mod && b.looseness < 0.99 {
                                b.looseness = 1.0;
                                acted = true;
                                break;
                            }
                        }
                    }
                    if acted {
                        actions.write(MechanicAction::PlayWrenchSfx);
                        let rem = count_tight_bolts(&registry, &part_id, &bolts_q);
                        mech.notify(format!("Залишилось затягнутих болтів: {}", rem));
                    }
                }
            }
        }
        ActiveTool::ImpactGun => {
            let target_part = found_part.or_else(|| {
                found_bolt.and_then(|be| bolts_q.get(be).ok().map(|b| b.owner_part_id.clone()))
            });
            let Some(part_id) = target_part else {
                return;
            };
            if let Some(m) = catalog::lookup_part(&part_id)
                && m.requires_hood_open
                && !hood_ok
            {
                mech.notify("Спочатку відкрийте капот!");
                return;
            }
            let Some(list) = registry.part_bolts.get(&part_id) else {
                mech.notify("Ця деталь не має болтового кріплення.");
                return;
            };
            if list.is_empty() {
                return;
            }
            let any_tight = list
                .iter()
                .filter_map(|&be| bolts_q.get(be).ok())
                .any(|b| b.looseness < 0.95);
            let new_val = if tighten_mod {
                0.0
            } else if any_tight {
                1.0
            } else {
                0.0
            };
            for &be in list {
                if let Ok(mut b) = bolts_q.get_mut(be) {
                    b.looseness = new_val;
                }
            }
            actions.write(MechanicAction::PlayWrenchSfx);
            let nm = catalog::lookup_part(&part_id)
                .map(|m| m.name_uk)
                .unwrap_or(part_id.as_str());
            mech.notify(if new_val > 0.5 {
                format!("Гайковерт: усі болти «{}» відкручено!", nm)
            } else {
                format!("Гайковерт: усі болти «{}» затягнуто!", nm)
            });
        }
        ActiveTool::WiringFluids => {
            if let Some(conn_e) = found_conn
                && let Ok(mut conn) = conns_q.get_mut(conn_e)
            {
                conn.connected = !conn.connected;
                let lbl = catalog::connector_label_uk(&conn.id);
                mech.notify(if conn.connected {
                    format!("Підключено: {}", lbl)
                } else {
                    format!("Від'єднано: {}", lbl)
                });
                actions.write(MechanicAction::PlayWrenchSfx);
            } else if let Some(part_id) = found_part
                && let Some(conns) = registry.part_connectors.get(&part_id)
                && !conns.is_empty()
            {
                let any_off = conns
                    .iter()
                    .filter_map(|&ce| conns_q.get(ce).ok())
                    .any(|c| !c.connected);
                let target = any_off;
                for &ce in conns {
                    if let Ok(mut c) = conns_q.get_mut(ce) {
                        c.connected = target;
                    }
                }
                actions.write(MechanicAction::PlayWrenchSfx);
                let nm = catalog::lookup_part(&part_id)
                    .map(|m| m.name_uk)
                    .unwrap_or(part_id.as_str());
                mech.notify(if target {
                    format!("Роз'єми «{}»: підключено", nm)
                } else {
                    format!("Роз'єми «{}»: від'єднано", nm)
                });
            }
        }
    }
}

pub fn handle_mechanic_actions(
    mut events: MessageReader<MechanicAction>,
    mut mech: ResMut<MechanicState>,
    mut lift: ResMut<GarageLift>,
    mut fluids: ResMut<EngineFluids>,
    mut registry: ResMut<CarAssemblyRegistry>,
    mut parts_q: Query<(&mut CarPart, &mut Visibility), Without<CollisionProxyMarker>>,
    mut col_vis_q: Query<&mut Visibility, With<CollisionProxyMarker>>,
    mut bolts_q: Query<&mut BoltFastener>,
    mut conns_q: Query<&mut WiringConnector>,
) {
    for ev in events.read() {
        match ev {
            MechanicAction::ToggleLift => {
                if lift.target_height < 0.2 {
                    lift.target_height = lift.max_height;
                    mech.notify("Підйомник: вгору (доступ до піддона та КПП 02K)");
                } else {
                    lift.target_height = 0.0;
                    mech.notify("Підйомник: вниз");
                }
            }
            MechanicAction::SetExploded(val) => {
                mech.exploded_target = val.clamp(0.0, 1.0);
                let pct = mech.exploded_target * 100.0;
                mech.notify(format!("Вибух-схема: {:.0}%", pct));
            }
            MechanicAction::ReinstallPart(part_id) => {
                let installed_set = build_installed_from_mut(&registry, &parts_q);
                let missing = catalog::missing_parents_for_install(part_id, &installed_set);
                if !missing.is_empty() {
                    let names: Vec<&str> = missing
                        .iter()
                        .take(2)
                        .map(|id| catalog::lookup_part(id).map(|m| m.name_uk).unwrap_or(id))
                        .collect();
                    mech.notify(format!("Спочатку встановіть: {}", names.join(", ")));
                    continue;
                }
                if let Some(&part_e) = registry.parts.get(part_id)
                    && let Ok((mut part, mut vis)) = parts_q.get_mut(part_e)
                {
                    part.installed = true;
                    *vis = Visibility::Inherited;
                }
                if let Some(bolts) = registry.part_bolts.get(part_id) {
                    for &be in bolts {
                        if let Ok(mut b) = bolts_q.get_mut(be) {
                            b.looseness = 0.0;
                        }
                    }
                }
                if let Some(conns) = registry.part_connectors.get(part_id) {
                    for &ce in conns {
                        if let Ok(mut c) = conns_q.get_mut(ce) {
                            c.connected = true;
                        }
                    }
                }
                mech.workbench_inventory.retain(|x| x != part_id);
                let nm = catalog::lookup_part(part_id)
                    .map(|m| m.name_uk)
                    .unwrap_or(part_id.as_str());
                mech.notify(format!("Встановлено і затягнуто: {}", nm));
            }
            MechanicAction::FillOil => {
                let oil_ok = is_part_installed(&registry, &parts_q, "Part_Block_OilPan")
                    && is_part_installed(&registry, &parts_q, "Part_Block_OilDrainPlug")
                    && is_part_installed(&registry, &parts_q, "Part_Block_OilFilter");
                if oil_ok {
                    fluids.oil_liters = EngineFluids::MAX_OIL;
                    mech.notify("Залито 4.5 л синтетичної оливи 5W-40!");
                } else {
                    mech.notify("Неможливо залити оливу: відсутній піддон, пробка або фільтр!");
                }
            }
            MechanicAction::FillCoolant => {
                let cool_ok = is_part_installed(&registry, &parts_q, "Part_AZD_WaterPump")
                    && is_part_installed(&registry, &parts_q, "Part_AZD_ThermostatHousing")
                    && is_part_installed(&registry, &parts_q, "Part_AZD_CylinderHead");
                if cool_ok {
                    fluids.coolant_liters = EngineFluids::MAX_COOLANT;
                    mech.notify("Залито 6.0 л антифризу VW G12!");
                } else {
                    mech.notify("Неможливо залити G12: перевірте ГБЦ, помпу та термостат!");
                }
            }
            MechanicAction::FillFuel => {
                fluids.fuel_liters = EngineFluids::MAX_FUEL;
                mech.notify("Заправлено 55 л бензину A-98 Super Plus!");
            }
            MechanicAction::ChargeBattery => {
                fluids.battery_volts = 12.6;
                mech.notify("Акумулятор заряджено до 12.6 В!");
            }
            MechanicAction::LoadChallengePreset => {
                // Realistic quick-build mechanic challenge: open hood, detach top-end + battery + FL wheel
                if let Some(&hood_e) = registry.parts.get("Part_Golf4_Hood")
                    && let Ok((mut h, _)) = parts_q.get_mut(hood_e)
                    && let Some(ref mut hs) = h.hinge
                {
                    hs.target_open = true;
                }
                let to_remove = [
                    "Part_InEx_ColdAirSnorkel",
                    "Part_InEx_EngineCoverAirbox",
                    "Part_AZD_IgnitionCoil_1",
                    "Part_AZD_IgnitionCoil_3",
                    "Part_Block_Dipstick",
                    "Part_Wiring_BatteryFuseBox",
                    "Part_Wiring_Battery",
                    "Part_Golf4_Wheel_FL",
                ];
                mech.workbench_inventory.clear();
                for id in to_remove {
                    if let Some(&pe) = registry.parts.get(id)
                        && let Ok((mut p, mut vis)) = parts_q.get_mut(pe)
                    {
                        p.installed = false;
                        *vis = Visibility::Hidden;
                        mech.workbench_inventory.push(id.to_owned());
                    }
                    if let Some(conns) = registry.part_connectors.get(id) {
                        for &ce in conns {
                            if let Ok(mut c) = conns_q.get_mut(ce) {
                                c.connected = false;
                            }
                        }
                    }
                }
                fluids.oil_liters = 0.0;
                fluids.coolant_liters = 0.0;
                fluids.fuel_liters = 18.0;
                mech.notify("Челендж механіка! Зберіть деталі з верстака, залийте 5W-40 / G12 і запустіть AZD!");
            }
            MechanicAction::AssembleFull100 => {
                for (mut p, mut vis) in &mut parts_q {
                    p.installed = true;
                    *vis = Visibility::Inherited;
                }
                for mut b in &mut bolts_q {
                    b.looseness = 0.0;
                }
                for mut c in &mut conns_q {
                    c.connected = true;
                }
                mech.workbench_inventory.clear();
                mech.exploded_target = 0.0;
                fluids.oil_liters = EngineFluids::MAX_OIL;
                fluids.coolant_liters = EngineFluids::MAX_COOLANT;
                fluids.fuel_liters = EngineFluids::MAX_FUEL;
                fluids.battery_volts = 12.6;
                mech.notify("Golf Mk4 1.6 16V AZD зібрано на 100%, усі болти затягнуто, рідини в нормі!");
            }
            MechanicAction::ToggleColliders => {
                registry.show_colliders = !registry.show_colliders;
                for mut v in &mut col_vis_q {
                    *v = if registry.show_colliders {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                }
                mech.notify(if registry.show_colliders {
                    "Col_* колізійні проксі: ПОКАЗАНО"
                } else {
                    "Col_* колізійні проксі: ПРИХОВАНО"
                });
            }
            MechanicAction::PlayWrenchSfx => {}
        }
    }
}

pub fn animate_hinges_and_exploded_view(
    time: Res<Time>,
    mut mech: ResMut<MechanicState>,
    mut parts_q: Query<(&mut CarPart, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    let lerp_t = (dt * 6.5).min(1.0);
    mech.exploded_current = mech.exploded_current + (mech.exploded_target - mech.exploded_current) * lerp_t;
    if mech.toast_timer > 0.0 {
        mech.toast_timer = (mech.toast_timer - dt).max(0.0);
    }

    let exp = mech.exploded_current;
    for (mut part, mut tf) in &mut parts_q {
        let exp_offset = catalog::lookup_part(&part.id)
            .map(|m| m.exploded_offset_gltf)
            .unwrap_or(Vec3::ZERO);

        let base_rot = part.base_rotation;
        if let Some(ref mut hinge) = part.hinge {
            let tgt = hinge.target_angle();
            hinge.angle = hinge.angle + (tgt - hinge.angle) * (dt * 7.5).min(1.0);
            tf.rotation = base_rot * hinge.rotation_offset();
        }

        // Only overwrite translation for non-piston/non-conrod parts here; powertrain updates pistons
        let is_recip = matches!(
            part.spin_role,
            Some(catalog::SpinRole::Piston { .. }) | Some(catalog::SpinRole::ConRod { .. })
        );
        if !is_recip {
            tf.translation = part.base_translation + exp_offset * exp;
        }
        tf.scale = part.base_scale;
    }
}

fn count_tight_bolts(
    registry: &CarAssemblyRegistry,
    part_id: &str,
    bolts_q: &Query<&mut BoltFastener>,
) -> usize {
    let Some(list) = registry.part_bolts.get(part_id) else {
        return 0;
    };
    list.iter()
        .filter_map(|&e| bolts_q.get(e).ok())
        .filter(|b| b.looseness < 0.92)
        .count()
}

fn build_installed_from_mut(
    registry: &CarAssemblyRegistry,
    parts_q: &Query<(&mut CarPart, &mut Visibility), impl bevy::ecs::query::QueryFilter>,
) -> HashSet<String> {
    let mut set = HashSet::new();
    for (id, &e) in &registry.parts {
        if let Ok((p, _)) = parts_q.get(e)
            && p.installed
        {
            set.insert(id.clone());
        }
    }
    set
}

fn is_part_installed(
    registry: &CarAssemblyRegistry,
    parts_q: &Query<(&mut CarPart, &mut Visibility), impl bevy::ecs::query::QueryFilter>,
    part_id: &str,
) -> bool {
    registry
        .parts
        .get(part_id)
        .and_then(|&e| parts_q.get(e).ok())
        .map(|(p, _)| p.installed)
        .unwrap_or(false)
}

fn apply_fluid_drain_on_removal(
    part_id: &str,
    fluids: &mut EngineFluids,
    mech: &mut MechanicState,
) {
    match part_id {
        "Part_Block_OilPan" | "Part_Block_OilDrainPlug" | "Part_Block_OilFilter" => {
            if fluids.oil_liters > 0.05 {
                fluids.oil_liters = 0.0;
                mech.notify("Увага: моторна олива 5W-40 витекла!");
            }
        }
        "Part_AZD_WaterPump" | "Part_AZD_ThermostatHousing" | "Part_AZD_CylinderHead" => {
            if fluids.coolant_liters > 0.05 {
                fluids.coolant_liters = 0.0;
                mech.notify("Увага: антифриз G12 злився!");
            }
        }
        _ => {}
    }
}

pub fn installed_snapshot(
    registry: &CarAssemblyRegistry,
    parts_q: &Query<&CarPart>,
) -> HashSet<String> {
    installed_part_set(registry, parts_q)
}
