//! Where the program is: loading, at the main menu, playing, paused under the overlay, or putting a
//! saved game into the world.

use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::input::{ButtonState, InputSystems};
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

use super::audio::{AmbientChan, EngineChan, SfxChan};
use super::player::LookCaptureState;
use super::save::Baseline;
use super::ui::controls::CaptureInput;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    /// The loading screen.
    #[default]
    Boot,
    MainMenu,
    InGame,
}

#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InGame)]
pub enum PlayState {
    #[default]
    Running,
    /// The tabs are open and the world stands still.
    Overlay,
    /// A saved game is being put into the world, out of sight (see `save::load`).
    Loading,
}

/// Which tab an opening overlay is to show.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayAsked {
    #[default]
    LastTab,
    Settings,
}

/// Inserted by probes and tools: loading ends in play, not at the main menu.
#[derive(Resource)]
pub struct SkipMainMenu;

/// What happens only while a game is on, never behind the main menu.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InWorld;

/// The least time the loading screen is up, so that it does not flash.
const BOOT_MIN_S: f32 = 2.5;

/// Tests add single plugins without this one: nothing there is gated.
pub struct AppStatePlugin;

impl Plugin for AppStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .add_sub_state::<PlayState>()
            .init_resource::<OverlayAsked>()
            // A half loaded world pays no orders and puts nothing on the map.
            .configure_sets(Update, InWorld.run_if(in_state(AppState::InGame).and_then(not(in_state(PlayState::Loading)))))
            .configure_sets(PostUpdate, InWorld.run_if(in_state(AppState::InGame).and_then(not(in_state(PlayState::Loading)))))
            .add_systems(
                PreUpdate,
                (toggle_overlay, mute_game_input.run_if(not(in_state(PlayState::Running))))
                    .chain()
                    .after(InputSystems)
                    // A button being bound on the controls page is not Esc to anyone else.
                    .after(CaptureInput),
            )
            .add_systems(Update, leave_boot.run_if(in_state(AppState::Boot)))
            // Loading can last, or never end: the pointer is the player's until there is a game.
            .add_systems(OnEnter(AppState::Boot), free_the_cursor)
            .add_systems(OnEnter(AppState::MainMenu), free_the_cursor)
            .add_systems(OnEnter(PlayState::Running), take_the_cursor)
            .add_systems(OnExit(PlayState::Running), free_the_cursor)
            .add_systems(OnEnter(PlayState::Overlay), stop_the_world)
            .add_systems(OnExit(PlayState::Overlay), start_the_world)
            .add_systems(OnEnter(PlayState::Loading), stop_the_world)
            .add_systems(OnExit(PlayState::Loading), start_the_world);
    }
}

fn leave_boot(
    time: Res<Time>,
    // Taken once the world is complete, which the registry's two flags alone do not say.
    baseline: Option<Res<Baseline>>,
    skip: Option<Res<SkipMainMenu>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if baseline.is_some() && time.elapsed_secs() > BOOT_MIN_S {
        next.set(if skip.is_some() { AppState::InGame } else { AppState::MainMenu });
    }
}

/// Tab opens the tabs where they were left, Esc at the settings, and either shuts them. On a pad
/// Start does both and the right button shuts.
fn toggle_overlay(
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    now: Option<Res<State<PlayState>>>,
    mut next: ResMut<NextState<PlayState>>,
    mut asked: ResMut<OverlayAsked>,
) {
    // Not from `ButtonInput`: under the overlay it is emptied every frame, and the next repeat of a
    // key still held would pass for a new press. Read every frame, so that no old press waits.
    let (mut tab, mut esc) = (false, false);
    for key in keys.read().filter(|k| k.state == ButtonState::Pressed && !k.repeat) {
        tab |= key.key_code == KeyCode::Tab;
        esc |= key.key_code == KeyCode::Escape;
    }
    let Some(now) = now else { return };
    if bevy_atmos::editor::open() {
        return;
    }
    let pad = |button| pads.iter().any(|p| p.just_pressed(button));
    let both = tab || esc || pad(GamepadButton::Start);
    match now.get() {
        PlayState::Running if both => {
            *asked = if esc { OverlayAsked::Settings } else { OverlayAsked::LastTab };
            next.set(PlayState::Overlay);
        }
        PlayState::Overlay if both || pad(GamepadButton::East) => next.set(PlayState::Running),
        _ => {}
    }
}

/// Outside play the game hears nothing: no walking, no driving, no switches. The widgets of the
/// menus read the input messages, which this leaves alone.
fn mute_game_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
) {
    keys.reset_all();
    mouse.reset_all();
    motion.delta = Vec2::ZERO;
}

fn take_the_cursor(mut capture: ResMut<LookCaptureState>) {
    (capture.captured, capture.menu_open) = (true, false);
}

fn free_the_cursor(mut capture: ResMut<LookCaptureState>) {
    (capture.captured, capture.menu_open) = (false, true);
}

/// Stops the clock that physics, orders, fluids and the time of day run on, and the looping sounds,
/// which do not follow it.
fn stop_the_world(
    mut time: ResMut<Time<Virtual>>,
    engine: Option<Res<AudioChannel<EngineChan>>>,
    sfx: Option<Res<AudioChannel<SfxChan>>>,
    ambient: Option<Res<AudioChannel<AmbientChan>>>,
) {
    time.pause();
    if let Some(channel) = engine {
        channel.pause();
    }
    if let Some(channel) = sfx {
        channel.pause();
    }
    if let Some(channel) = ambient {
        channel.pause();
    }
}

fn start_the_world(
    mut time: ResMut<Time<Virtual>>,
    engine: Option<Res<AudioChannel<EngineChan>>>,
    sfx: Option<Res<AudioChannel<SfxChan>>>,
    ambient: Option<Res<AudioChannel<AmbientChan>>>,
) {
    time.unpause();
    if let Some(channel) = engine {
        channel.resume();
    }
    if let Some(channel) = sfx {
        channel.resume();
    }
    if let Some(channel) = ambient {
        channel.resume();
    }
}
