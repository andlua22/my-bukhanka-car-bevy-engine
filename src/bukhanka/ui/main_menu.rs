//! The main menu: a panel on the left third over the live world, while the camera goes round the van.

use std::f32::consts::TAU;
use std::path::PathBuf;

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::{AutoFocus, InputFocusVisible};
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::ui_widgets::Activate;

use super::controls::{ControlsPage, Rebind};
use super::credits;
use super::settings_panel;
use super::theme::{Fonts, GAP, TEXT, button, disabled_button, editor_has_the_pad, header, panel, text};
use crate::bukhanka::assets::BukhankaRegistry;
use crate::bukhanka::i18n::LocKey;
use crate::bukhanka::inventory::{HandsState, InteractionTarget};
use crate::bukhanka::player::{FirstPersonPlayer, PlayerCamera, STAND_EYE_M, update_mouse_look_and_cab_cam};
use crate::bukhanka::player_character::FpSegment;
use crate::bukhanka::save::io::{self, SaveWriter};
use crate::bukhanka::save::load;
use crate::bukhanka::settings::data_dir;
use crate::bukhanka::state::AppState;

/// Where the saved game is, if there is a place for one.
#[derive(Resource, Debug, Clone)]
pub struct SaveSlot(pub Option<PathBuf>);

impl Default for SaveSlot {
    fn default() -> Self {
        let var = |name| std::env::var_os(name);
        Self(data_dir(var("XDG_DATA_HOME"), var("HOME"), var("APPDATA")).map(|dir| dir.join("slot.ron")))
    }
}

impl SaveSlot {
    /// Whether there is a game to continue, in the slot or in the one before it.
    pub fn exists(&self) -> bool {
        self.0.as_deref().is_some_and(io::exists)
    }
}

/// How far round the van the camera is, radians from its nose.
#[derive(Resource, Debug)]
pub struct MenuOrbit(pub f32);

const ORBIT_CENTRE: Vec3 = Vec3::new(0.0, 1.1, 0.0);
const ORBIT_RADIUS: f32 = 5.2;
const ORBIT_HEIGHT: f32 = 1.7;
const ORBIT_RAD_PER_S: f32 = 6.0 * TAU / 360.0;
/// How far the eye may go: to either side, back and front. The sides stop short of the parts shelf
/// on the right and the lamp stand on the left, both of which are as tall as the eye.
const BOUNDS: (f32, f32, f32) = (3.7, -4.9, 4.6);
/// The gate leaves stand open into the garage: this far forward the eye stays between them.
const GATE_FROM_Z: f32 = 2.6;
const BETWEEN_GATES_X: f32 = 1.9;

/// Where the menu's camera is at this angle: on its circle, or nearer where the garage is narrower.
pub fn orbit_eye(angle: f32) -> Vec3 {
    let (x, z) = angle.sin_cos();
    let (side, back, front) = BOUNDS;
    let to_side = side / x.abs();
    let to_end = if z < 0.0 { back / z } else { front / z };
    let past_gates = if z > 0.0 { (GATE_FROM_Z / z).max(BETWEEN_GATES_X / x.abs()) } else { f32::INFINITY };
    let out = ORBIT_RADIUS.min(to_side).min(to_end).min(past_gates);
    Vec3::new(x * out, ORBIT_HEIGHT, z * out)
}

/// What the panel shows, and which of the first screen's buttons to come back to.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
enum Screen {
    #[default]
    Start,
    /// Asked before a new game where there is a saved one.
    StartOver,
    /// The saved game could not be copied aside, so no new one was started.
    NotKept,
    Settings,
    /// Whose work is in the game.
    Credits,
    /// The first screen again, on the button that led away from it.
    BackFromStartOver,
    BackFromSettings,
    BackFromCredits,
}

impl Screen {
    fn back(self) -> Option<Self> {
        match self {
            Self::StartOver | Self::NotKept => Some(Self::BackFromStartOver),
            Self::Settings => Some(Self::BackFromSettings),
            Self::Credits => Some(Self::BackFromCredits),
            _ => None,
        }
    }
}

#[derive(Component)]
struct MenuBody;

/// The whole of the menu's side of the screen: the settings need more of it than the buttons do.
#[derive(Component)]
struct MenuRoot;

pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveSlot>()
            .init_resource::<SaveWriter>()
            .init_resource::<Screen>()
            .insert_resource(MenuOrbit(0.6))
            .add_systems(OnEnter(AppState::MainMenu), (spawn_menu, step_out_of_the_world))
            .add_systems(OnExit(AppState::MainMenu), give_the_eye_back)
            .add_systems(Update, (go_back, fill_menu).chain().run_if(in_state(AppState::MainMenu)))
            .add_systems(
                PostUpdate,
                orbit_camera
                    .after(update_mouse_look_and_cab_cam)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(AppState::MainMenu)),
            );
    }
}

fn spawn_menu(mut commands: Commands, fonts: Res<Fonts>, mut screen: ResMut<Screen>, mut ring: ResMut<InputFocusVisible>) {
    *screen = Screen::Start;
    ring.0 = true;
    commands.spawn((
        Name::new("MainMenu"),
        MenuRoot,
        DespawnOnExit(AppState::MainMenu),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100.0 / 3.0),
            height: percent(100),
            padding: UiRect::all(px(24)),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            ..default()
        },
        GlobalZIndex(10),
        Pickable::IGNORE,
        children![(
            panel(Node {
                padding: UiRect::all(px(16)),
                flex_direction: FlexDirection::Column,
                row_gap: px(16),
                max_width: px(1240),
                align_self: AlignSelf::Center,
                width: percent(100),
                ..default()
            }),
            children![
                header(&fonts, LocKey::GameTitle, 24.0),
                (
                    MenuBody,
                    Node { flex_direction: FlexDirection::Column, row_gap: px(GAP), ..default() },
                    Pickable::IGNORE,
                ),
            ],
        )],
    ));
}

/// Nothing of the player shows or points at anything while the menu is up.
fn step_out_of_the_world(
    mut commands: Commands,
    rig: Query<Entity, With<FpSegment>>,
    mut target: ResMut<InteractionTarget>,
) {
    // The rig comes back with the game.
    for part in &rig {
        commands.entity(part).despawn();
    }
    target.set_if_neq(InteractionTarget::default());
}

fn fill_menu(
    mut commands: Commands,
    screen: Res<Screen>,
    body: Query<(Entity, Ref<MenuBody>)>,
    fonts: Res<Fonts>,
    slot: Res<SaveSlot>,
    mut root: Query<&mut Node, With<MenuRoot>>,
) {
    let Ok((body, added)) = body.single() else { return };
    if !(screen.is_changed() || added.is_added()) {
        return;
    }
    // A third of the screen for the buttons, all of it for the settings and the credits.
    let wide = if matches!(*screen, Screen::Settings | Screen::Credits) { 100.0 } else { 100.0 / 3.0 };
    if let Ok(mut root) = root.single_mut() {
        root.width = percent(wide);
    }
    commands.entity(body).despawn_related::<Children>().with_children(|menu| match *screen {
        Screen::Start | Screen::BackFromStartOver | Screen::BackFromSettings | Screen::BackFromCredits => {
            start_screen(menu, &fonts, *screen, slot.exists())
        }
        Screen::Credits => {
            menu.spawn(header(&fonts, LocKey::MenuCredits, 15.0));
            credits::build(menu, &fonts);
            menu.spawn((button(&fonts, LocKey::MenuBack), AutoFocus))
                .observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::BackFromCredits);
        }
        Screen::StartOver => start_over_screen(menu, &fonts),
        Screen::NotKept => not_kept_screen(menu, &fonts),
        Screen::Settings => {
            menu.spawn(header(&fonts, LocKey::MenuSettings, 15.0));
            menu.spawn(settings_panel::panel());
            menu.spawn((button(&fonts, LocKey::MenuBack), AutoFocus)).observe(
                |_: On<Activate>, mut screen: ResMut<Screen>, mut page: ResMut<ControlsPage>, mut rebind: ResMut<Rebind>| {
                    // From the controls page it leads to the settings, as the page's own does.
                    if *page == ControlsPage::Closed {
                        *screen = Screen::BackFromSettings;
                    } else {
                        *page = ControlsPage::Closed;
                        rebind.came_back = true;
                    }
                },
            );
        }
    });
}

fn play(_: On<Activate>, mut commands: Commands) {
    commands.queue(load::ask);
}

/// The saved game, if there is one, is first copied where nothing writes over it: the new game's
/// own saves are to take its place. From here on the game is written.
fn new_game(
    _: On<Activate>,
    slot: Res<SaveSlot>,
    mut writer: ResMut<SaveWriter>,
    mut screen: ResMut<Screen>,
    mut next: ResMut<NextState<AppState>>,
    registry: Option<Res<BukhankaRegistry>>,
    hands: Option<ResMut<HandsState>>,
) {
    if let Some(slot) = &slot.0 {
        match io::keep_old(slot) {
            Ok(copies) => copies.iter().for_each(|copy| info!("save: the old game is kept as {}", copy.display())),
            Err(error) => {
                warn!("save: cannot keep the old game: {error}");
                *screen = Screen::NotKept;
                return;
            }
        }
    }
    let elsewhere = !writer.arm(slot.0.as_deref());
    // The game may be played, but it is not written: why is said now, that it is not, by the HUD
    // from here on.
    let failed = registry.map(|r| r.failed_files.join(", ")).filter(|files| !files.is_empty());
    let why = failed
        .map(|files| LocKey::SaveModules.with(files))
        .or_else(|| elsewhere.then(|| LocKey::SaveElsewhere.into()));
    if let (Some(why), Some(mut hands)) = (why, hands) {
        hands.notify(why);
    }
    next.set(AppState::InGame);
}

fn start_screen(menu: &mut ChildSpawnerCommands, fonts: &Fonts, screen: Screen, saved: bool) {
    if saved {
        menu.spawn(button(fonts, LocKey::MenuContinue)).observe(play);
    } else {
        menu.spawn(disabled_button(fonts, LocKey::MenuContinue));
    }
    let mut new = menu.spawn(button(fonts, LocKey::MenuNewGame));
    if saved {
        new.observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::StartOver);
    } else {
        new.observe(new_game);
    }
    if !matches!(screen, Screen::BackFromSettings | Screen::BackFromCredits) {
        new.insert(AutoFocus);
    }
    let mut settings = menu.spawn(button(fonts, LocKey::MenuSettings));
    settings.observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::Settings);
    if screen == Screen::BackFromSettings {
        settings.insert(AutoFocus);
    }
    let mut about = menu.spawn(button(fonts, LocKey::MenuCredits));
    about.observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::Credits);
    if screen == Screen::BackFromCredits {
        about.insert(AutoFocus);
    }
    menu.spawn(button(fonts, LocKey::MenuQuit))
        .observe(|_: On<Activate>, mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        });
    // Why Continue did not.
    menu.spawn(settings_panel::notice_line(fonts));
}

fn start_over_screen(menu: &mut ChildSpawnerCommands, fonts: &Fonts) {
    menu.spawn(text(fonts, LocKey::MenuStartOver, 14.0, TEXT));
    menu.spawn(button(fonts, LocKey::MenuStartOverYes)).observe(new_game);
    // The harmless answer is the one Enter finds.
    menu.spawn((button(fonts, LocKey::MenuStartOverNo), AutoFocus))
        .observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::BackFromStartOver);
}

fn not_kept_screen(menu: &mut ChildSpawnerCommands, fonts: &Fonts) {
    menu.spawn(text(fonts, LocKey::MenuOldNotKept, 14.0, TEXT));
    menu.spawn((button(fonts, LocKey::MenuBack), AutoFocus))
        .observe(|_: On<Activate>, mut screen: ResMut<Screen>| *screen = Screen::BackFromStartOver);
}

/// Esc and a pad's right button.
fn go_back(
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    mut screen: ResMut<Screen>,
    mut editor: Local<bool>,
) {
    if editor_has_the_pad(&mut editor) {
        keys.clear();
        return;
    }
    let esc = keys
        .read()
        .filter(|k| k.key_code == KeyCode::Escape && k.state == ButtonState::Pressed && !k.repeat)
        .count()
        > 0;
    let east = pads.iter().any(|p| p.just_pressed(GamepadButton::East));
    if (esc || east)
        && let Some(back) = screen.back()
    {
        *screen = back;
    }
}

/// The camera is the player's child, so its place in the world is put back into the player's frame.
fn orbit_camera(
    time: Res<Time<Real>>,
    mut orbit: ResMut<MenuOrbit>,
    player: Query<&Transform, (With<FirstPersonPlayer>, Without<PlayerCamera>)>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
) {
    let (Ok(body), Ok(mut eye)) = (player.single(), camera.single_mut()) else { return };
    // A frame that hitched does not throw the view round.
    orbit.0 = (orbit.0 + ORBIT_RAD_PER_S * time.delta_secs().min(0.1)) % TAU;
    let view = Transform::from_translation(orbit_eye(orbit.0)).looking_at(ORBIT_CENTRE, Vec3::Y);
    *eye = GlobalTransform::from(view).reparented_to(&GlobalTransform::from(*body));
}

/// The look system turns the camera every frame but only eases its height, so that is set at once.
fn give_the_eye_back(mut camera: Query<&mut Transform, With<PlayerCamera>>) {
    for mut eye in &mut camera {
        eye.translation = Vec3::new(0.0, STAND_EYE_M, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orbit_stays_inside_the_garage_and_on_its_bearing() {
        for degrees in 0..360 {
            let angle = (degrees as f32).to_radians();
            let eye = orbit_eye(angle);
            assert!(eye.x.abs() <= 3.701 && (-4.901..=4.601).contains(&eye.z), "{degrees}: {eye}");
            assert!(eye.xz().length() <= ORBIT_RADIUS + 1e-4, "{degrees}: {eye}");
            assert!(eye.z <= GATE_FROM_Z + 1e-3 || eye.x.abs() <= BETWEEN_GATES_X + 1e-3, "{degrees}: {eye}");
            // Never up against the van.
            assert!(eye.xz().length() > 3.0, "{degrees}: {eye}");
            let off = eye.x.atan2(eye.z) - angle;
            assert!(off.sin().abs() < 1e-4 && off.cos() > 0.0, "{degrees}: {eye}");
        }
        assert_eq!(orbit_eye(0.0), Vec3::new(0.0, ORBIT_HEIGHT, 4.6));
    }
}
