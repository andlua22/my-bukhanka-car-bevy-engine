//! The save in the running game: the world as it was born, and when the game is written to the
//! slot. Nothing is written unless the writer is armed, which only a game really in progress does:
//! a new game started, or a load finished.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::app::OnAppExitSystems;
use bevy::prelude::*;

use super::super::assets::{BUKHANKA_GLBS, BukhankaRegistry, WorkshopSpawnQueue};
use super::super::fluids::VehicleFluids;
use super::super::i18n::{LocKey, Msg};
use super::super::inventory::HandsState;
use super::super::engine_sim::EngineSimState;
use super::super::state::{AppState, PlayState, SkipMainMenu};
use super::super::tire_physics::VehicleTiresState;
use super::super::ui::main_menu::SaveSlot;
use super::capture::capture;
use super::dto::SaveV1;
use super::io::{SaveWriter, WriteError};
use super::load::LoadPlugin;

/// Seconds of play between two saves of its own.
pub const AUTOSAVE_S: f32 = 120.0;
/// Before a write that failed is tried again.
const RETRY_S: u64 = 30;
/// Frames after the last thing is in the world for what follows from it: shelf stock becomes
/// displays, the rims get their tyres.
const SETTLE_FRAMES: u32 = 5;

/// The world as it was born, once it is all there: what a file is laid over (`merge`).
#[derive(Resource, Debug, Clone)]
pub struct Baseline(pub SaveV1);

/// When the game is next to be written.
#[derive(Resource, Debug)]
pub struct Autosave {
    /// Seconds of play between saves.
    pub every_s: f32,
    played_s: f32,
    /// A save is due, and waits for the hands to be done.
    due: bool,
    /// The player asked for one, and is to be told that it was made.
    asked: bool,
    /// The same of the write that is running.
    telling: bool,
    was_in_cab: bool,
    not_before: Duration,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            every_s: AUTOSAVE_S,
            played_s: 0.0,
            due: false,
            asked: false,
            telling: false,
            was_in_cab: false,
            not_before: Duration::ZERO,
        }
    }
}

/// What the menu and the settings tab say of the save, where no HUD is there to say it. The flag:
/// something went wrong.
#[derive(Resource, Debug, Default)]
pub struct SaveNotice(pub Option<(Msg, bool)>);

fn forget_the_notice(mut notice: ResMut<SaveNotice>) {
    notice.0 = None;
}

impl Autosave {
    /// The Save button.
    pub fn ask(&mut self) {
        self.asked = true;
    }
}

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveSlot>()
            .init_resource::<SaveWriter>()
            .init_resource::<Autosave>()
            .init_resource::<SaveNotice>()
            .add_plugins(LoadPlugin)
            .add_systems(PreStartup, probes_keep_no_game)
            .add_systems(OnExit(PlayState::Overlay), forget_the_notice)
            .add_systems(OnExit(AppState::MainMenu), forget_the_notice)
            // In `Last`: what the frame's commands ask for is done, and the player who left the cab
            // has been set down beside it. Closing the window says `AppExit` here too.
            .add_systems(
                Last,
                (take_the_baseline.run_if(not(resource_exists::<Baseline>)), keep_the_game)
                    .chain()
                    .in_set(OnAppExitSystems),
            );
    }
}

/// As with the settings: a probe reads nobody's game and writes none.
fn probes_keep_no_game(skip: Option<Res<SkipMainMenu>>, mut slot: ResMut<SaveSlot>) {
    if skip.is_some() {
        slot.0 = None;
    }
}

/// Every model loaded or given up on, and every workshop thing made of them.
fn complete(world: &World) -> bool {
    let models = world.get_resource::<BukhankaRegistry>().is_some_and(|r| {
        r.vehicle_ready && r.tools_ready && r.modules_loaded + r.failed_files.len() >= BUKHANKA_GLBS.len()
    });
    models
        && world.get_resource::<WorkshopSpawnQueue>().is_none_or(|q| q.entities.is_empty())
        && world.get_resource::<VehicleTiresState>().is_none_or(|t| t.attached_entities)
}

fn take_the_baseline(world: &mut World, mut settled: Local<u32>) {
    if !complete(world) {
        *settled = 0;
        return;
    }
    *settled += 1;
    if *settled >= SETTLE_FRAMES {
        let save = capture(world);
        world.insert_resource(Baseline(save));
    }
}

/// A world that lacks a model would be written over one that had it.
fn whole(registry: Option<&BukhankaRegistry>) -> bool {
    registry.is_none_or(|r| r.failed_files.is_empty())
}

/// Whether the game being played is one that no save will be made of, though there is a slot: what
/// the HUD keeps saying while it is so.
pub fn goes_unsaved(slot: &SaveSlot, writer: &SaveWriter, registry: Option<&BukhankaRegistry>) -> bool {
    slot.0.is_some() && !(writer.armed() && whole(registry))
}

/// The slot to write to, if what is in the world is the player's game.
fn slot_of_the_game(world: &World) -> Option<PathBuf> {
    let armed = world.resource::<SaveWriter>().armed();
    let in_game = world.get_resource::<State<AppState>>().is_some_and(|s| *s.get() == AppState::InGame);
    // Named, so that a load's own state is not one of them.
    let playing = world
        .get_resource::<State<PlayState>>()
        .is_some_and(|s| matches!(s.get(), PlayState::Running | PlayState::Overlay));
    (armed && in_game && playing && whole(world.get_resource::<BukhankaRegistry>())).then(|| world.resource::<SaveSlot>().0.clone()).flatten()
}

/// Whether the hands are part way through something that a save would cut in two.
fn busy_hands(world: &World) -> bool {
    let hands = world.get_resource::<HandsState>();
    hands.is_some_and(|h| h.stroke.is_some() || h.dragging.is_some() || h.pour_tilt > 0.0)
        || world.get_resource::<VehicleFluids>().is_some_and(|f| f.pouring_active)
}

/// Said on the HUD and where the Save and Load buttons are.
pub(super) fn say(world: &mut World, what: LocKey) {
    if let Some(mut hands) = world.get_resource_mut::<HandsState>() {
        hands.notify(what);
    }
    let wrong = matches!(what, LocKey::SaveFailed | LocKey::LoadNotKept | LocKey::SaveElsewhere);
    if let Some(mut notice) = world.get_resource_mut::<SaveNotice>() {
        notice.0 = Some((what.into(), wrong));
    }
}

fn now(world: &World) -> Duration {
    world.get_resource::<Time<Real>>().map_or(Duration::ZERO, Time::elapsed)
}

fn timed_capture(world: &mut World) -> SaveV1 {
    let began = Instant::now();
    let save = capture(world);
    info!("save: captured in {:.2} ms", began.elapsed().as_secs_f64() * 1000.0);
    save
}

pub(super) fn written(world: &mut World, result: Result<(), WriteError>) {
    let now = now(world);
    let mut auto = world.resource_mut::<Autosave>();
    let telling = std::mem::take(&mut auto.telling);
    match result {
        Ok(()) => {
            info!("save: written");
            if telling {
                say(world, LocKey::SaveDone);
            }
        }
        Err(error) => {
            warn!("save: not written: {error:?}");
            auto.due = true;
            auto.not_before = now + Duration::from_secs(RETRY_S);
            say(world, LocKey::SaveFailed);
        }
    }
}

fn keep_the_game(world: &mut World) {
    if let Some(result) = world.resource_mut::<SaveWriter>().poll() {
        written(world, result);
    }
    let slot = slot_of_the_game(world);
    if world.get_resource::<Messages<AppExit>>().is_some_and(|m| !m.is_empty()) {
        leave(world, slot);
        return;
    }

    let in_cab = world.get_resource::<EngineSimState>().is_some_and(|sim| sim.driving_mode);
    let dt = world.get_resource::<Time<Virtual>>().map_or(0.0, Time::delta_secs);
    let now = now(world);
    let mut auto = world.resource_mut::<Autosave>();
    let left_the_cab = std::mem::replace(&mut auto.was_in_cab, in_cab) && !in_cab;
    let Some(slot) = slot else {
        let asked = auto.asked;
        (auto.played_s, auto.due, auto.asked) = (0.0, false, false);
        // Asked for and not to be had: said, or the player would think the game saved.
        if asked {
            say(world, LocKey::SaveFailed);
        }
        return;
    };
    auto.played_s += dt;
    auto.due |= left_the_cab || auto.played_s >= auto.every_s;
    let (asked, due) = (auto.asked, auto.due && now >= auto.not_before);
    if !(asked || due) || world.resource::<SaveWriter>().busy() {
        return;
    }
    // A thing bought and not yet made would be paid for and not saved. Asked for, a save does not
    // wait for the hands: under the menu that asks, they are stopped part way.
    let queued = world.get_resource::<WorkshopSpawnQueue>().is_some_and(|q| !q.entities.is_empty());
    if queued || (!asked && busy_hands(world)) {
        return;
    }
    let save = timed_capture(world);
    match world.resource_mut::<SaveWriter>().start(slot, save) {
        Ok(()) => {
            let mut auto = world.resource_mut::<Autosave>();
            (auto.played_s, auto.due, auto.asked, auto.telling) = (0.0, false, false, asked);
        }
        Err(error) => written(world, Err(error)),
    }
}

/// The game is closing: what is being written is finished, then the game as it is now is written
/// before the program goes.
fn leave(world: &mut World, slot: Option<PathBuf>) {
    let result = match slot {
        Some(slot) => {
            let save = timed_capture(world);
            Some(world.resource_mut::<SaveWriter>().write_now(&slot, save))
        }
        None => world.resource_mut::<SaveWriter>().wait(),
    };
    match result {
        Some(Ok(())) => info!("save: written on leaving"),
        Some(Err(error)) => error!("save: not written on leaving: {error:?}"),
        None => {}
    }
}
