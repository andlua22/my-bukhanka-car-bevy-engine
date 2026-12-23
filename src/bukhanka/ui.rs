pub mod hud;
mod icons;
mod loading;
pub mod main_menu;
pub mod settings_panel;
pub mod theme;

#[cfg(test)]
pub(crate) use loading::loading_status;

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button, observe};
use bevy::window::PrimaryWindow;

use super::assets::{BukhankaRegistry, WheelCorner};
use super::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use super::engine_sim::EngineSimState;
use super::environment::{GarageLightsState, MudPatchZones};
use super::flexible_wiring::FlexibleWiringState;
use super::fluids::VehicleFluids;
use super::i18n::{Loc, LocKey};
use super::player::{FirstPersonPlayer, LookCaptureState};
use super::state::PlayState;
use super::tire_physics::VehicleTiresState;

#[derive(Resource, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuTab {
    #[default]
    Diagnostics,
    Map,
    Controls,
    Settings,
}

#[derive(Component)]
struct NavMenuOverlay;

#[derive(Component, Clone, Copy)]
struct TabPanel(MenuTab);

#[derive(Component, Clone, Copy)]
struct TabHeaderBtn(MenuTab);

// Diagnostics live widgets
#[derive(Component)]
struct DiagEngineSummaryText;

#[derive(Component)]
struct DiagTireCardText(usize); // 0..4 (FL,FR,RL,RR), 4 = Spare

#[derive(Component)]
struct DiagFluidBarFill(u8); // 0=Oil, 1=Coolant, 2=FuelL, 3=FuelR

#[derive(Component)]
struct DiagFluidText(u8);

#[derive(Component)]
struct DiagAlertsText;

// Map live markers
#[derive(Component)]
struct MapPlayerMarker;

#[derive(Component)]
struct MapVanMarker;

#[derive(Component)]
struct MapCoordText;

// Settings status text
#[derive(Component)]
struct SettingsStatusText;

#[derive(Component, Clone, Copy)]
enum MenuAction {
    Resume,
    Weather(WeatherPreset),
    TimePreset(f32),
    FovPreset(f32),
    ToggleSsao,
    ToggleFog,
    ToggleShadows,
    ToggleShopLamps,
    ResetVehicle,
    Quit,
}

/// Polished, dark translucent native Bevy UI (zero egui, zero raw debug bar).
pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            theme::ThemePlugin,
            loading::LoadingPlugin,
            main_menu::MainMenuPlugin,
            settings_panel::SettingsPanelPlugin,
            hud::HudPlugin,
        ));
        app.init_resource::<MenuTab>()
            .add_systems(Startup, setup_ui)
            .add_systems(
                Update,
                (
                    translate_window_title,
                    update_nav_menu_visibility,
                    update_diagnostics_tab,
                    update_map_tab,
                    style_buttons,
                ),
            );
    }
}

const COL_CARD: Color = Color::srgba(0.095, 0.115, 0.098, 0.92);
const COL_BORDER: Color = Color::srgba(0.58, 0.62, 0.48, 0.36);
const COL_AMBER: Color = Color::srgb(0.86, 0.69, 0.32);
const COL_SAGE: Color = Color::srgb(0.52, 0.72, 0.36);
const COL_ALERT: Color = Color::srgb(0.88, 0.32, 0.28);
const COL_TEXT: Color = Color::srgb(0.93, 0.92, 0.86);
const COL_MUTED: Color = Color::srgb(0.68, 0.72, 0.64);

fn spawn_action_btn(
    parent: &mut ChildSpawnerCommands,
    font: &FontSource,
    label: &str,
    action: MenuAction,
) {
    parent.spawn((
        Button,
        Hovered::default(),
        action,
        Node {
            padding: UiRect::axes(px(12), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(6)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.14, 0.165, 0.14, 0.95)),
        BorderColor::all(COL_BORDER),
        observe(
            move |_ev: On<Activate>,
                  mut capture: ResMut<LookCaptureState>,
                  mut atmos: ResMut<AtmosControlState>,
                  mut lights: ResMut<GarageLightsState>,
                  mut sim: ResMut<EngineSimState>,
                  play: Option<ResMut<NextState<PlayState>>>,
                  mut van_q: Query<
                      (
                          &mut avian3d::prelude::Position,
                          &mut avian3d::prelude::Rotation,
                          &mut avian3d::prelude::LinearVelocity,
                          &mut avian3d::prelude::AngularVelocity,
                      ),
                      With<super::assets::BukhankaRoot>,
                  >,
                  mut exit: MessageWriter<AppExit>| {
                match action {
                    MenuAction::Resume => {
                        capture.menu_open = false;
                        capture.captured = true;
                        if let Some(mut play) = play {
                            play.set(PlayState::Running);
                        }
                    }
                    MenuAction::Weather(preset) => apply_weather_preset(&mut atmos, preset),
                    MenuAction::TimePreset(h) => {
                        atmos.hour = h;
                        atmos.dirty = true;
                    }
                    MenuAction::FovPreset(fov) => capture.base_fov_deg = fov,
                    MenuAction::ToggleSsao => {
                        atmos.ssao_enabled = !atmos.ssao_enabled;
                        atmos.dirty = true;
                    }
                    MenuAction::ToggleFog => {
                        atmos.fog_enabled = !atmos.fog_enabled;
                        atmos.dirty = true;
                    }
                    MenuAction::ToggleShadows => {
                        atmos.shadows_enabled = !atmos.shadows_enabled;
                        atmos.dirty = true;
                    }
                    MenuAction::ToggleShopLamps => lights.on = !lights.on,
                    MenuAction::ResetVehicle => {
                        sim.veh_pos = Vec3::new(0.0, 0.04, 0.0);
                        sim.veh_yaw = 0.0;
                        sim.veh_speed = 0.0;
                        sim.veh_pitch = 0.0;
                        sim.veh_roll = 0.0;
                        sim.handbrake = true;
                        sim.gear = 0;
                        sim.lever_gap = (-1, 1);
                        if let Ok((mut p, mut r, mut lv, mut av)) = van_q.single_mut() {
                            p.0 = Vec3::new(0.0, 0.04, 0.0);
                            r.0 = Quat::IDENTITY;
                            lv.0 = Vec3::ZERO;
                            av.0 = Vec3::ZERO;
                        }
                    }
                    MenuAction::Quit => {
                        exit.write(AppExit::Success);
                    }
                }
            },
        ),
        children![(
            Text::new(label.to_owned()),
            TextFont {
                font: font.clone(),
                font_size: FontSize::Px(12.5),
                ..default()
            },
            TextColor(COL_TEXT),
        )],
    ));
}

fn spawn_tab_btn(parent: &mut ChildSpawnerCommands, font: &FontSource, label: &str, tab: MenuTab) {
    parent.spawn((
        Button,
        Hovered::default(),
        TabHeaderBtn(tab),
        Node {
            padding: UiRect::axes(px(16), px(9)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(6)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.11, 0.13, 0.11, 0.90)),
        BorderColor::all(COL_BORDER),
        observe(move |_ev: On<Activate>, mut active: ResMut<MenuTab>| {
            *active = tab;
        }),
        children![(
            Text::new(label.to_owned()),
            TextFont {
                font: font.clone(),
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(COL_TEXT),
        )],
    ));
}

fn setup_ui(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mud: Res<MudPatchZones>,
    tires: Res<VehicleTiresState>,
) {
    let font_reg: FontSource = asset_server.load("fonts/NotoSans-Regular.ttf").into();
    let font_bold: FontSource = asset_server.load("fonts/NotoSans-Bold.ttf").into();
    let font_mono: FontSource = asset_server.load("fonts/NotoSansMono-Bold.ttf").into();

    // === 7. TABBED NAVIGATION MENU (`Tab` / `Esc`) ===
    commands
        .spawn((
            Name::new("Menu_NavOverlay"),
            NavMenuOverlay,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.022, 0.028, 0.024, 0.88)),
            Visibility::Hidden,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: px(820),
                    height: px(520),
                    padding: UiRect::all(px(20)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(12)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(14),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.06, 0.075, 0.065, 0.96)),
                BorderColor::all(Color::srgba(0.62, 0.66, 0.50, 0.48)),
            ))
            .with_children(|card| {
                // Header + Tab Strip
                card.spawn(Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("UAZ-452 BUKHANKA"),
                        TextFont { font: font_bold.clone(), font_size: FontSize::Px(17.0), ..default() },
                        TextColor(COL_AMBER),
                    ));
                    hdr.spawn(Node { column_gap: px(8), ..default() }).with_children(|tabs| {
                        spawn_tab_btn(tabs, &font_bold, "Diagnostics", MenuTab::Diagnostics);
                        spawn_tab_btn(tabs, &font_bold, "Map", MenuTab::Map);
                        spawn_tab_btn(tabs, &font_bold, "Controls", MenuTab::Controls);
                        spawn_tab_btn(tabs, &font_bold, "Settings", MenuTab::Settings);
                    });
                });

                // --- TAB 1: VEHICLE DIAGNOSTICS (Стан Буханки) ---
                card.spawn((
                    TabPanel(MenuTab::Diagnostics),
                    Node {
                        width: percent(100),
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: px(12),
                        ..default()
                    },
                ))
                .with_children(|p| {
                    p.spawn((
                        Node {
                            padding: UiRect::all(px(12)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(8)),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            ..default()
                        },
                        BackgroundColor(COL_CARD),
                        BorderColor::all(COL_BORDER),
                        children![
                            (
                                Text::new("ENGINE & ELECTRICAL STATUS  (Стан двигуна)"),
                                TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() },
                                TextColor(COL_AMBER),
                            ),
                            (
                                DiagEngineSummaryText,
                                Text::new("Loading telemetry..."),
                                TextFont { font: font_mono.clone(), font_size: FontSize::Px(12.0), ..default() },
                                TextColor(COL_TEXT),
                            ),
                        ],
                    ));

                    // Fluids & Tires 2-column row
                    p.spawn(Node {
                        width: percent(100),
                        column_gap: px(12),
                        flex_grow: 1.0,
                        ..default()
                    })
                    .with_children(|cols| {
                        // Left: Fluids bars
                        cols.spawn((
                            Node {
                                width: percent(48),
                                padding: UiRect::all(px(12)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(8)),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(9),
                                ..default()
                            },
                            BackgroundColor(COL_CARD),
                            BorderColor::all(COL_BORDER),
                        ))
                        .with_children(|fl| {
                            fl.spawn((
                                Text::new("FLUID LEVELS  (Рідини)"),
                                TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() },
                                TextColor(COL_AMBER),
                            ));
                            for (idx, lbl, col) in [
                                (0u8, "Motor Oil", Color::srgb(0.82, 0.62, 0.24)),
                                (1u8, "Coolant", Color::srgb(0.22, 0.72, 0.78)),
                                (2u8, "Fuel Tank L", Color::srgb(0.56, 0.76, 0.36)),
                                (3u8, "Fuel Tank R", Color::srgb(0.56, 0.76, 0.36)),
                            ] {
                                fl.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(3), ..default() })
                                    .with_children(|row| {
                                        row.spawn((
                                            DiagFluidText(idx),
                                            Text::new(lbl),
                                            TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.5), ..default() },
                                            TextColor(COL_TEXT),
                                        ));
                                        row.spawn((
                                            Node {
                                                width: percent(100),
                                                height: px(7),
                                                border_radius: BorderRadius::all(px(3)),
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.20, 0.22, 0.20, 0.90)),
                                            children![(
                                                DiagFluidBarFill(idx),
                                                Node { width: percent(60), height: percent(100), border_radius: BorderRadius::all(px(3)), ..default() },
                                                BackgroundColor(col),
                                            )],
                                        ));
                                    });
                            }
                        });

                        // Right: 4-wheel + Spare Tire pressure grid
                        cols.spawn((
                            Node {
                                width: percent(52),
                                padding: UiRect::all(px(12)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(8)),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(8),
                                ..default()
                            },
                            BackgroundColor(COL_CARD),
                            BorderColor::all(COL_BORDER),
                        ))
                        .with_children(|tr| {
                            tr.spawn((
                                Text::new("TIRES & PRESSURES  (Шини 225/75 R16)"),
                                TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() },
                                TextColor(COL_AMBER),
                            ));
                            tr.spawn(Node {
                                flex_wrap: FlexWrap::Wrap,
                                column_gap: px(8),
                                row_gap: px(8),
                                ..default()
                            })
                            .with_children(|grid| {
                                for (idx, nm) in [(0, "FL"), (1, "FR"), (2, "RL"), (3, "RR"), (4, "SPARE")] {
                                    grid.spawn((
                                        Node {
                                            width: px(166),
                                            padding: UiRect::axes(px(10), px(8)),
                                            border: UiRect::all(px(1)),
                                            border_radius: BorderRadius::all(px(6)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.07, 0.085, 0.075, 0.95)),
                                        BorderColor::all(COL_BORDER),
                                        children![(
                                            DiagTireCardText(idx),
                                            Text::new(format!("{nm}: 2.2 bar")),
                                            TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.0), ..default() },
                                            TextColor(COL_TEXT),
                                        )],
                                    ));
                                }
                            });
                        });
                    });

                    p.spawn((
                        Node {
                            padding: UiRect::axes(px(12), px(8)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(6)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.11, 0.09, 0.07, 0.90)),
                        BorderColor::all(Color::srgba(0.86, 0.69, 0.32, 0.40)),
                        children![(
                            DiagAlertsText,
                            Text::new("Active faults: None"),
                            TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.5), ..default() },
                            TextColor(COL_SAGE),
                        )],
                    ));
                });

                // --- TAB 2: MAP & NAVIGATION (Карта) ---
                card.spawn((
                    TabPanel(MenuTab::Map),
                    Node {
                        width: percent(100),
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(10),
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .with_children(|mp| {
                    mp.spawn((
                        Node {
                            width: px(420),
                            height: px(320),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(8)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.08, 0.11, 0.08, 0.96)),
                        BorderColor::all(COL_BORDER),
                    ))
                    .with_children(|canvas| {
                        let map_px = |wx: f32, wz: f32| -> (f32, f32) {
                            let u = ((wx + 45.0) / 90.0).clamp(0.0, 1.0);
                            let v = 1.0 - ((wz + 12.0) / 88.0).clamp(0.0, 1.0);
                            (u * 420.0, v * 320.0)
                        };

                        for z_i in (12..=72).step_by(3) {
                            let z = z_i as f32;
                            let rx = ((z - 12.0).max(0.0) * 0.055).sin() * 6.5;
                            let (mx, my) = map_px(rx, z);
                            canvas.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: px(mx - 8.0),
                                    top: px(my - 4.0),
                                    width: px(16.0),
                                    height: px(8.0),
                                    border_radius: BorderRadius::all(px(3)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.46, 0.36, 0.24, 0.72)),
                            ));
                        }

                        for &(mz, rad) in &mud.zones {
                            let (mx, my) = map_px(mz.x, mz.y);
                            let d = (rad / 90.0 * 420.0 * 2.0).max(16.0);
                            canvas.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: px(mx - d * 0.5),
                                    top: px(my - d * 0.5),
                                    width: px(d),
                                    height: px(d),
                                    border_radius: BorderRadius::MAX,
                                    border: UiRect::all(px(1)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.28, 0.20, 0.12, 0.72)),
                                BorderColor::all(Color::srgba(0.62, 0.45, 0.26, 0.55)),
                            ));
                        }

                        for &hz in &tires.hazard_positions {
                            let (mx, my) = map_px(hz.x, hz.y);
                            canvas.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: px(mx - 3.0),
                                    top: px(my - 3.0),
                                    width: px(6.0),
                                    height: px(6.0),
                                    border_radius: BorderRadius::MAX,
                                    ..default()
                                },
                                BackgroundColor(COL_ALERT),
                            ));
                        }

                        let (gx, gy) = map_px(0.0, 0.0);
                        canvas.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(gx - 22.0),
                                top: px(gy - 18.0),
                                width: px(44.0),
                                height: px(36.0),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(3)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.32, 0.34, 0.34, 0.85)),
                            BorderColor::all(COL_TEXT),
                            children![(
                                Text::new("G"),
                                TextFont { font: font_bold.clone(), font_size: FontSize::Px(10.0), ..default() },
                                TextColor(COL_TEXT),
                            )],
                        ));

                        let (hx, hy) = map_px(0.0, 44.0);
                        canvas.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(hx - 14.0),
                                top: px(hy - 8.0),
                                padding: UiRect::axes(px(4), px(1)),
                                border_radius: BorderRadius::all(px(3)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.20, 0.36, 0.20, 0.90)),
                            children![(
                                Text::new("HILL"),
                                TextFont { font: font_mono.clone(), font_size: FontSize::Px(9.0), ..default() },
                                TextColor(COL_SAGE),
                            )],
                        ));

                        canvas.spawn((
                            MapVanMarker,
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(gx - 7.0),
                                top: px(gy - 7.0),
                                width: px(14.0),
                                height: px(14.0),
                                border_radius: BorderRadius::all(px(3)),
                                border: UiRect::all(px(1)),
                                ..default()
                            },
                            BackgroundColor(COL_SAGE),
                            BorderColor::all(Color::BLACK),
                        ));

                        canvas.spawn((
                            MapPlayerMarker,
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(gx - 5.0),
                                top: px(gy - 5.0),
                                width: px(10.0),
                                height: px(10.0),
                                border_radius: BorderRadius::MAX,
                                border: UiRect::all(px(1)),
                                ..default()
                            },
                            BackgroundColor(COL_AMBER),
                            BorderColor::all(Color::BLACK),
                        ));
                    });

                    mp.spawn((
                        MapCoordText,
                        Text::new("Legend:  Yellow = Player  ·  Green = UAZ-452  ·  Brown = Mud  ·  Red = Sharp Rocks/Nails"),
                        TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.0), ..default() },
                        TextColor(COL_MUTED),
                    ));
                    spawn_action_btn(mp, &font_bold, "Reset Van to Garage", MenuAction::ResetVehicle);
                });

                // --- TAB 3: CONTROLS & GUIDE (Керування) ---
                card.spawn((
                    TabPanel(MenuTab::Controls),
                    Node {
                        width: percent(100),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .with_children(|cg| {
                    let cards = [
                        ("MOVEMENT & CAMERA", "WASD: Walk / Strafe\nShift: Sprint  |  C / Ctrl: Crouch\nSpace: Jump\nMouse / Arrows: Look\nRMB (Hold): Zoom / Drag Look\nTab / Esc: Menu"),
                        ("MECHANIC & TOOLS", "E / LMB: Use, Pickup, Bolt, Unplug\nShift + E/LMB: Loosen Bolt / Reverse\nQ: Drop held item  |  Shift+Q: Toss\nF: Pack/Unpack or Enter Cab\nB: Wear / Place Backpack\nH: Socket off the ratchet"),
                        ("FLUIDS & TIRES", "Hold LMB / R: Pour Oil/Coolant/Fuel\nG (at Bottle Jack): Pump / Lower Axle\nCross Lug Wrench: Remove 5 Lug Nuts\nFoot Pump: Patch & Inflate Tires\nShop Rag: Wipe Floor Spills"),
                        ("DRIVING & 4×4 CAB", "F: Enter / Exit Cab (left door)\nI: Ignition  |  Hold X: Starter\nQ / E: Shift Gear (R/N/1–4)\nT: 2WD / 4WD H / 4WD L\nV: Fuel Tank L/R  |  Space: Handbrake\nL: Headlights  |  Z/C: Choke"),
                    ];
                    for (title, body) in cards {
                        cg.spawn((
                            Node {
                                width: percent(100),
                                padding: UiRect::all(px(10)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(8)),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(4),
                                ..default()
                            },
                            BackgroundColor(COL_CARD),
                            BorderColor::all(COL_BORDER),
                            children![
                                (
                                    Text::new(title),
                                    TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() },
                                    TextColor(COL_AMBER),
                                ),
                                (
                                    Text::new(body),
                                    TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.0), ..default() },
                                    TextColor(COL_TEXT),
                                ),
                            ],
                        ));
                    }
                });

                // --- TAB 4: SETTINGS & WEATHER (Налаштування) ---
                card.spawn((
                    TabPanel(MenuTab::Settings),
                    Node {
                        width: percent(100),
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: px(12),
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .with_children(|st| {
                    st.spawn((
                        SettingsStatusText,
                        Text::new("Weather: Clear  |  10:30  |  SSAO ON  |  Fog ON"),
                        TextFont { font: font_mono.clone(), font_size: FontSize::Px(12.0), ..default() },
                        TextColor(COL_SAGE),
                    ));
                    st.spawn((Text::new("WEATHER PRESETS  (bevy_atmos)"), TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() }, TextColor(COL_AMBER)));
                    st.spawn(Node { column_gap: px(8), flex_wrap: FlexWrap::Wrap, ..default() }).with_children(|r| {
                        spawn_action_btn(r, &font_reg, "Clear", MenuAction::Weather(WeatherPreset::Clear));
                        spawn_action_btn(r, &font_reg, "Overcast", MenuAction::Weather(WeatherPreset::Overcast));
                        spawn_action_btn(r, &font_reg, "Foggy Morning", MenuAction::Weather(WeatherPreset::FoggyMorning));
                        spawn_action_btn(r, &font_reg, "Rain", MenuAction::Weather(WeatherPreset::Rain));
                        spawn_action_btn(r, &font_reg, "Snowfall", MenuAction::Weather(WeatherPreset::Snowfall));
                    });
                    st.spawn((Text::new("TIME OF DAY"), TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() }, TextColor(COL_AMBER)));
                    st.spawn(Node { column_gap: px(8), flex_wrap: FlexWrap::Wrap, ..default() }).with_children(|r| {
                        spawn_action_btn(r, &font_reg, "06:30 Dawn", MenuAction::TimePreset(6.5));
                        spawn_action_btn(r, &font_reg, "10:30 Morning", MenuAction::TimePreset(10.5));
                        spawn_action_btn(r, &font_reg, "13:00 Noon", MenuAction::TimePreset(13.0));
                        spawn_action_btn(r, &font_reg, "17:45 Dusk", MenuAction::TimePreset(17.75));
                        spawn_action_btn(r, &font_reg, "22:30 Night", MenuAction::TimePreset(22.5));
                    });
                    st.spawn((Text::new("GRAPHICS & CAMERA FOV"), TextFont { font: font_bold.clone(), font_size: FontSize::Px(12.0), ..default() }, TextColor(COL_AMBER)));
                    st.spawn(Node { column_gap: px(8), flex_wrap: FlexWrap::Wrap, row_gap: px(6), ..default() }).with_children(|r| {
                        spawn_action_btn(r, &font_reg, "Toggle SSAO", MenuAction::ToggleSsao);
                        spawn_action_btn(r, &font_reg, "Toggle Fog", MenuAction::ToggleFog);
                        spawn_action_btn(r, &font_reg, "Toggle Shadows", MenuAction::ToggleShadows);
                        spawn_action_btn(r, &font_reg, "Shop Lamps", MenuAction::ToggleShopLamps);
                        spawn_action_btn(r, &font_reg, "FOV 65°", MenuAction::FovPreset(65.0));
                        spawn_action_btn(r, &font_reg, "FOV 72°", MenuAction::FovPreset(72.0));
                        spawn_action_btn(r, &font_reg, "FOV 82°", MenuAction::FovPreset(82.0));
                        spawn_action_btn(r, &font_reg, "FOV 90°", MenuAction::FovPreset(90.0));
                    });
                    st.spawn((Text::new("Press F9 anytime for live bevy_atmos shader knobs editor."), TextFont { font: font_reg.clone(), font_size: FontSize::Px(11.0), ..default() }, TextColor(COL_MUTED)));
                });

                // Footer Resume / Quit
                card.spawn(Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                })
                .with_children(|ft| {
                    spawn_action_btn(ft, &font_bold, "Resume  (Tab / Esc)", MenuAction::Resume);
                    spawn_action_btn(ft, &font_reg, "Quit Game", MenuAction::Quit);
                });
            });
        });
}

fn translate_window_title(loc: Res<Loc>, mut window: Query<&mut Window, With<PrimaryWindow>>) {
    if loc.is_changed()
        && let Ok(mut window) = window.single_mut()
    {
        window.title = loc.text(LocKey::WindowTitle).to_owned();
    }
}

fn update_nav_menu_visibility(
    capture: Res<LookCaptureState>,
    play: Option<Res<State<PlayState>>>,
    active_tab: Res<MenuTab>,
    atmos: Res<AtmosControlState>,
    loc: Res<Loc>,
    mut menu_q: Query<&mut Visibility, (With<NavMenuOverlay>, Without<TabPanel>)>,
    mut tabs_q: Query<(&TabPanel, &mut Visibility), Without<NavMenuOverlay>>,
    mut tab_btns: Query<(&TabHeaderBtn, &mut BorderColor, &mut BackgroundColor)>,
    mut st_q: Query<&mut Text, With<SettingsStatusText>>,
) {
    // The main menu frees the cursor too, and is not this one.
    let open = play.is_some_and(|p| *p.get() == PlayState::Overlay);
    if let Ok(mut vis) = menu_q.single_mut() {
        *vis = if open { Visibility::Visible } else { Visibility::Hidden };
    }
    // Tab panels carry an explicit `Visibility`, so they have to be hidden here as well —
    // hiding only the overlay left the diagnostics cards floating over the world after Esc.
    for (tp, mut vis) in &mut tabs_q {
        *vis = if open && tp.0 == *active_tab {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if !open {
        return;
    }
    for (btn, mut bc, mut bg) in &mut tab_btns {
        if btn.0 == *active_tab {
            bc.set_all(COL_AMBER);
            bg.0 = Color::srgba(0.18, 0.21, 0.16, 0.96);
        } else {
            bc.set_all(COL_BORDER);
            bg.0 = Color::srgba(0.11, 0.13, 0.11, 0.85);
        }
    }
    if let Ok(mut t) = st_q.single_mut() {
        let h = atmos.hour.floor() as u32;
        let m = (atmos.hour.fract() * 60.0).floor() as u32;
        **t = format!(
            "Weather: {}  |  {:02}:{:02}  |  Wet {:.0}%  |  SSAO {}  |  Fog {}  |  Shd {}  |  FOV {:.0}°",
            loc.text(atmos.preset.key()),
            h,
            m,
            atmos.wetness * 100.0,
            if atmos.ssao_enabled { "ON" } else { "OFF" },
            if atmos.fog_enabled { "ON" } else { "OFF" },
            if atmos.shadows_enabled { "ON" } else { "OFF" },
            capture.base_fov_deg,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn update_diagnostics_tab(
    capture: Res<LookCaptureState>,
    active_tab: Res<MenuTab>,
    sim: Res<EngineSimState>,
    fluids: Res<VehicleFluids>,
    tires: Res<VehicleTiresState>,
    wiring: Res<FlexibleWiringState>,
    mass: Res<super::vehicle_mass::VehicleMassReadout>,
    registry: Res<BukhankaRegistry>,
    loc: Res<Loc>,
    mut eng_q: Query<&mut Text, (With<DiagEngineSummaryText>, Without<DiagAlertsText>, Without<DiagTireCardText>, Without<DiagFluidText>)>,
    mut al_q: Query<(&mut Text, &mut TextColor), (With<DiagAlertsText>, Without<DiagEngineSummaryText>, Without<DiagTireCardText>, Without<DiagFluidText>)>,
    mut tire_q: Query<(&DiagTireCardText, &mut Text, &mut TextColor), (Without<DiagEngineSummaryText>, Without<DiagAlertsText>, Without<DiagFluidText>)>,
    mut fl_txt_q: Query<(&DiagFluidText, &mut Text), (Without<DiagEngineSummaryText>, Without<DiagAlertsText>, Without<DiagTireCardText>)>,
    mut fl_bar_q: Query<(&DiagFluidBarFill, &mut Node)>,
) {
    if !capture.menu_open || *active_tab != MenuTab::Diagnostics {
        return;
    }
    if let Ok(mut e) = eng_q.single_mut() {
        **e = format!(
            "RPM: {:4.0}  Temp: {:4.1}°C  Oil: {:.2}b  Bat: {:.1}V  Mass: {:.0}kg  CoM:({:.2},{:.2},{:.2})\nFilters -> Air {:.0}% · Fuel {:.0}% · Oil {:.0}% · V-Belt {} · Cables: {} ({} off) · Parts: {}",
            sim.rpm,
            sim.coolant_temp_c,
            sim.oil_pressure_bar,
            sim.battery_volts,
            mass.total_mass_kg,
            mass.com_local.x,
            mass.com_local.y,
            mass.com_local.z,
            sim.air_filter_ok * 100.0,
            sim.fuel_filter_ok * 100.0,
            sim.oil_filter_ok * 100.0,
            if sim.has_v_belt { "OK" } else { "MISSING" },
            wiring.active_cable_count,
            wiring.disconnected_count,
            registry.parts_count,
        );
    }
    for (tf, mut txt) in &mut fl_txt_q {
        **txt = match tf.0 {
            0 => format!("Motor Oil     {:.1} / {:.1} L", fluids.oil_liters, fluids.oil_max_liters),
            1 => format!("Coolant       {:.1} / {:.1} L", fluids.coolant_liters, fluids.coolant_max_liters),
            2 => format!("Fuel Tank L   {:.1} / {:.0} L{}", fluids.fuel_left_liters, fluids.fuel_tank_max, if fluids.fuel_valve == super::fluids::FuelTankSelect::Left { " *" } else { "" }),
            _ => format!("Fuel Tank R   {:.1} / {:.0} L{}", fluids.fuel_right_liters, fluids.fuel_tank_max, if fluids.fuel_valve == super::fluids::FuelTankSelect::Right { " *" } else { "" }),
        };
    }
    for (fb, mut node) in &mut fl_bar_q {
        let ratio = match fb.0 {
            0 => fluids.oil_liters / fluids.oil_max_liters,
            1 => fluids.coolant_liters / fluids.coolant_max_liters,
            2 => fluids.fuel_left_liters / fluids.fuel_tank_max,
            _ => fluids.fuel_right_liters / fluids.fuel_tank_max,
        };
        node.width = percent((ratio * 100.0).clamp(0.0, 100.0));
    }
    for (tc, mut txt, mut col) in &mut tire_q {
        if tc.0 < 4 {
            let s = &tires.tires[tc.0];
            let nm = match s.corner {
                WheelCorner::FrontLeft => "FL",
                WheelCorner::FrontRight => "FR",
                WheelCorner::RearLeft => "RL",
                WheelCorner::RearRight => "RR",
            };
            let tag = if s.punctured {
                "PUNCTURED!"
            } else if s.pressure_bar < 1.2 {
                "LOW!"
            } else {
                "OK"
            };
            **txt = format!("{nm}: {:.2} bar  ({tag})\nWear {:.0}%  Grip {:.0}%", s.pressure_bar, s.tread_wear * 100.0, s.grip_multiplier * 100.0);
            col.0 = if s.punctured || s.pressure_bar < 1.0 {
                COL_ALERT
            } else if s.pressure_bar < 1.7 {
                COL_AMBER
            } else {
                COL_TEXT
            };
        } else {
            **txt = format!("SPARE: {:.2} bar\n{}", tires.spare_pressure_bar, if tires.spare_available { "Ready under rear" } else { "Swapped" });
            col.0 = COL_SAGE;
        }
    }
    if let Ok((mut at, mut ac)) = al_q.single_mut() {
        let mut faults = Vec::new();
        if let Some(reason) = &sim.missing_reason { faults.push(loc.format(reason)); }
        if tires.any_punctured() { faults.push("Punctured / Flat tire detected!".to_owned()); }
        if wiring.disconnected_count > 0 { faults.push(format!("{} wiring cable(s) unplugged!", wiring.disconnected_count)); }
        for (rate, what) in [
            (fluids.oil_leak_rate_lps, "Oil"),
            (fluids.coolant_leak_rate_lps, "Coolant"),
            (fluids.fuel_leak_rate_lps, "Fuel"),
        ] {
            if rate > 0.0 {
                faults.push(format!("{what} is leaking!"));
            }
        }
        if sim.overheating { faults.push("Radiator OVERHEATING!".to_owned()); }
        if sim.gasket_blown { faults.push("Head gasket BLOWN: fit a new one.".to_owned()); }
        if sim.seized { faults.push("Engine SEIZED: new pistons and rods.".to_owned()); }
        if faults.is_empty() {
            **at = "All systems nominal — ready to drive!".to_owned();
            ac.0 = COL_SAGE;
        } else {
            **at = format!("FAULTS:  {}", faults.join("  |  "));
            ac.0 = COL_ALERT;
        }
    }
}

fn update_map_tab(
    capture: Res<LookCaptureState>,
    active_tab: Res<MenuTab>,
    player_q: Query<&GlobalTransform, With<FirstPersonPlayer>>,
    sim: Res<EngineSimState>,
    mut p_dot: Query<&mut Node, (With<MapPlayerMarker>, Without<MapVanMarker>)>,
    mut v_dot: Query<&mut Node, (With<MapVanMarker>, Without<MapPlayerMarker>)>,
    mut coord_q: Query<&mut Text, With<MapCoordText>>,
) {
    if !capture.menu_open || *active_tab != MenuTab::Map {
        return;
    }
    let map_px = |wx: f32, wz: f32| -> (f32, f32) {
        let u = ((wx + 45.0) / 90.0).clamp(0.0, 1.0);
        let v = 1.0 - ((wz + 12.0) / 88.0).clamp(0.0, 1.0);
        (u * 420.0, v * 320.0)
    };
    let (vx, vy) = map_px(sim.veh_pos.x, sim.veh_pos.z);
    if let Ok(mut vn) = v_dot.single_mut() {
        vn.left = px(vx - 7.0);
        vn.top = px(vy - 7.0);
    }
    if let Ok(pgtf) = player_q.single() {
        let p = pgtf.translation();
        let (mx, my) = map_px(p.x, p.z);
        if let Ok(mut pn) = p_dot.single_mut() {
            pn.left = px(mx - 5.0);
            pn.top = px(my - 5.0);
        }
        if let Ok(mut ct) = coord_q.single_mut() {
            **ct = format!(
                "Player ({:.0}, {:.0})   ·   UAZ-452 ({:.0}, {:.0})   ·   Brown = Mud   ·   Red = Sharp Rocks/Nails",
                p.x, p.z, sim.veh_pos.x, sim.veh_pos.z
            );
        }
    }
}

fn style_buttons(
    mut q: Query<(&Hovered, Has<Pressed>, &mut BackgroundColor), (With<Button>, Without<TabHeaderBtn>)>,
) {
    for (hov, pressed, mut bg) in &mut q {
        bg.0 = match (pressed, hov.get()) {
            (true, _) => Color::srgba(0.32, 0.39, 0.24, 0.96),
            (false, true) => Color::srgba(0.22, 0.26, 0.20, 0.95),
            _ => Color::srgba(0.14, 0.165, 0.14, 0.95),
        };
    }
}
