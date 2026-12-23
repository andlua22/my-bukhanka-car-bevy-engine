use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};
use bevy::ui::{Pressed, UiScale};
use bevy::ui_widgets::{Activate, Button, observe};
use bevy::window::PrimaryWindow;

use super::assets::{BukhankaRegistry, WheelCorner};
use super::atmos_weather::{AtmosControlState, WeatherPreset, apply_weather_preset};
use super::cab_controls::CabControlsState;
use super::engine_sim::EngineSimState;
use super::environment::{GarageLightsState, MudPatchZones};
use super::flexible_wiring::FlexibleWiringState;
use super::fluids::VehicleFluids;
use super::inventory::{HandsState, InteractKind, InteractionTarget, PhysicalItem, StorageContainer};
use super::player::{FirstPersonPlayer, LookCaptureState};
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
struct CrosshairReticle;

#[derive(Component)]
struct CompassHeadingText;

#[derive(Component)]
struct CompassWaypointsText;

#[derive(Component)]
struct PromptPanel;

#[derive(Component)]
struct PromptToolBadge;

#[derive(Component)]
struct PromptToolText;

#[derive(Component)]
struct PromptTitleText;

#[derive(Component)]
struct PromptSubText;

#[derive(Component)]
struct PromptBarTrack;

#[derive(Component)]
struct PromptBarFill;

#[derive(Component)]
struct HandBadgePanel;

#[derive(Component)]
struct HandBadgeText;

#[derive(Component)]
struct ToastPanel;

#[derive(Component)]
struct ToastText;

#[derive(Component)]
struct DriveClusterPanel;

#[derive(Component)]
struct DriveGearBigText;

#[derive(Component)]
struct DriveStatsText;

#[derive(Component)]
struct DriveRpmFill;

#[derive(Component)]
struct DriveAlertsText;

#[derive(Component)]
struct BackpackBarPanel;

#[derive(Component)]
struct BackpackBarFill;

#[derive(Component)]
struct BackpackBarText;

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

#[derive(Component)]
struct FrostOverlay;

#[derive(Component)]
struct FrostEdge;

#[derive(Component)]
struct LoadingOverlay;

#[derive(Component)]
struct LoadingBarFill;

#[derive(Component)]
struct LoadingStatusText;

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
        app.init_resource::<MenuTab>()
            .add_systems(Startup, setup_ui)
            .add_systems(
                Update,
                (
                    scale_hud_to_window,
                    update_frost_overlay,
                    update_loading_screen,
                    update_compass_strip,
                    update_crosshair_prompt,
                    update_hand_and_backpack_hud,
                    update_drive_cluster,
                    update_nav_menu_visibility,
                    update_diagnostics_tab,
                    update_map_tab,
                    style_buttons,
                ),
            );
    }
}

const COL_BG_DARK: Color = Color::srgba(0.055, 0.068, 0.058, 0.88);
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

    // === 1. TOP-CENTER COMPASS STRIP ===
    commands.spawn((
        Name::new("Hud_CompassStrip"),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: percent(50),
            width: px(390),
            margin: UiRect::left(px(-195)),
            padding: UiRect::axes(px(16), px(6)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(1),
            ..default()
        },
        BackgroundColor(COL_BG_DARK),
        BorderColor::all(COL_BORDER),
        children![
            (
                CompassHeadingText,
                Text::new("N   000°"),
                TextFont { font: font_mono.clone(), font_size: FontSize::Px(13.0), ..default() },
                TextColor(COL_AMBER),
            ),
            (
                CompassWaypointsText,
                Text::new("Garage 0m  ·  Bukhanka 0m  ·  Hill 42m"),
                TextFont { font: font_reg.clone(), font_size: FontSize::Px(10.5), ..default() },
                TextColor(COL_MUTED),
            ),
        ],
    ));

    // === 2. TOP FEEDBACK TOAST (below compass) ===
    commands.spawn((
        Name::new("Hud_Toast_Row"),
        Node {
            position_type: PositionType::Absolute,
            top: px(60),
            left: px(0),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            ToastPanel,
            Node {
                padding: UiRect::axes(px(14), px(6)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.08, 0.08, 0.06, 0.90)),
            BorderColor::all(Color::srgba(0.86, 0.69, 0.32, 0.58)),
            Visibility::Hidden,
            children![(
                ToastText,
                Text::new(""),
                TextFont { font: font_mono.clone(), font_size: FontSize::Px(12.5), ..default() },
                TextColor(COL_AMBER),
            )],
        )],
    ));

    // === 3. CLEAN CENTER CROSSHAIR ===
    commands.spawn((
        Name::new("Hud_Crosshair"),
        CrosshairReticle,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(6),
            height: px(6),
            margin: UiRect::axes(px(-3), px(-3)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgba(0.95, 0.94, 0.88, 0.72)),
    ));

    // === 4. CONTEXTUAL INTERACTION CARD (Tool Badge + Progress Bar) ===
    commands.spawn((
        Name::new("Hud_Prompt_Row"),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(54),
            left: px(0),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            PromptPanel,
            Node {
                min_width: px(280),
                padding: UiRect::axes(px(16), px(10)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(8)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4),
                ..default()
            },
            BackgroundColor(COL_BG_DARK),
            BorderColor::all(Color::srgba(0.86, 0.69, 0.32, 0.55)),
            Visibility::Hidden,
            children![
                (
                    Node {
                        column_gap: px(8),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    children![
                        (
                            PromptTitleText,
                            Text::new(""),
                            TextFont { font: font_bold.clone(), font_size: FontSize::Px(14.5), ..default() },
                            TextColor(COL_TEXT),
                        ),
                        (
                            PromptToolBadge,
                            Node {
                                padding: UiRect::axes(px(7), px(2)),
                                border_radius: BorderRadius::all(px(4)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.86, 0.69, 0.32, 0.22)),
                            Visibility::Hidden,
                            children![(
                                PromptToolText,
                                Text::new(""),
                                TextFont { font: font_mono.clone(), font_size: FontSize::Px(10.5), ..default() },
                                TextColor(COL_AMBER),
                            )],
                        ),
                    ],
                ),
                (
                    PromptSubText,
                    Text::new(""),
                    TextFont { font: font_reg.clone(), font_size: FontSize::Px(11.5), ..default() },
                    TextColor(COL_MUTED),
                ),
                (
                    PromptBarTrack,
                    Node {
                        width: px(220),
                        height: px(5),
                        border_radius: BorderRadius::all(px(3)),
                        margin: UiRect::top(px(2)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.22, 0.24, 0.20, 0.90)),
                    Visibility::Hidden,
                    children![(
                        PromptBarFill,
                        Node {
                            width: percent(0),
                            height: percent(100),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(COL_SAGE),
                    )],
                ),
            ],
        )],
    ));

    // === 5. BOTTOM-LEFT DISCREET HAND / BACKPACK PILL ===
    commands.spawn((
        Name::new("Hud_HandBadge"),
        HandBadgePanel,
        Node {
            position_type: PositionType::Absolute,
            left: px(18),
            bottom: px(16),
            padding: UiRect::axes(px(12), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(7)),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        },
        BackgroundColor(COL_BG_DARK),
        BorderColor::all(COL_BORDER),
        children![
            (
                HandBadgeText,
                Text::new("Hands empty  ·  Tab: Menu"),
                TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.5), ..default() },
                TextColor(COL_TEXT),
            ),
            (
                BackpackBarPanel,
                Node {
                    width: px(186),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    ..default()
                },
                Visibility::Hidden,
                children![
                    (
                        BackpackBarText,
                        Text::new("Backpack 0.0 / 12 kg"),
                        TextFont { font: font_reg.clone(), font_size: FontSize::Px(10.5), ..default() },
                        TextColor(COL_MUTED),
                    ),
                    (
                        Node {
                            width: percent(100),
                            height: px(4),
                            border_radius: BorderRadius::all(px(2)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.22, 0.25, 0.22, 0.90)),
                        children![(
                            BackpackBarFill,
                            Node {
                                width: percent(0),
                                height: percent(100),
                                border_radius: BorderRadius::all(px(2)),
                                ..default()
                            },
                            BackgroundColor(COL_SAGE),
                        )],
                    ),
                ],
            ),
        ],
    ));

    // === 6. BOTTOM-RIGHT DRIVING CLUSTER (ONLY visible when driving!) ===
    commands.spawn((
        Name::new("Hud_DriveCluster"),
        DriveClusterPanel,
        Node {
            position_type: PositionType::Absolute,
            right: px(18),
            bottom: px(16),
            padding: UiRect::axes(px(16), px(10)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(9)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(14),
            ..default()
        },
        BackgroundColor(COL_BG_DARK),
        BorderColor::all(Color::srgba(0.86, 0.69, 0.32, 0.48)),
        Visibility::Hidden,
        children![
            (
                Node {
                    width: px(46),
                    height: px(46),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(8)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.14, 0.16, 0.12, 0.95)),
                BorderColor::all(COL_AMBER),
                children![(
                    DriveGearBigText,
                    Text::new("N"),
                    TextFont { font: font_mono.clone(), font_size: FontSize::Px(24.0), ..default() },
                    TextColor(COL_AMBER),
                )],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    min_width: px(210),
                    ..default()
                },
                children![
                    (
                        DriveStatsText,
                        Text::new("0 km/h  ·  2WD  ·  Left Tank"),
                        TextFont { font: font_mono.clone(), font_size: FontSize::Px(12.5), ..default() },
                        TextColor(COL_TEXT),
                    ),
                    (
                        Node {
                            width: percent(100),
                            height: px(5),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.20, 0.22, 0.20, 0.90)),
                        children![(
                            DriveRpmFill,
                            Node {
                                width: percent(0),
                                height: percent(100),
                                border_radius: BorderRadius::all(px(3)),
                                ..default()
                            },
                            BackgroundColor(COL_SAGE),
                        )],
                    ),
                    (
                        DriveAlertsText,
                        Text::new("[I] Ign  [X] Start  [Q/E] Gear  [T] 4WD  [F] Exit"),
                        TextFont { font: font_reg.clone(), font_size: FontSize::Px(10.0), ..default() },
                        TextColor(COL_MUTED),
                    ),
                ],
            ),
        ],
    ));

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

    // === 7b. WINDSCREEN FROST / FOG VEIL (creeps in from the frame edges) ===
    commands.spawn((
        Name::new("Hud_FrostOverlay"),
        FrostOverlay,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::srgba(0.88, 0.93, 0.98, 0.0)),
        children![(
            FrostEdge,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                border: UiRect::all(px(34)),
                ..default()
            },
            BorderColor::all(Color::srgba(0.94, 0.97, 1.0, 0.0)),
        )],
        Visibility::Visible,
    ));

    // === 8. BOOT / LOADING SCREEN (last child = drawn on top of everything) ===
    commands.spawn((
        Name::new("Hud_LoadingScreen"),
        LoadingOverlay,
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
        BackgroundColor(Color::srgba(0.035, 0.042, 0.038, 0.98)),
        children![(
            Node {
                width: px(520),
                padding: UiRect::axes(px(28), px(26)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            },
            BackgroundColor(Color::srgba(0.075, 0.09, 0.078, 0.98)),
            BorderColor::all(COL_BORDER),
            children![
                (
                    Text::new("UAZ-452  BUKHANKA"),
                    TextFont { font: font_bold.clone(), font_size: FontSize::Px(30.0), ..default() },
                    TextColor(COL_AMBER),
                ),
                (
                    Text::new("MECHANIC & 4x4 SIMULATOR"),
                    TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.5), ..default() },
                    TextColor(COL_MUTED),
                ),
                (
                    Node {
                        width: percent(100),
                        height: px(8),
                        margin: UiRect::top(px(8)),
                        border_radius: BorderRadius::all(px(4)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.16, 0.18, 0.16, 0.95)),
                    children![(
                        LoadingBarFill,
                        Node {
                            width: percent(4),
                            height: percent(100),
                            border_radius: BorderRadius::all(px(4)),
                            ..default()
                        },
                        BackgroundColor(COL_AMBER),
                    )],
                ),
                (
                    LoadingStatusText,
                    Text::new("Готуємо гараж…"),
                    TextFont { font: font_mono.clone(), font_size: FontSize::Px(11.0), ..default() },
                    TextColor(COL_TEXT),
                ),
                (
                    Text::new("Модулі: рамa, двигун, трансмісія, кузов, проводка, інструмент"),
                    TextFont { font: font_reg.clone(), font_size: FontSize::Px(10.0), ..default() },
                    TextColor(COL_MUTED),
                ),
            ],
        )],
    ));
}

/// Windscreen icing reads on screen as a cold veil creeping in from the frame plus frosted edges.
fn update_frost_overlay(
    sim: Res<EngineSimState>,
    mut veil_q: Query<&mut BackgroundColor, (With<FrostOverlay>, Without<FrostEdge>)>,
    mut edge_q: Query<&mut BorderColor, With<FrostEdge>>,
) {
    let f = sim.windshield_frost.clamp(0.0, 1.0);
    if let Ok(mut veil) = veil_q.single_mut() {
        veil.0 = Color::srgba(0.88, 0.93, 0.98, (f * 0.30).clamp(0.0, 0.32));
    }
    for mut border in &mut edge_q {
        border.set_all(Color::srgba(0.95, 0.98, 1.0, (f * 0.95).clamp(0.0, 0.95)));
    }
}

/// Status line of the loading screen. A file that failed is named: without it the screen would wait forever.
pub(crate) fn loading_status(registry: &BukhankaRegistry, pct: f32) -> String {
    if registry.vehicle_ready {
        "Готово. Сідай у кабіну та заведи UMZ-4178.".to_owned()
    } else if !registry.failed_files.is_empty() {
        format!(
            "Не вдалося завантажити {}. Перевірте файл у папці assets і перезапустіть гру.",
            registry.failed_files.join(", ")
        )
    } else {
        format!(
            "Завантаження модулів {}/9 · деталей {} · {:.0}%",
            registry.modules_loaded, registry.parts_count, pct
        )
    }
}

/// Full-screen boot screen: the GLB modules are parsed asynchronously (a few seconds on a cold
/// cache) and until now the player stared at an empty garage with the HUD already live.
fn update_loading_screen(
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    mut overlay_q: Query<&mut Visibility, With<LoadingOverlay>>,
    mut fill_q: Query<&mut Node, With<LoadingBarFill>>,
    mut status_q: Query<(&mut Text, &mut TextColor), With<LoadingStatusText>>,
    mut finished: Local<bool>,
) {
    if *finished {
        return;
    }
    let modules = registry.modules_loaded.min(9) as f32;
    let parts = (registry.parts_count as f32 / 420.0).clamp(0.0, 1.0);
    let pct = if registry.vehicle_ready {
        100.0
    } else {
        (modules / 9.0 * 70.0 + parts * 30.0).clamp(4.0, 96.0)
    };

    if let Ok(mut fill) = fill_q.single_mut() {
        fill.width = percent(pct);
    }
    if let Ok((mut text, mut color)) = status_q.single_mut() {
        **text = loading_status(&registry, pct);
        if !registry.failed_files.is_empty() {
            color.0 = COL_ALERT;
        }
    }

    // Hold the card for a beat even on a warm cache so it reads as a boot screen, not a flash.
    if registry.vehicle_ready && time.elapsed_secs() > 2.5 {
        if let Ok(mut vis) = overlay_q.single_mut() {
            *vis = Visibility::Hidden;
        }
        *finished = true;
    }
}

/// The HUD is authored in 1280x720 pixels. Without this, every `px()` value is absolute and the
/// diagnostics card swallows half the screen on a 720p window while being unreadable on 4K.
fn scale_hud_to_window(
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut ui_scale: ResMut<UiScale>,
) {
    let Ok(window) = window_q.single() else {
        return;
    };
    let want = (window.height() / 720.0).clamp(0.9, 1.65);
    if (ui_scale.0 - want).abs() > 0.005 {
        ui_scale.0 = want;
    }
}

fn update_compass_strip(
    player_q: Query<(&FirstPersonPlayer, &GlobalTransform)>,
    sim: Res<EngineSimState>,
    orders: Res<super::orders::OrdersState>,
    mut head_q: Query<&mut Text, (With<CompassHeadingText>, Without<CompassWaypointsText>)>,
    mut wp_q: Query<&mut Text, (With<CompassWaypointsText>, Without<CompassHeadingText>)>,
) {
    let Ok((player, pgtf)) = player_q.single() else {
        return;
    };
    let deg = ((-player.yaw.to_degrees()).rem_euclid(360.0)).round() as i32 % 360;
    let card = match deg {
        338..=360 | 0..=22 => "N",
        23..=67 => "NE",
        68..=112 => "E",
        113..=157 => "SE",
        158..=202 => "S",
        203..=247 => "SW",
        248..=292 => "W",
        _ => "NW",
    };
    if let Ok(mut t) = head_q.single_mut() {
        **t = format!("{card:<2}  {deg:03}°");
    }
    if let Ok(mut w) = wp_q.single_mut() {
        let pp = pgtf.translation();
        let d_hill = Vec2::new(pp.x, pp.z - 44.0).length();
        **w = format!(
            "{}  ·  {} ₴  ·  пагорб {:.0} м",
            super::orders::order_status_line(&orders, sim.veh_pos),
            orders.money_uah,
            d_hill
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn update_crosshair_prompt(
    target: Res<InteractionTarget>,
    hands: Res<HandsState>,
    mut panel_q: Query<&mut Visibility, (With<PromptPanel>, Without<PromptToolBadge>, Without<PromptBarTrack>, Without<ToastPanel>)>,
    mut tool_badge_q: Query<&mut Visibility, (With<PromptToolBadge>, Without<PromptPanel>, Without<PromptBarTrack>, Without<ToastPanel>)>,
    mut bar_track_q: Query<&mut Visibility, (With<PromptBarTrack>, Without<PromptPanel>, Without<PromptToolBadge>, Without<ToastPanel>)>,
    mut bar_fill_q: Query<&mut Node, With<PromptBarFill>>,
    mut toast_panel_q: Query<&mut Visibility, (With<ToastPanel>, Without<PromptPanel>, Without<PromptToolBadge>, Without<PromptBarTrack>)>,
    mut title_q: Query<&mut Text, (With<PromptTitleText>, Without<PromptSubText>, Without<ToastText>, Without<PromptToolText>)>,
    mut tool_txt_q: Query<&mut Text, (With<PromptToolText>, Without<PromptTitleText>, Without<PromptSubText>, Without<ToastText>)>,
    mut sub_q: Query<&mut Text, (With<PromptSubText>, Without<PromptTitleText>, Without<ToastText>, Without<PromptToolText>)>,
    mut toast_q: Query<&mut Text, (With<ToastText>, Without<PromptTitleText>, Without<PromptSubText>, Without<PromptToolText>)>,
    mut dot_q: Query<&mut BackgroundColor, With<CrosshairReticle>>,
) {
    let active = target.kind != InteractKind::None;
    if let Ok(mut vis) = panel_q.single_mut() {
        *vis = if active { Visibility::Visible } else { Visibility::Hidden };
    }
    if let Ok(mut dot) = dot_q.single_mut() {
        dot.0 = match target.kind {
            InteractKind::None => Color::srgba(0.95, 0.94, 0.88, 0.72),
            InteractKind::Bolt => COL_AMBER,
            InteractKind::Part | InteractKind::Item | InteractKind::DoorHandle => COL_SAGE,
            InteractKind::JackPlacement | InteractKind::AssemblySocket => {
                if target.title.starts_with('✕') || target.title.contains("Wrong") {
                    COL_ALERT
                } else {
                    Color::srgb(0.20, 0.96, 0.42)
                }
            }
            InteractKind::Connector | InteractKind::FluidPoint => Color::srgb(0.32, 0.82, 0.92),
            InteractKind::Spill => COL_ALERT,
            _ => COL_TEXT,
        };
    }
    if active {
        if let Ok(mut t) = title_q.single_mut() {
            **t = target.title.clone();
        }
        if let Ok(mut s) = sub_q.single_mut() {
            **s = target.subtitle.clone();
        }
        let badge = if target.kind == InteractKind::JackPlacement {
            Some(if target.title.starts_with('✓') { "VALID JACK" } else { "NO JACK" })
        } else if target.kind == InteractKind::AssemblySocket {
            Some("SOCKET")
        } else if target.kind == InteractKind::DoorHandle {
            Some("HANDLE")
        } else if target.title.contains("Lug Wrench") || target.subtitle.contains("Lug Wrench") {
            Some("LUG WRENCH")
        } else if target.title.contains("Screwdriver") || target.subtitle.contains("Screwdriver") {
            Some("SCREWDRIVER")
        } else if target.subtitle.contains("OilFilterWrench") {
            Some("FILTER WRENCH")
        } else if target.subtitle.contains("Foot Pump") || target.title.contains("Tire") {
            Some("FOOT PUMP")
        } else if target.title.contains("10mm") {
            Some("10 mm")
        } else if target.title.contains("13mm") {
            Some("13 mm")
        } else if target.title.contains("17mm") {
            Some("17 mm")
        } else if target.title.contains("19mm") {
            Some("19 mm")
        } else if target.subtitle.contains("Shop Rag") {
            Some("SHOP RAG")
        } else if target.kind == InteractKind::Connector {
            Some("WIRE")
        } else {
            None
        };
        if let Ok(mut bv) = tool_badge_q.single_mut() {
            // `Inherited`, not `Visible`: the badge must go away with its panel.
            *bv = if badge.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        }
        if let Some(b) = badge
            && let Ok(mut bt) = tool_txt_q.single_mut()
        {
            **bt = b.to_owned();
        }

        let pct_opt = target
            .subtitle
            .split('%')
            .next()
            .and_then(|head| head.split_whitespace().last())
            .and_then(|num| num.parse::<f32>().ok())
            .filter(|_| target.subtitle.contains('%') && (target.subtitle.contains("Tightness") || target.subtitle.contains("Cond") || target.subtitle.contains("Pressure")));
        if let Ok(mut tv) = bar_track_q.single_mut() {
            *tv = if pct_opt.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        }
        if let Some(p) = pct_opt
            && let Ok(mut bf) = bar_fill_q.single_mut()
        {
            bf.width = percent(p.clamp(0.0, 100.0));
        }
    }

    let show_toast = hands.toast_timer > 0.0 && !hands.toast_msg.is_empty();
    if let Ok(mut tp) = toast_panel_q.single_mut() {
        *tp = if show_toast { Visibility::Visible } else { Visibility::Hidden };
    }
    if show_toast
        && let Ok(mut toast) = toast_q.single_mut()
    {
        **toast = hands.toast_msg.clone();
    }
}

fn update_hand_and_backpack_hud(
    hands: Res<HandsState>,
    items_q: Query<&PhysicalItem>,
    conts_q: Query<&StorageContainer>,
    mut hand_q: Query<&mut Text, (With<HandBadgeText>, Without<BackpackBarText>)>,
    mut bp_panel_q: Query<&mut Visibility, With<BackpackBarPanel>>,
    mut bp_fill_q: Query<&mut Node, With<BackpackBarFill>>,
    mut bp_text_q: Query<&mut Text, (With<BackpackBarText>, Without<HandBadgeText>)>,
) {
    if let Ok(mut t) = hand_q.single_mut() {
        if let Some(ent) = hands.main_hand
            && let Ok(item) = items_q.get(ent)
        {
            let clean = item
                .label
                .trim_start_matches("Part_Body_")
                .trim_start_matches("Part_UMZ417_")
                .trim_start_matches("Part_Drive_")
                .trim_start_matches("Part_Elec_")
                .trim_start_matches("Part_")
                .replace('_', " ");
            let left = hands.off_hand.and_then(|e| items_q.get(e).ok()).map(|i| format!("  ·  Left: {}", i.label));
            let left = left.unwrap_or_default();
            **t = format!("In hand: {clean} ({:.1} kg){left}  ·  Q: Drop  ·  Tab: Menu", item.weight_kg);
        } else {
            **t = "Hands empty  ·  Tab: Menu".to_owned();
        }
    }
    if let Ok(mut vis) = bp_panel_q.single_mut() {
        if let Some(bp_ent) = hands.worn_backpack
            && let Ok(sc) = conts_q.get(bp_ent)
        {
            *vis = Visibility::Visible;
            let cur_kg = sc.current_kg(&items_q);
            let cur_vol = sc.current_volume(&items_q);
            let pct = (cur_kg / sc.max_kg * 100.0).clamp(0.0, 100.0);
            if let Ok(mut fill) = bp_fill_q.single_mut() {
                fill.width = percent(pct);
            }
            if let Ok(mut bt) = bp_text_q.single_mut() {
                **bt = format!("Backpack {:.1}/{:.0} kg  ·  {:.1}/{:.0} L", cur_kg, sc.max_kg, cur_vol, sc.max_volume_l);
            }
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

fn update_drive_cluster(
    sim: Res<EngineSimState>,
    drive: Res<super::drivetrain::DrivetrainState>,
    cab: Res<CabControlsState>,
    tires: Res<VehicleTiresState>,
    mut panel_q: Query<&mut Visibility, With<DriveClusterPanel>>,
    mut gear_q: Query<&mut Text, (With<DriveGearBigText>, Without<DriveStatsText>, Without<DriveAlertsText>)>,
    mut stats_q: Query<&mut Text, (With<DriveStatsText>, Without<DriveGearBigText>, Without<DriveAlertsText>)>,
    mut alerts_q: Query<&mut Text, (With<DriveAlertsText>, Without<DriveGearBigText>, Without<DriveStatsText>)>,
    mut rpm_q: Query<&mut Node, With<DriveRpmFill>>,
) {
    if let Ok(mut vis) = panel_q.single_mut() {
        *vis = if sim.driving_mode { Visibility::Visible } else { Visibility::Hidden };
    }
    if !sim.driving_mode {
        return;
    }
    if let Ok(mut g) = gear_q.single_mut() {
        **g = match sim.gear {
            -1 => "R".to_owned(),
            0 => "N".to_owned(),
            n => n.to_string(),
        };
    }
    if let Ok(mut st) = stats_q.single_mut() {
        **st = format!(
            "{:.0} km/h  ·  {}  ·  {}  ·  повітря {:.0}°C  ·  салон {:.0}°C",
            sim.veh_speed.abs() * 3.6,
            sim.drive_mode.label(),
            sim.surface.label_uk(),
            sim.ambient_temp_c,
            sim.cabin_temp_c
        );
    }
    if let Ok(mut r) = rpm_q.single_mut() {
        r.width = percent((sim.rpm / 4600.0 * 100.0).clamp(0.0, 100.0));
    }
    if let Ok(mut al) = alerts_q.single_mut() {
        // Most common "the van will not move" causes first: dead engine, handbrake, neutral.
        if !sim.running {
            **al = if sim.missing_reason.is_empty() {
                if sim.starter_cranking {
                    "CRANKING — hold [X] until it catches…".to_owned()
                } else {
                    "[I] Ignition ON, then hold [X] to crank the starter".to_owned()
                }
            } else {
                sim.missing_reason.clone()
            };
            return;
        }
        if sim.handbrake {
            **al = "HANDBRAKE ON — press [Space] to release before driving".to_owned();
            return;
        }
        // Frozen glass is a safety problem before anything else, even in neutral.
        if sim.windshield_frost > super::climate::FROST_WARNING {
            **al = format!(
                "СКЛО ЗАМЕРЗЛО ({:.0}%) — увімкни пічку [Part_Switch_HeaterFan] або двірники",
                sim.windshield_frost * 100.0
            );
            return;
        }
        if sim.gear == 0 {
            let name = |gear: i8| match gear {
                -1 => "reverse",
                1 => "1st",
                2 => "2nd",
                3 => "3rd",
                _ => "4th",
            };
            let (below, above) = sim.lever_gap;
            **al = format!("NEUTRAL — [E] {} gear, [Q] {}, then [W] for throttle", name(above), name(below));
            return;
        }
        // Show a slipping clutch explicitly: otherwise "the engine revs but the van crawls"
        // looks like broken physics instead of a pedal being held.
        if sim.clutch > 0.5 {
            **al = "CLUTCH PEDAL HELD — release [Shift] to let the drive through".to_owned();
            return;
        }
        if drive.engaged && drive.clutch_slip.abs() > 25.0 && sim.throttle > 0.15 {
            **al = format!(
                "CLUTCH SLIPPING ({:.0} rpm slip) — ease the throttle or drop a gear",
                drive.clutch_slip.abs() * 9.5493
            );
            return;
        }
        let mut tags = Vec::new();
        if sim.headlights_on { tags.push("LIGHTS"); }
        if cab.wiper_mode != super::cab_controls::WiperMode::Off { tags.push("WIPERS"); }
        if tires.any_punctured() { tags.push("FLAT TIRE!"); }
        if sim.overheating { tags.push("OVERHEAT!"); }
        if sim.oil_knocking { tags.push("LOW OIL!"); }
        if !sim.running && !sim.missing_reason.is_empty() {
            **al = sim.missing_reason.clone();
        } else if !tags.is_empty() {
            **al = format!("{}  ·  [I] Ign [X] Start [Q/E] Gear [F] Exit", tags.join(" | "));
        } else {
            **al = "[I] Ign  [X] Start  [Q/E] Gear  [T] 4WD  [V] Tank  [F] Exit".to_owned();
        }
    }
}

fn update_nav_menu_visibility(
    capture: Res<LookCaptureState>,
    active_tab: Res<MenuTab>,
    atmos: Res<AtmosControlState>,
    mut menu_q: Query<&mut Visibility, (With<NavMenuOverlay>, Without<TabPanel>)>,
    mut tabs_q: Query<(&TabPanel, &mut Visibility), Without<NavMenuOverlay>>,
    mut tab_btns: Query<(&TabHeaderBtn, &mut BorderColor, &mut BackgroundColor)>,
    mut st_q: Query<&mut Text, With<SettingsStatusText>>,
) {
    let open = capture.menu_open;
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
            atmos.preset.label(),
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
        if !sim.missing_reason.is_empty() { faults.push(sim.missing_reason.clone()); }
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
