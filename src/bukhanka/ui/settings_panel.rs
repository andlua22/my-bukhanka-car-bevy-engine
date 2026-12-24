//! What the player can change, in three columns: the main menu and the overlay show the same ones.

use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Rotation};
use bevy::input_focus::AutoFocus;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui::Checked;
use bevy::ui_widgets::{Activate, SliderPrecision, ValueChange};
use bevy_atmos::time::TimeOfDay;

use super::controls::{self, ControlsPage, Rebind};
use super::tabs::card;
use super::theme::{ALERT, Chosen, Fonts, GAP, MUTED, TEXT, Tr, bold, button, checkbox, disabled_button, slider, text};
use crate::bukhanka::assets::BukhankaRoot;
use crate::bukhanka::atmos_weather::{AtmosControlState, WeatherPreset};
use crate::bukhanka::engine_sim::EngineSimState;
use crate::bukhanka::environment::GarageLightsState;
use crate::bukhanka::i18n::{Lang, Loc, LocKey, Msg};
use crate::bukhanka::save::{Autosave, SaveNotice, load};
use crate::bukhanka::state::AppState;
use crate::bukhanka::settings::{FOV_RANGE, GameSettings, SENSITIVITY_RANGE};
use crate::bukhanka::ui::main_menu::SaveSlot;

/// The button that turns every text to its language.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LanguageChoice(pub Lang);

/// What one widget of the panel changes.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Ssao,
    Taa,
    Fog,
    Shadows,
    LowGraphics,
    Fullscreen,
    Vsync,
    Fov,
    Master,
    Engine,
    Effects,
    Ambient,
    Interface,
    Sensitivity,
    InvertY,
    /// Turns the panel to the controls page.
    Controls,
    /// Sets the clock to this hour.
    Hour(f32),
    Weather(WeatherPreset),
    /// Gives the time and the weather back to the saved look.
    SavedLook,
    Lamps,
    ResetVan,
    Save,
    Load,
    /// The two answers to what `Load` asks.
    LoadYes,
    LoadNo,
    Quit,
}

/// Where Save and Load are, or what Load asks before it does anything.
#[derive(Component)]
struct GameRow;

/// The reading beside a slider.
#[derive(Component)]
struct Reading(Control);

/// What the clock says.
#[derive(Component)]
pub struct ClockReading;

/// The line where the menu and the settings say what became of a save or a load.
#[derive(Component)]
struct NoticeLine;

pub fn notice_line(fonts: &Fonts) -> impl Bundle {
    (text(fonts, LocKey::Empty, 12.0, MUTED), NoticeLine)
}

fn show_notice(
    notice: Option<Res<SaveNotice>>,
    mut lines: Query<(&mut Tr, &mut TextColor, &mut Node), With<NoticeLine>>,
) {
    let said = notice.as_ref().and_then(|n| n.0.as_ref());
    for (mut line, mut color, mut node) in &mut lines {
        let (msg, shade, display) = match said {
            Some((msg, wrong)) => (msg.clone(), if *wrong { ALERT } else { TEXT }, Display::Flex),
            None => (LocKey::Empty.into(), MUTED, Display::None),
        };
        line.set_if_neq(Tr(msg));
        color.set_if_neq(TextColor(shade));
        if node.display != display {
            node.display = display;
        }
    }
}

/// Where the panel is to be built.
#[derive(Component)]
pub struct SettingsPanel;

const HOURS: [(f32, &str); 5] = [(6.5, "06:30"), (10.5, "10:30"), (13.0, "13:00"), (17.75, "17:45"), (22.5, "22:30")];
const WEATHERS: [WeatherPreset; 5] = [
    WeatherPreset::Clear,
    WeatherPreset::Overcast,
    WeatherPreset::FoggyMorning,
    WeatherPreset::Rain,
    WeatherPreset::Snowfall,
];

/// Spawn this under the page or the menu; it fills itself.
pub fn panel() -> impl Bundle {
    (
        SettingsPanel,
        Node { width: percent(100), column_gap: px(GAP), align_items: AlignItems::Stretch, ..default() },
        Pickable::IGNORE,
    )
}

pub struct SettingsPanelPlugin;

impl Plugin for SettingsPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (mark_language, fill, show_state, show_notice).chain());
    }
}

/// On or off, for what has a checkbox.
fn flag(
    control: Control,
    settings: &GameSettings,
    atmos: &AtmosControlState,
    lamps: &GarageLightsState,
) -> Option<bool> {
    Some(match control {
        // Off under the lower graphics unless asked for again. Else, until the player has said, the
        // look says.
        Control::Ssao if settings.low_graphics => settings.low_ssao,
        Control::Ssao => settings.ssao.unwrap_or(atmos.ssao_enabled),
        Control::Taa => settings.taa,
        Control::Fog => settings.fog.unwrap_or(atmos.fog_enabled),
        Control::Shadows => settings.shadows,
        Control::LowGraphics => settings.low_graphics,
        Control::Fullscreen => settings.fullscreen,
        Control::Vsync => settings.vsync,
        Control::InvertY => settings.invert_y,
        Control::Lamps => lamps.on,
        _ => return None,
    })
}

/// Whether a choice of the time or the weather is the one in force.
fn in_force(control: Control, settings: &GameSettings, atmos: &AtmosControlState) -> Option<bool> {
    match control {
        // Until one has been chosen the sky is the look's, whatever preset the game counts it as.
        Control::Weather(preset) => Some(settings.weather.is_some() && atmos.preset == preset),
        Control::SavedLook => Some(settings.follows_the_look()),
        _ => None,
    }
}

fn clock(tod: Option<&TimeOfDay>) -> Msg {
    // A hair up, so that an hour set to the minute is not read as the one before.
    let minutes = tod.map_or(0, |tod| (tod.hours * 60.0 + 0.01) as u32 % (24 * 60));
    LocKey::SettingsClock.with(format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

/// The number behind a slider, with its range and step.
fn number(control: Control, settings: &GameSettings) -> Option<(f32, f32, f32, f32)> {
    let share = |v: f32| (v, 0.0, 1.0, 0.05);
    Some(match control {
        Control::Fov => (settings.fov_deg, FOV_RANGE.0, FOV_RANGE.1, 1.0),
        Control::Sensitivity => (settings.mouse_sensitivity, SENSITIVITY_RANGE.0, SENSITIVITY_RANGE.1, 0.1),
        Control::Master => share(settings.volume.master),
        Control::Engine => share(settings.volume.engine),
        Control::Effects => share(settings.volume.effects),
        Control::Ambient => share(settings.volume.ambient),
        Control::Interface => share(settings.volume.interface),
        _ => return None,
    })
}

fn set_number(control: Control, value: f32, settings: &mut GameSettings) {
    // Whole degrees and whole percents: what the reading says is what there is.
    let value = if control == Control::Fov { value.round() } else { (value * 100.0).round() / 100.0 };
    let at = match control {
        Control::Fov => &mut settings.fov_deg,
        Control::Sensitivity => &mut settings.mouse_sensitivity,
        Control::Master => &mut settings.volume.master,
        Control::Engine => &mut settings.volume.engine,
        Control::Effects => &mut settings.volume.effects,
        Control::Ambient => &mut settings.volume.ambient,
        Control::Interface => &mut settings.volume.interface,
        _ => return,
    };
    *at = value;
}

fn reading(control: Control, value: f32) -> Msg {
    match control {
        Control::Fov => LocKey::SettingsDegrees.with(format!("{value:.0}")),
        _ => LocKey::HudPercent.with(format!("{:.0}", value * 100.0)),
    }
}

fn check(parent: &mut ChildSpawnerCommands, fonts: &Fonts, label: LocKey, control: Control, on: bool) {
    let mut made = parent.spawn((checkbox(fonts, label), control));
    if on {
        made.insert(Checked);
    }
    made.observe(
        move |change: On<ValueChange<bool>>, mut settings: ResMut<GameSettings>, mut lamps: ResMut<GarageLightsState>| {
            let on = change.value;
            match control {
                Control::Ssao => settings.choose_ssao(on),
                Control::Taa => settings.taa = on,
                Control::Fog => settings.fog = Some(on),
                Control::Shadows => settings.shadows = on,
                Control::LowGraphics => settings.set_low_graphics(on),
                Control::Fullscreen => settings.fullscreen = on,
                Control::Vsync => settings.vsync = on,
                Control::InvertY => settings.invert_y = on,
                Control::Lamps => lamps.on = on,
                _ => {}
            }
        },
    );
}

fn slide(parent: &mut ChildSpawnerCommands, fonts: &Fonts, label: LocKey, control: Control, settings: &GameSettings) {
    let Some((value, min, max, step)) = number(control, settings) else { return };
    let row = Node { column_gap: px(GAP), align_items: AlignItems::Center, min_height: px(24), ..default() };
    parent.spawn((row, Pickable::IGNORE)).with_children(|row| {
        row.spawn((text(fonts, label, 12.0, MUTED), Node { width: px(112), flex_shrink: 0.0, ..default() }));
        row.spawn((slider(value, min, max, step), SliderPrecision(2), control)).observe(
            move |change: On<ValueChange<f32>>, mut settings: ResMut<GameSettings>| {
                set_number(control, change.value, &mut settings);
            },
        );
        row.spawn((
            Node { width: px(44), flex_shrink: 0.0, justify_content: JustifyContent::FlexEnd, ..default() },
            Pickable::IGNORE,
            children![(bold(fonts, reading(control, value), 12.0, TEXT), Reading(control))],
        ));
    });
}

/// A row of buttons that folds where it runs out of width.
fn folding() -> impl Bundle {
    (Node { flex_wrap: FlexWrap::Wrap, column_gap: px(6), row_gap: px(6), ..default() }, Pickable::IGNORE)
}

fn column() -> impl Bundle {
    (
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(GAP),
            ..default()
        },
        Pickable::IGNORE,
    )
}

#[allow(clippy::too_many_arguments)]
fn fill(
    mut commands: Commands,
    panels: Query<(Entity, Ref<SettingsPanel>)>,
    mut page: ResMut<ControlsPage>,
    mut rebind: ResMut<Rebind>,
    fonts: Res<Fonts>,
    loc: Res<Loc>,
    settings: Res<GameSettings>,
    lamps: Res<GarageLightsState>,
    atmos: Res<AtmosControlState>,
    tod: Option<Res<TimeOfDay>>,
    state: Option<Res<State<AppState>>>,
) {
    // At the menu there is no game to save, and Continue is the button that loads.
    let in_game = state.is_some_and(|s| *s.get() == AppState::InGame);
    // Turning to the controls page or from it builds the panel anew.
    let turned = page.is_changed();
    for (panel, made) in &panels {
        if made.is_added() {
            // New settings open on their first page.
            *page.bypass_change_detection() = ControlsPage::Closed;
            rebind.came_back = false;
        } else if !turned {
            continue;
        }
        let back = std::mem::take(&mut rebind.came_back);
        let on = |control| flag(control, &settings, &atmos, &lamps).unwrap_or(false);
        commands.entity(panel).despawn_related::<Children>().with_children(|panel| {
            if *page != ControlsPage::Closed {
                controls::build(panel, &fonts, *page, &settings.bindings);
                return;
            }
            panel.spawn(column()).with_children(|col| {
                card(col, &fonts, LocKey::SettingsGraphics, Node::default()).with_children(|card| {
                    card.spawn(folding()).with_children(|row| {
                        for (label, control) in [
                            (LocKey::SettingsSsao, Control::Ssao),
                            (LocKey::SettingsTaa, Control::Taa),
                            (LocKey::SettingsFog, Control::Fog),
                            (LocKey::SettingsShadows, Control::Shadows),
                        ] {
                            check(row, &fonts, label, control, on(control));
                        }
                    });
                    check(card, &fonts, LocKey::SettingsLowGraphics, Control::LowGraphics, on(Control::LowGraphics));
                    card.spawn(folding()).with_children(|row| {
                        for (label, control) in
                            [(LocKey::SettingsFullscreen, Control::Fullscreen), (LocKey::SettingsVsync, Control::Vsync)]
                        {
                            check(row, &fonts, label, control, on(control));
                        }
                    });
                    slide(card, &fonts, LocKey::SettingsFov, Control::Fov, &settings);
                });
                card(col, &fonts, LocKey::SettingsMouse, Node::default()).with_children(|card| {
                    slide(card, &fonts, LocKey::SettingsSensitivity, Control::Sensitivity, &settings);
                    check(card, &fonts, LocKey::SettingsInvertY, Control::InvertY, on(Control::InvertY));
                    let mut open = card.spawn((button(&fonts, LocKey::SettingsControls), Control::Controls));
                    open.observe(|_: On<Activate>, mut page: ResMut<ControlsPage>| *page = ControlsPage::Foot);
                    if back {
                        open.insert(AutoFocus);
                    }
                });
                card(col, &fonts, LocKey::SettingsLanguage, Node::default()).with_children(|card| {
                    card.spawn(folding()).with_children(|row| languages(row, &fonts, loc.lang));
                });
            });
            panel.spawn(column()).with_children(|col| {
                card(col, &fonts, LocKey::SettingsSound, Node::default()).with_children(|card| {
                    for (label, control) in [
                        (LocKey::SettingsMaster, Control::Master),
                        (LocKey::SettingsEngine, Control::Engine),
                        (LocKey::SettingsEffects, Control::Effects),
                        (LocKey::SettingsAmbient, Control::Ambient),
                        (LocKey::SettingsInterface, Control::Interface),
                    ] {
                        slide(card, &fonts, label, control, &settings);
                    }
                });
                card(col, &fonts, LocKey::SettingsTime, Node::default()).with_children(|card| {
                    card.spawn((bold(&fonts, clock(tod.as_deref()), 12.0, TEXT), ClockReading));
                    card.spawn(folding()).with_children(|row| {
                        for (hour, label) in HOURS {
                            row.spawn((button(&fonts, LocKey::Plain.with(label)), Control::Hour(hour))).observe(
                                move |_: On<Activate>, mut settings: ResMut<GameSettings>| settings.choose_hour(hour),
                            );
                        }
                    });
                });
                card(col, &fonts, LocKey::SettingsWeather, Node::default()).with_children(|card| {
                    card.spawn(folding()).with_children(|row| {
                        for preset in WEATHERS {
                            let chosen = Chosen(settings.weather.is_some() && atmos.preset == preset);
                            row.spawn((button(&fonts, preset.key()), Control::Weather(preset), chosen)).observe(
                                move |_: On<Activate>, mut settings: ResMut<GameSettings>| {
                                    settings.choose_weather(preset);
                                },
                            );
                        }
                    });
                    // One button for both: the hour of the Time card goes back with the weather.
                    let chosen = Chosen(settings.follows_the_look());
                    card.spawn((button(&fonts, LocKey::SettingsSavedLook), Control::SavedLook, chosen)).observe(
                        |_: On<Activate>, mut settings: ResMut<GameSettings>| settings.follow_the_look(),
                    );
                });
            });
            panel.spawn(column()).with_children(|col| {
                card(col, &fonts, LocKey::SettingsYard, Node::default()).with_children(|card| {
                    check(card, &fonts, LocKey::SettingsLamps, Control::Lamps, on(Control::Lamps));
                    card.spawn((button(&fonts, LocKey::SettingsResetVan), Control::ResetVan)).observe(reset_van);
                });
                card(col, &fonts, LocKey::SettingsGame, Node::default()).with_children(|card| {
                    let column = Node { flex_direction: FlexDirection::Column, row_gap: px(6), ..default() };
                    card.spawn((GameRow, column, Pickable::IGNORE)).with_children(|game| {
                        save_and_load(game, &fonts, in_game, false);
                    });
                    card.spawn(notice_line(&fonts));
                    card.spawn((button(&fonts, LocKey::MenuQuit), Control::Quit)).observe(
                        |_: On<Activate>, mut exit: MessageWriter<AppExit>| {
                            exit.write(AppExit::Success);
                        },
                    );
                    card.spawn(text(&fonts, LocKey::SettingsEditorKey, 11.0, MUTED));
                });
            });
        });
    }
}

fn languages(row: &mut ChildSpawnerCommands, fonts: &Fonts, lang: Lang) {
    for choice in Lang::ALL {
        // Each language is offered under its own name.
        let name = match choice {
            Lang::Uk => LocKey::LanguageUkrainian,
            Lang::En => LocKey::LanguageEnglish,
        };
        row.spawn((button(fonts, name), LanguageChoice(choice), Chosen(choice == lang))).observe(
            move |_: On<Activate>, mut settings: ResMut<GameSettings>| settings.language = choice,
        );
    }
}

/// Puts the van back where a new game has it, on its wheels, at rest and braked.
fn reset_van(
    _: On<Activate>,
    mut sim: ResMut<EngineSimState>,
    mut van: Query<
        (&mut Transform, &mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity),
        With<BukhankaRoot>,
    >,
) {
    let home = Vec3::new(0.0, 0.04, 0.0);
    (sim.veh_pos, sim.veh_yaw, sim.veh_speed, sim.veh_pitch, sim.veh_roll) = (home, 0.0, 0.0, 0.0, 0.0);
    (sim.handbrake, sim.gear, sim.lever_gap) = (true, 0, (-1, 1));
    // The transform too: physics is stopped under the overlay, and the van is to be seen to move.
    if let Ok((mut at, mut position, mut rotation, mut linear, mut angular)) = van.single_mut() {
        (at.translation, at.rotation) = (home, Quat::IDENTITY);
        (position.0, rotation.0) = (home, Quat::IDENTITY);
        (linear.0, angular.0) = (Vec3::ZERO, Vec3::ZERO);
    }
}

/// `back`: the question was answered no, and the focus goes back to where it was asked from.
fn save_and_load(game: &mut ChildSpawnerCommands, fonts: &Fonts, in_game: bool, back: bool) {
    game.spawn(folding()).with_children(|row| {
        if !in_game {
            row.spawn((disabled_button(fonts, LocKey::SettingsSave), Control::Save));
            row.spawn((disabled_button(fonts, LocKey::SettingsLoad), Control::Load));
            return;
        }
        row.spawn((button(fonts, LocKey::SettingsSave), Control::Save)).observe(ask_to_save);
        let mut load = row.spawn((button(fonts, LocKey::SettingsLoad), Control::Load));
        load.observe(ask_before_loading);
        if back {
            load.insert(AutoFocus);
        }
    });
}

/// One press of Load must not throw away what was played since the last save.
fn ask_before_loading(
    _: On<Activate>,
    mut commands: Commands,
    slot: Res<SaveSlot>,
    fonts: Res<Fonts>,
    rows: Query<Entity, With<GameRow>>,
    mut notice: ResMut<SaveNotice>,
) {
    // With nothing saved there is nothing to ask about: the load itself says so.
    if !slot.exists() {
        commands.queue(load::ask);
        return;
    }
    notice.0 = None;
    for row in &rows {
        commands.entity(row).despawn_related::<Children>().with_children(|game| {
            game.spawn(text(&fonts, LocKey::SettingsLoadAsk, 12.0, TEXT));
            game.spawn(folding()).with_children(|row| {
                row.spawn((button(&fonts, LocKey::SettingsLoad), Control::LoadYes)).observe(answer_load);
                // The harmless answer is the one Enter finds.
                row.spawn((button(&fonts, LocKey::MenuStartOverNo), Control::LoadNo, AutoFocus)).observe(answer_load);
            });
        });
    }
}

fn answer_load(
    answer: On<Activate>,
    mut commands: Commands,
    controls: Query<&Control>,
    fonts: Res<Fonts>,
    rows: Query<Entity, With<GameRow>>,
) {
    let yes = controls.get(answer.entity) == Ok(&Control::LoadYes);
    for row in &rows {
        commands.entity(row).despawn_related::<Children>().with_children(|game| {
            save_and_load(game, &fonts, true, !yes);
        });
    }
    if yes {
        commands.queue(load::ask);
    }
}

fn ask_to_save(_: On<Activate>, mut autosave: ResMut<Autosave>, mut notice: ResMut<SaveNotice>) {
    // What was said of the save before would read as said of this one.
    notice.0 = None;
    autosave.ask();
}

fn mark_language(loc: Res<Loc>, mut choices: Query<(&LanguageChoice, &mut Chosen)>) {
    if !loc.is_changed() {
        return;
    }
    for (choice, mut chosen) in &mut choices {
        chosen.set_if_neq(Chosen(choice.0 == loc.lang));
    }
}

/// The boxes, the readings and the weather in force follow what they stand for, whoever changed it.
fn show_state(
    mut commands: Commands,
    settings: Res<GameSettings>,
    lamps: Res<GarageLightsState>,
    atmos: Res<AtmosControlState>,
    mut widgets: Query<(Entity, &Control, Has<Checked>, Option<&mut Chosen>)>,
    mut readings: Query<(&Reading, &mut Tr)>,
    tod: Option<Res<TimeOfDay>>,
    mut clocks: Query<&mut Tr, (With<ClockReading>, Without<Reading>)>,
) {
    for (widget, &control, checked, chosen) in &mut widgets {
        if let Some(on) = flag(control, &settings, &atmos, &lamps) {
            if on && !checked {
                commands.entity(widget).insert(Checked);
            } else if !on && checked {
                commands.entity(widget).remove::<Checked>();
            }
        }
        if let (Some(on), Some(mut chosen)) = (in_force(control, &settings, &atmos), chosen) {
            chosen.set_if_neq(Chosen(on));
        }
    }
    for (&Reading(control), mut tr) in &mut readings {
        if let Some((value, ..)) = number(control, &settings) {
            tr.set_if_neq(Tr(reading(control, value)));
        }
    }
    for mut tr in &mut clocks {
        tr.set_if_neq(Tr(clock(tod.as_deref())));
    }
}
