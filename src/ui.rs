use crate::car_loader::{BoltFastener, CarAssemblyRegistry, CarPart, WiringConnector};
use crate::catalog;
use crate::driving::DrivingState;
use crate::mechanic::{ActiveTool, MechanicAction, MechanicState};
use crate::passport::passport_card_text_uk;
use crate::powertrain::{EngineFluids, PowertrainState};
use crate::winter::WinterWorldState;
use crate::GameMode;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button, observe};

#[derive(Resource)]
pub struct UiFonts {
    pub regular: Handle<Font>,
    pub bold: Handle<Font>,
    pub mono: Handle<Font>,
}

#[derive(Component)]
pub struct StyledButton {
    pub active: bool,
}

#[derive(Component)]
pub struct ToolButton(pub ActiveTool);

#[derive(Component)]
pub struct ModeToggleButton;

#[derive(Component)]
pub struct RightInspectorPanel;

#[derive(Component)]
pub struct InspectorText;

#[derive(Component)]
pub struct DtcText;

#[derive(Component)]
pub struct FluidsText;

#[derive(Component)]
pub struct InventoryContainer;

#[derive(Component)]
pub struct ToastBanner;

#[derive(Component)]
pub struct ToastText;

#[derive(Component)]
pub struct CrosshairDot;

#[derive(Component)]
pub struct ClusterPanel;

#[derive(Component)]
pub struct ClusterRpmText;

#[derive(Component)]
pub struct ClusterSpeedText;

#[derive(Component)]
pub struct ClusterGearText;

#[derive(Component)]
pub struct ClusterStatusText;

#[derive(Component)]
pub struct ClusterLampsText;

#[derive(Component)]
pub struct HelpOverlay;

#[derive(Component)]
pub struct ModeBtnText;

#[derive(Component)]
pub struct WinterStripText;

#[derive(Component)]
pub struct TechPassportModal;

#[derive(Component)]
pub struct FrostOverlay;

#[derive(Resource, Default)]
pub struct InventoryUiHash(pub Vec<String>);

const BG_PANEL: Color = Color::srgba(0.06, 0.08, 0.13, 0.88);
const BG_BTN: Color = Color::srgba(0.14, 0.18, 0.28, 0.94);
const BG_BTN_HOVER: Color = Color::srgba(0.22, 0.30, 0.48, 0.98);
const BG_BTN_ACTIVE: Color = Color::srgba(0.09, 0.42, 0.86, 0.98);
const BORDER_SUBTLE: Color = Color::srgba(0.28, 0.42, 0.72, 0.65);
const VW_BLUE_GLOW: Color = Color::srgb(0.32, 0.56, 1.0);
const GOLF_RED: Color = Color::srgb(0.95, 0.22, 0.20);
const TEXT_MAIN: Color = Color::srgb(0.94, 0.96, 1.0);
const TEXT_DIM: Color = Color::srgb(0.68, 0.75, 0.88);

pub fn setup_ui(mut commands: Commands, asset_server: Res<AssetServer>) {
    let fonts = UiFonts {
        regular: asset_server.load("fonts/NotoSans-Regular.ttf"),
        bold: asset_server.load("fonts/NotoSans-Bold.ttf"),
        mono: asset_server.load("fonts/NotoSansMono-Bold.ttf"),
    };

    let reg = fonts.regular.clone();
    let bold = fonts.bold.clone();
    let mono = fonts.mono.clone();
    commands.insert_resource(fonts);

    // ── Top Toolbar ──────────────────────────────────────────────────────────
    commands
        .spawn((
            Name::new("UI_TopBar"),
            Node {
                position_type: PositionType::Absolute,
                top: px(8),
                left: px(10),
                right: px(10),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(10), px(6)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(9)),
                column_gap: px(6),
                ..default()
            },
            BackgroundColor(BG_PANEL),
            BorderColor::all(BORDER_SUBTLE),
        ))
        .with_children(|bar| {
            // Left: brand title
            bar.spawn((
                Text::new("VW Golf Mk4 1.6 16V AZD"),
                TextFont {
                    font: bold.clone().into(),
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(VW_BLUE_GLOW),
            ));

            // Center: mechanic tools
            bar.spawn((Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(6),
                ..default()
            },))
                .with_children(|tools| {
                    for (t, label) in [
                        (ActiveTool::Hand, "1: Рука"),
                        (ActiveTool::RatchetWrench, "2: Тріскачка"),
                        (ActiveTool::WiringFluids, "3: Проводка"),
                        (ActiveTool::ImpactGun, "4: Гайковерт"),
                    ] {
                        let tool_copy = t;
                        tools.spawn((
                            Button,
                            Hovered::default(),
                            StyledButton {
                                active: t == ActiveTool::Hand,
                            },
                            ToolButton(t),
                            btn_node(),
                            BorderColor::all(BORDER_SUBTLE),
                            BackgroundColor(if t == ActiveTool::Hand {
                                BG_BTN_ACTIVE
                            } else {
                                BG_BTN
                            }),
                            observe(
                                move |_: On<Activate>,
                                      mut active: ResMut<ActiveTool>,
                                      mut mech: ResMut<MechanicState>| {
                                    *active = tool_copy;
                                    mech.notify(format!("Інструмент: {}", tool_copy.label_uk()));
                                },
                            ),
                            children![(
                                Text::new(label),
                                TextFont {
                                    font: reg.clone().into(),
                                    font_size: FontSize::Px(12.5),
                                    ..default()
                                },
                                TextColor(TEXT_MAIN),
                            )],
                        ));
                    }

                    // Lift toggle
                    tools.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(BORDER_SUBTLE),
                        BackgroundColor(BG_BTN),
                        observe(
                            |_: On<Activate>, mut w: MessageWriter<MechanicAction>| {
                                w.write(MechanicAction::ToggleLift);
                            },
                        ),
                        children![(
                            Text::new("Підйомник [G]"),
                            TextFont {
                                font: reg.clone().into(),
                                font_size: FontSize::Px(12.5),
                                ..default()
                            },
                            TextColor(TEXT_MAIN),
                        )],
                    ));

                    // Exploded view cycle
                    tools.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(BORDER_SUBTLE),
                        BackgroundColor(BG_BTN),
                        observe(
                            |_: On<Activate>,
                             mech: Res<MechanicState>,
                             mut w: MessageWriter<MechanicAction>| {
                                let next = if mech.exploded_target < 0.2 {
                                    0.5
                                } else if mech.exploded_target < 0.75 {
                                    1.0
                                } else {
                                    0.0
                                };
                                w.write(MechanicAction::SetExploded(next));
                            },
                        ),
                        children![(
                            Text::new("Вибух-схема"),
                            TextFont {
                                font: reg.clone().into(),
                                font_size: FontSize::Px(12.5),
                                ..default()
                            },
                            TextColor(TEXT_MAIN),
                        )],
                    ));

                    // Overhead garage door [O]
                    tools.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(BORDER_SUBTLE),
                        BackgroundColor(BG_BTN),
                        observe(|_: On<Activate>, mut winter: ResMut<WinterWorldState>| {
                            winter.garage_door_open = !winter.garage_door_open;
                        }),
                        children![(
                            Text::new("Ворота [O]"),
                            TextFont {
                                font: reg.clone().into(),
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(TEXT_MAIN),
                        )],
                    ));

                    // 2001 Tech Passport [P]
                    tools.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(Color::srgb(0.45, 0.70, 1.0)),
                        BackgroundColor(Color::srgba(0.08, 0.26, 0.56, 0.96)),
                        observe(|_: On<Activate>, mut winter: ResMut<WinterWorldState>| {
                            winter.show_passport = !winter.show_passport;
                        }),
                        children![(
                            Text::new("Техпаспорт [P]"),
                            TextFont {
                                font: bold.clone().into(),
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        )],
                    ));
                });

            // Right: Mode switch + Challenge / 100%
            bar.spawn((Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(6),
                ..default()
            },))
                .with_children(|right| {
                    right.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(BORDER_SUBTLE),
                        BackgroundColor(BG_BTN),
                        observe(
                            |_: On<Activate>, mut w: MessageWriter<MechanicAction>| {
                                w.write(MechanicAction::LoadChallengePreset);
                            },
                        ),
                        children![(
                            Text::new("Челендж [F5]"),
                            TextFont {
                                font: reg.clone().into(),
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(TEXT_MAIN),
                        )],
                    ));

                    right.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: false },
                        btn_node(),
                        BorderColor::all(BORDER_SUBTLE),
                        BackgroundColor(BG_BTN),
                        observe(
                            |_: On<Activate>, mut w: MessageWriter<MechanicAction>| {
                                w.write(MechanicAction::AssembleFull100);
                            },
                        ),
                        children![(
                            Text::new("Зібрати [F6]"),
                            TextFont {
                                font: reg.clone().into(),
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(TEXT_MAIN),
                        )],
                    ));

                    right.spawn((
                        Button,
                        Hovered::default(),
                        StyledButton { active: true },
                        ModeToggleButton,
                        btn_node(),
                        BorderColor::all(Color::srgb(0.28, 0.86, 0.55)),
                        BackgroundColor(Color::srgba(0.08, 0.45, 0.28, 0.96)),
                        observe(
                            |_: On<Activate>,
                             mode: Res<State<GameMode>>,
                             mut next: ResMut<NextState<GameMode>>| {
                                let tgt = match mode.get() {
                                    GameMode::Mechanic => GameMode::Driving,
                                    GameMode::Driving => GameMode::Mechanic,
                                };
                                next.set_if_different(tgt);
                            },
                        ),
                        children![(
                            ModeBtnText,
                            Text::new("ТЕСТ-ДРАЙВ >>"),
                            TextFont {
                                font: bold.clone().into(),
                                font_size: FontSize::Px(12.5),
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        )],
                    ));
                });
        });

    // ── Center Crosshair (Mechanic mode) ─────────────────────────────────────
    commands.spawn((
        Name::new("UI_Crosshair"),
        CrosshairDot,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(6),
            height: px(6),
            margin: UiRect {
                left: px(-3),
                top: px(-3),
                ..default()
            },
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.72)),
    ));

    // ── Right Inspector, 4MV OBD-II, Fluids & Workbench Panel ────────────────
    commands
        .spawn((
            Name::new("UI_RightInspector"),
            RightInspectorPanel,
            Node {
                position_type: PositionType::Absolute,
                top: px(62),
                right: px(12),
                width: px(295),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                row_gap: px(8),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(BG_PANEL),
            BorderColor::all(BORDER_SUBTLE),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("ІНСПЕКТОР ETKA • 036 AZD"),
                TextFont {
                    font: bold.clone().into(),
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(VW_BLUE_GLOW),
            ));
            panel.spawn((
                InspectorText,
                Text::new("Наведіть курсор на деталь або болт."),
                TextFont {
                    font: reg.clone().into(),
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(TEXT_MAIN),
            ));

            panel.spawn((
                Text::new("РІДИНИ ТА АКБ"),
                TextFont {
                    font: bold.clone().into(),
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(VW_BLUE_GLOW),
            ));
            panel.spawn((
                FluidsText,
                Text::new("Олива: 4.5 л | G12: 6.0 л"),
                TextFont {
                    font: mono.clone().into(),
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(TEXT_MAIN),
            ));

            // Compact fluid action buttons row
            panel
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(4),
                    row_gap: px(4),
                    ..default()
                })
                .with_children(|row| {
                    for (lbl, act) in [
                        ("+5W-40", 0u8),
                        ("+G12", 1),
                        ("+A-98", 2),
                        ("АКБ 12.6V", 3),
                    ] {
                        row.spawn((
                            Button,
                            Hovered::default(),
                            StyledButton { active: false },
                            Node {
                                padding: UiRect::axes(px(7), px(4)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(5)),
                                ..default()
                            },
                            BorderColor::all(BORDER_SUBTLE),
                            BackgroundColor(BG_BTN),
                            observe(move |_: On<Activate>, mut w: MessageWriter<MechanicAction>| {
                                match act {
                                    0 => w.write(MechanicAction::FillOil),
                                    1 => w.write(MechanicAction::FillCoolant),
                                    2 => w.write(MechanicAction::FillFuel),
                                    _ => w.write(MechanicAction::ChargeBattery),
                                };
                            }),
                            children![(
                                Text::new(lbl),
                                TextFont {
                                    font: reg.clone().into(),
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(TEXT_MAIN),
                            )],
                        ));
                    }
                });

            panel.spawn((
                Text::new("СКАНЕР ЕБУ MAGNETI MARELLI 4MV"),
                TextFont {
                    font: bold.clone().into(),
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(VW_BLUE_GLOW),
            ));
            panel.spawn((
                DtcText,
                Text::new("OBD-II: помилок немає"),
                TextFont {
                    font: reg.clone().into(),
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.92, 0.62)),
            ));

            panel.spawn((
                Text::new("ВЕРСТАК (натисніть, щоб встановити)"),
                TextFont {
                    font: bold.clone().into(),
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(TEXT_DIM),
            ));
            panel.spawn((
                InventoryContainer,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    max_height: px(175),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ));
        });

    // ── Toast Message Banner ─────────────────────────────────────────────────
    commands.spawn((
        Name::new("UI_ToastBanner"),
        ToastBanner,
        Node {
            position_type: PositionType::Absolute,
            top: px(92),
            left: px(10),
            max_width: px(560),
            padding: UiRect::axes(px(12), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(BG_PANEL),
        BorderColor::all(BORDER_SUBTLE),
        children![(
            ToastText,
            Text::new("Завантаження моделей 2001 VW Golf Mk4 1.6 16V AZD..."),
            TextFont {
                font: reg.clone().into(),
                font_size: FontSize::Px(12.5),
                ..default()
            },
            TextColor(TEXT_MAIN),
        )],
    ));

    // ── Winter Survival & Economy Strip (My Winter Car style) ────────────────
    commands.spawn((
        Name::new("UI_WinterStrip"),
        Node {
            position_type: PositionType::Absolute,
            top: px(56),
            left: px(10),
            padding: UiRect::axes(px(11), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(7)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.06, 0.11, 0.18, 0.86)),
        BorderColor::all(Color::srgba(0.45, 0.72, 0.96, 0.65)),
        children![(
            WinterStripText,
            Text::new("Зовні: -14°C | Гараж: +18°C | Салон: +15°C | Тепло: 95% | 4850 грн"),
            TextFont {
                font: mono.clone().into(),
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(Color::srgb(0.84, 0.93, 1.0)),
        )],
    ));

    // ── Subtle Windshield Frost Edge Overlay (Driving mode) ──────────────────
    commands.spawn((
        Name::new("UI_FrostOverlay"),
        FrostOverlay,
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            right: px(0),
            bottom: px(0),
            border: UiRect::all(px(28)),
            display: Display::None,
            ..default()
        },
        BorderColor::all(Color::srgba(0.82, 0.93, 1.0, 0.0)),
        BackgroundColor(Color::srgba(0.84, 0.94, 1.0, 0.0)),
        bevy::picking::Pickable::IGNORE,
    ));

    // ── Laminated 2001 VW Golf IV Technical Passport Modal [P] ───────────────
    commands.spawn((
        Name::new("UI_TechPassportModal"),
        TechPassportModal,
        Node {
            position_type: PositionType::Absolute,
            top: px(108),
            left: px(28),
            width: px(570),
            padding: UiRect::all(px(18)),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(12)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.05, 0.12, 0.24, 0.96)),
        BorderColor::all(Color::srgb(0.45, 0.72, 1.0)),
        children![(
            Text::new(passport_card_text_uk()),
            TextFont {
                font: mono.clone().into(),
                font_size: FontSize::Px(12.2),
                ..default()
            },
            TextColor(Color::srgb(0.92, 0.96, 1.0)),
        )],
    ));

    // ── Bottom Golf Mk4 Indigo-Blue & Red Instrument Cluster ─────────────────
    commands
        .spawn((
            Name::new("UI_Golf4Cluster"),
            ClusterPanel,
            Node {
                position_type: PositionType::Absolute,
                bottom: px(14),
                left: percent(50),
                width: px(640),
                margin: UiRect {
                    left: px(-320),
                    ..default()
                },
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(22), px(12)),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(18)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.04, 0.14, 0.92)),
            BorderColor::all(Color::srgba(0.24, 0.42, 0.95, 0.85)),
        ))
        .with_children(|c| {
            // Tachometer readout
            c.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                min_width: px(130),
                ..default()
            })
            .with_children(|col| {
                col.spawn((
                    ClusterRpmText,
                    Text::new("0"),
                    TextFont {
                        font: mono.clone().into(),
                        font_size: FontSize::Px(32.0),
                        ..default()
                    },
                    TextColor(VW_BLUE_GLOW),
                ));
                col.spawn((
                    Text::new("ОБ/ХВ (×1)"),
                    TextFont {
                        font: reg.clone().into(),
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(GOLF_RED),
                ));
            });

            // Center MFA display: Gear + Warning Lamps + Coolant / 0-100
            c.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(3),
                min_width: px(250),
                ..default()
            })
            .with_children(|mid| {
                mid.spawn((
                    ClusterGearText,
                    Text::new("ПЕРЕДАЧА: N"),
                    TextFont {
                        font: bold.clone().into(),
                        font_size: FontSize::Px(16.0),
                        ..default()
                    },
                    TextColor(GOLF_RED),
                ));
                mid.spawn((
                    ClusterLampsText,
                    Text::new("EPC  CHECK  OIL  BAT"),
                    TextFont {
                        font: mono.clone().into(),
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(TEXT_DIM),
                ));
                mid.spawn((
                    ClusterStatusText,
                    Text::new("90°C  |  02K AUTO  |  [I] ЗАПУСК"),
                    TextFont {
                        font: reg.clone().into(),
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.84, 0.88, 1.0)),
                ));
            });

            // Speedometer readout
            c.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                min_width: px(130),
                ..default()
            })
            .with_children(|col| {
                col.spawn((
                    ClusterSpeedText,
                    Text::new("0"),
                    TextFont {
                        font: mono.clone().into(),
                        font_size: FontSize::Px(32.0),
                        ..default()
                    },
                    TextColor(VW_BLUE_GLOW),
                ));
                col.spawn((
                    Text::new("КМ/ГОД"),
                    TextFont {
                        font: reg.clone().into(),
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(GOLF_RED),
                ));
            });
        });

    // ── Help Overlay [F1] ────────────────────────────────────────────────────
    commands.spawn((
        Name::new("UI_HelpOverlay"),
        HelpOverlay,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(110),
            left: px(12),
            width: px(420),
            padding: UiRect::all(px(14)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(10)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(BG_PANEL),
        BorderColor::all(BORDER_SUBTLE),
        children![(
            Text::new(
                "КЕРУВАННЯ MY GOLF CAR (WINTER EDITION)\n\
                 • Гараж: WASD ходьба | C присісти | ПКМ/Tab огляд | V орбіта\n\
                 • Інструменти: 1 Рука | 2 Тріскачка | 3 Проводка | 4 Гайковерт\n\
                 • P: Техпаспорт 2001 | O: Ворота | G: Підйомник | [ / ]: вибух-схема\n\
                 • H: Пічка/обдув скла | X: Двірники | K: Гаряча кава | I: Запуск AZD\n\
                 • Тест-драйв: W/S газ/гальмо | A/D кермо | Space ручник\n\
                 • M: Авто/Механіка 02K | E/Q: передачі | L: фари | B: аварійка | C: камера"
            ),
            TextFont {
                font: reg.into(),
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(TEXT_MAIN),
        )],
    ));
}

fn btn_node() -> Node {
    Node {
        padding: UiRect::axes(px(6.5), px(4.5)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(6)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    }
}

pub fn update_button_styles(
    active_tool: Res<ActiveTool>,
    mut btn_q: Query<
        (
            &Hovered,
            Has<Pressed>,
            &mut StyledButton,
            Option<&ToolButton>,
            Option<&ModeToggleButton>,
            &mut BackgroundColor,
        ),
        With<Button>,
    >,
) {
    for (hovered, pressed, mut styled, tool_opt, mode_opt, mut bg) in &mut btn_q {
        if let Some(tb) = tool_opt {
            styled.active = tb.0 == *active_tool;
        }
        if mode_opt.is_some() {
            bg.0 = if pressed {
                Color::srgba(0.14, 0.65, 0.40, 1.0)
            } else if hovered.get() {
                Color::srgba(0.12, 0.56, 0.34, 0.98)
            } else {
                Color::srgba(0.08, 0.45, 0.28, 0.96)
            };
            continue;
        }
        bg.0 = if pressed {
            Color::srgba(0.20, 0.55, 0.98, 1.0)
        } else if styled.active {
            BG_BTN_ACTIVE
        } else if hovered.get() {
            BG_BTN_HOVER
        } else {
            BG_BTN
        };
    }
}

pub fn update_mechanic_inspector_ui(
    mode: Res<State<GameMode>>,
    mech: Res<MechanicState>,
    registry: Res<CarAssemblyRegistry>,
    parts_q: Query<&CarPart>,
    bolts_q: Query<&BoltFastener>,
    conns_q: Query<&WiringConnector>,
    fluids: Res<EngineFluids>,
    pt: Res<PowertrainState>,
    mut q_mode_txt: Query<&mut Text, (With<ModeBtnText>, Without<InspectorText>, Without<DtcText>, Without<FluidsText>, Without<ToastText>)>,
    mut q_insp_txt: Query<&mut Text, (With<InspectorText>, Without<ModeBtnText>, Without<DtcText>, Without<FluidsText>, Without<ToastText>)>,
    mut q_dtc_txt: Query<(&mut Text, &mut TextColor), (With<DtcText>, Without<ModeBtnText>, Without<InspectorText>, Without<FluidsText>, Without<ToastText>)>,
    mut q_fluid_txt: Query<&mut Text, (With<FluidsText>, Without<ModeBtnText>, Without<InspectorText>, Without<DtcText>, Without<ToastText>)>,
    mut q_toast_txt: Query<&mut Text, (With<ToastText>, Without<ModeBtnText>, Without<InspectorText>, Without<DtcText>, Without<FluidsText>)>,
    mut vis_q: Query<
        (
            &mut Node,
            Has<RightInspectorPanel>,
            Has<CrosshairDot>,
            Has<HelpOverlay>,
            Has<ToastBanner>,
        ),
        Or<(
            With<RightInspectorPanel>,
            With<CrosshairDot>,
            With<HelpOverlay>,
            With<ToastBanner>,
        )>,
    >,
) {
    let is_mech = *mode.get() == GameMode::Mechanic;

    if let Ok(mut t) = q_mode_txt.single_mut() {
        **t = if is_mech {
            "ТЕСТ-ДРАЙВ >>".to_owned()
        } else {
            "<< У ГАРАЖ".to_owned()
        };
    }

    for (mut n, is_insp, is_cross, is_help, is_toast) in &mut vis_q {
        if is_insp || is_cross {
            n.display = if is_mech { Display::Flex } else { Display::None };
        } else if is_help {
            n.display = if mech.show_help {
                Display::Flex
            } else {
                Display::None
            };
        } else if is_toast {
            n.display = if is_mech && (mech.toast_timer > 0.0 || !registry.loaded) {
                Display::Flex
            } else {
                Display::None
            };
        }
    }

    if let Ok(mut t) = q_toast_txt.single_mut() {
        **t = if registry.loaded {
            mech.toast_text.clone()
        } else {
            "Завантаження 7 модулів glTF (Golf Mk4 + 1.6 16V AZD + 02K)...".to_owned()
        };
    }

    if let Ok(mut t) = q_insp_txt.single_mut() {
        let focus = mech.hovered_part.as_ref().or(mech.selected_part.as_ref());
        if let Some(pid) = focus {
            if let Some(meta) = catalog::lookup_part(pid) {
                let tight = registry
                    .part_bolts
                    .get(pid)
                    .map(|v| {
                        v.iter()
                            .filter_map(|&e| bolts_q.get(e).ok())
                            .filter(|b| b.looseness < 0.92)
                            .count()
                    })
                    .unwrap_or(0);
                let total = registry.part_bolts.get(pid).map(|v| v.len()).unwrap_or(0);
                let conn_info = registry
                    .part_connectors
                    .get(pid)
                    .map(|v| {
                        let ok = v
                            .iter()
                            .filter_map(|&e| conns_q.get(e).ok())
                            .filter(|c| c.connected)
                            .count();
                        format!("Роз'єми: {}/{}", ok, v.len())
                    })
                    .unwrap_or_default();
                let open_note = registry
                    .parts
                    .get(pid)
                    .and_then(|&e| parts_q.get(e).ok())
                    .and_then(|p| p.hinge)
                    .map(|h| {
                        if h.target_open {
                            " | ВІДЧИНЕНО"
                        } else {
                            " | ЗАЧИНЕНО"
                        }
                    })
                    .unwrap_or("");
                **t = format!(
                    "{}\nETKA: {} ({})\nБолти: {}/{} | Ключ: {}{}\n{}",
                    meta.name_uk,
                    meta.oem_etka,
                    meta.module.label_uk(),
                    tight,
                    total,
                    meta.default_wrench.label_uk(),
                    open_note,
                    conn_info
                );
            } else {
                **t = pid.clone();
            }
        } else {
            let installed_count = parts_q.iter().filter(|p| p.installed).count();
            **t = format!(
                "Встановлено деталей: {}/{}\nВибух-схема: {:.0}%  |  [F1] Довідка",
                installed_count,
                catalog::ALL_PARTS.len(),
                mech.exploded_target * 100.0
            );
        }
    }

    if let Ok(mut t) = q_fluid_txt.single_mut() {
        **t = format!(
            "5W-40: {:.1}/{:.1} л | G12: {:.1}/{:.1} л\nA-98: {:.0}/{:.0} л | АКБ: {:.1} В",
            fluids.oil_liters,
            EngineFluids::MAX_OIL,
            fluids.coolant_liters,
            EngineFluids::MAX_COOLANT,
            fluids.fuel_liters,
            EngineFluids::MAX_FUEL,
            fluids.battery_volts
        );
    }

    if let Ok((mut t, mut col)) = q_dtc_txt.single_mut() {
        if pt.dtc_codes.is_empty() {
            **t = format!(
                "OBD-II: ОК — помилок 0 ({} цил. активні)",
                pt.firing_cylinders
            );
            col.0 = Color::srgb(0.45, 0.92, 0.62);
        } else {
            let shown: Vec<&str> = pt.dtc_codes.iter().take(3).map(|s| s.as_str()).collect();
            **t = shown.join("\n");
            col.0 = Color::srgb(1.0, 0.64, 0.24);
        }
    }
}

pub fn update_winter_and_passport_ui(
    mode: Res<State<GameMode>>,
    winter: Res<WinterWorldState>,
    drv: Res<DrivingState>,
    mut q_strip: Query<&mut Text, With<WinterStripText>>,
    mut q_modal: Query<&mut Node, (With<TechPassportModal>, Without<FrostOverlay>)>,
    mut q_frost: Query<(&mut Node, &mut BackgroundColor, &mut BorderColor), (With<FrostOverlay>, Without<TechPassportModal>)>,
) {
    if let Ok(mut t) = q_strip.single_mut() {
        let local_label = if *mode.get() == GameMode::Driving {
            format!(
                "{}  |  Салон: {:+.0}°C  |  Коло: {}/4  |  ",
                drv.surface.label_uk(),
                winter.cabin_temp_c,
                winter.active_checkpoint
            )
        } else {
            format!(
                "Гараж: {:+.0}°C  |  Ворота: {}  |  ",
                winter.garage_temp_c,
                if winter.garage_door_open {
                    "ВІДЧ"
                } else {
                    "ЗАЧ"
                }
            )
        };
        **t = format!(
            "Зовні: {:+.0}°C  |  {}Тепло: {:.0}%  |  Енергія: {:.0}%  |  {} грн  |  Пічка [H]: {}  |  Двірники [X]: {}",
            winter.outside_temp_c,
            local_label,
            winter.player_warmth,
            winter.player_energy,
            winter.money_uah,
            if winter.cabin_heater_on { "ВКЛ" } else { "ВИКЛ" },
            if winter.wipers_on { "ВКЛ" } else { "ВИКЛ" },
        );
    }

    if let Ok(mut n) = q_modal.single_mut() {
        n.display = if winter.show_passport {
            Display::Flex
        } else {
            Display::None
        };
    }

    if let Ok((mut n, mut bg, mut border)) = q_frost.single_mut() {
        let show = *mode.get() == GameMode::Driving && winter.windshield_frost > 0.03;
        n.display = if show { Display::Flex } else { Display::None };
        let a = (winter.windshield_frost * 0.42).clamp(0.0, 0.35);
        bg.0 = Color::srgba(0.84, 0.94, 1.0, a * 0.35);
        border.set_all(Color::srgba(0.80, 0.92, 1.0, a * 1.45));
    }
}

pub fn update_cluster_ui(
    pt: Res<PowertrainState>,
    drv: Res<DrivingState>,
    mut q_rpm: Query<&mut Text, (With<ClusterRpmText>, Without<ClusterSpeedText>, Without<ClusterGearText>, Without<ClusterStatusText>, Without<ClusterLampsText>)>,
    mut q_spd: Query<&mut Text, (With<ClusterSpeedText>, Without<ClusterRpmText>, Without<ClusterGearText>, Without<ClusterStatusText>, Without<ClusterLampsText>)>,
    mut q_gear: Query<&mut Text, (With<ClusterGearText>, Without<ClusterRpmText>, Without<ClusterSpeedText>, Without<ClusterStatusText>, Without<ClusterLampsText>)>,
    mut q_stat: Query<&mut Text, (With<ClusterStatusText>, Without<ClusterRpmText>, Without<ClusterSpeedText>, Without<ClusterGearText>, Without<ClusterLampsText>)>,
    mut q_lamps: Query<(&mut Text, &mut TextColor), (With<ClusterLampsText>, Without<ClusterRpmText>, Without<ClusterSpeedText>, Without<ClusterGearText>, Without<ClusterStatusText>)>,
) {
    if let Ok(mut t) = q_rpm.single_mut() {
        **t = format!("{:.0}", pt.rpm);
    }
    if let Ok(mut t) = q_spd.single_mut() {
        **t = format!("{:.0}", drv.speed_kmh().abs());
    }
    if let Ok(mut t) = q_gear.single_mut() {
        **t = format!("ПЕРЕДАЧА: {}", drv.gear.label());
    }
    if let Ok(mut t) = q_stat.single_mut() {
        let mode_lbl = if drv.auto_shift { "AUTO" } else { "MANUAL" };
        let sprint = if let Some(best) = drv.best_0_100_s {
            format!("0-100: {:.1}с", best)
        } else if drv.sprint_timer > 0.2 {
            format!("0-100: {:.1}с", drv.sprint_timer)
        } else {
            format!("Фари:{}", if drv.headlights_on { "ВКЛ" } else { "ВИКЛ" })
        };
        **t = format!(
            "{:.0}°C  |  02K {}  |  {}  |  {}",
            pt.coolant_temp_c,
            mode_lbl,
            drv.camera_mode.label_uk(),
            sprint
        );
    }
    if let Ok((mut t, mut col)) = q_lamps.single_mut() {
        let mut active = Vec::new();
        if pt.epc_lamp {
            active.push("EPC!");
        }
        if pt.check_engine_lamp {
            active.push("CHECK!");
        }
        if pt.oil_lamp {
            active.push("OIL!");
        }
        if pt.battery_lamp {
            active.push("BAT!");
        }
        if pt.overheat_lamp {
            active.push("TEMP!");
        }
        if drv.wheel_slip {
            active.push("ASR!");
        }
        if drv.surface == crate::winter::RoadSurface::BlackIce {
            active.push("ICE!");
        }
        if active.is_empty() {
            **t = format!("AZD 16V • {} ЦИЛ. • НОРМА", pt.firing_cylinders);
            col.0 = Color::srgb(0.45, 0.90, 0.65);
        } else {
            **t = active.join("  ");
            col.0 = Color::srgb(1.0, 0.42, 0.28);
        }
    }
}

pub fn update_workbench_inventory_ui(
    mut commands: Commands,
    fonts: Option<Res<UiFonts>>,
    mech: Res<MechanicState>,
    mut inv_hash: ResMut<InventoryUiHash>,
    inv_container_q: Query<(Entity, Option<&Children>), With<InventoryContainer>>,
) {
    if inv_hash.0 != mech.workbench_inventory
        && let Some(ref fonts) = fonts
        && let Ok((container, children_opt)) = inv_container_q.single()
    {
        if let Some(ch) = children_opt {
            for child in ch.iter() {
                commands.entity(child).despawn();
            }
        }
        inv_hash.0 = mech.workbench_inventory.clone();
        for pid in &mech.workbench_inventory {
            let pid_clone = pid.clone();
            let nm = catalog::lookup_part(pid)
                .map(|m| m.name_uk)
                .unwrap_or(pid.as_str());
            let btn = commands
                .spawn((
                    Button,
                    Hovered::default(),
                    StyledButton { active: false },
                    Node {
                        width: percent(100),
                        padding: UiRect::axes(px(7), px(4)),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(5)),
                        justify_content: JustifyContent::FlexStart,
                        ..default()
                    },
                    BorderColor::all(BORDER_SUBTLE),
                    BackgroundColor(BG_BTN),
                    observe(move |_: On<Activate>, mut w: MessageWriter<MechanicAction>| {
                        w.write(MechanicAction::ReinstallPart(pid_clone.clone()));
                    }),
                    children![(
                        Text::new(format!("+ {}", nm)),
                        TextFont {
                            font: fonts.regular.clone().into(),
                            font_size: FontSize::Px(11.0),
                            ..default()
                        },
                        TextColor(TEXT_MAIN),
                    )],
                ))
                .id();
            commands.entity(container).add_child(btn);
        }
    }
}
