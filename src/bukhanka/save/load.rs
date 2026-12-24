//! Loading a saved game. The file is read and laid over the world as it was born before anything is
//! touched, so that a bad one changes nothing. Then, out of sight: the world is taken apart, what
//! the save brings is made, everything is set at once, and the physics runs for half a second before
//! the game is the player's again. There is no way back to the menu, so from the first of these
//! nothing stops the load: what cannot be done is left out, and the file it was read from is copied.

use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;

use super::super::assets::BukhankaRegistry;
use super::super::i18n::{LocKey, Msg};
use super::super::inventory::HandsState;
use super::super::state::{AppState, PlayState};
use super::super::ui::main_menu::SaveSlot;
use super::apply::{self, Made};
use super::dto::SaveV1;
use super::game::{Baseline, SaveNotice, say, written};
use super::io::{self, ReadError, SaveWriter};
use super::merge::merge;

/// The most frames to wait for what the save brings with it.
const WAIT_FRAMES: u32 = 600;
/// Frames after all of it is there, for what follows a frame later: tyres get their names.
const READY_FRAMES: u32 = 3;
/// Fixed steps the physics takes with the screen still covered.
const SETTLE_TICKS: u32 = 30;
/// The most frames to wait for those steps.
const SETTLE_FRAMES: u32 = 600;

/// Why a saved game was not opened. Nothing in the world or on the disk has been touched.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    /// The world is not all there yet.
    NotReady,
    /// Game files that did not load: a world without their things would be saved over the game.
    Models(Vec<String>),
    Missing,
    Newer(u32),
    Broken(String),
}

impl LoadError {
    pub fn why(&self) -> Msg {
        match self {
            Self::NotReady | Self::Missing => LocKey::LoadMissing.into(),
            Self::Models(files) => LocKey::LoadModules.with(files.join(", ")),
            Self::Newer(_) => LocKey::LoadNewer.into(),
            Self::Broken(_) => LocKey::LoadBroken.into(),
        }
    }
}

impl From<ReadError> for LoadError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Missing => Self::Missing,
            ReadError::Newer(version) => Self::Newer(version),
            ReadError::Broken(why) => Self::Broken(why),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Strip,
    Order,
    Wait,
    Apply,
    Settle,
}

/// The load that is under way.
#[derive(Resource)]
pub struct LoadJob {
    save: SaveV1,
    slot: PathBuf,
    /// The file the save was read from.
    from: PathBuf,
    backup: bool,
    stage: Stage,
    frames: u32,
    ready: u32,
    ticks: u32,
    made: Made,
    warnings: Vec<String>,
    began: Instant,
}

/// Reads the slot and, if it is a save, starts putting it into the world.
pub fn begin(world: &mut World) -> Result<(), LoadError> {
    if world.contains_resource::<LoadJob>() {
        return Ok(());
    }
    let failed: Vec<String> = world
        .get_resource::<BukhankaRegistry>()
        .map(|r| r.failed_files.iter().map(ToString::to_string).collect())
        .unwrap_or_default();
    if !failed.is_empty() {
        return Err(LoadError::Models(failed));
    }
    let baseline = world.get_resource::<Baseline>().ok_or(LoadError::NotReady)?.0.clone();
    let slot = world.resource::<SaveSlot>().0.clone().ok_or(LoadError::Missing)?;
    // What is still being written is finished before its file is read.
    if let Some(result) = world.resource_mut::<SaveWriter>().wait() {
        written(world, result);
    }
    let loaded = io::read(&slot)?;
    let (save, warnings) = merge(&baseline, loaded.save);
    info!("load: {} read, {} warnings", loaded.from.display(), warnings.len());
    // From here on the world is nobody's game until the load is done.
    world.resource_mut::<SaveWriter>().disarm();
    world.resource_mut::<SaveNotice>().0 = None;
    world.insert_resource(LoadJob {
        save,
        slot,
        from: loaded.from,
        backup: loaded.backup,
        stage: Stage::Strip,
        frames: 0,
        ready: 0,
        ticks: 0,
        made: Made::default(),
        warnings,
        began: Instant::now(),
    });
    if world.get_resource::<State<AppState>>().is_none_or(|s| *s.get() != AppState::InGame) {
        world.resource_mut::<NextState<AppState>>().set(AppState::InGame);
    }
    world.resource_mut::<NextState<PlayState>>().set(PlayState::Loading);
    Ok(())
}

/// What Continue and Load do: a save that cannot be opened is said where the button is.
pub fn ask(world: &mut World) {
    if let Err(error) = begin(world) {
        warn!("load: {error:?}");
        world.resource_mut::<SaveNotice>().0 = Some((error.why(), true));
    }
}

pub struct LoadPlugin;

impl Plugin for LoadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, step.run_if(in_state(PlayState::Loading)))
            .add_systems(FixedLast, count_ticks);
    }
}

fn count_ticks(job: Option<ResMut<LoadJob>>) {
    if let Some(mut job) = job
        && job.stage == Stage::Settle
    {
        job.ticks += 1;
    }
}

/// One stage a frame at the most: what one asks of the world is there for the next.
fn step(world: &mut World) {
    let Some(mut job) = world.remove_resource::<LoadJob>() else {
        world.resource_mut::<NextState<PlayState>>().set(PlayState::Running);
        return;
    };
    job.frames += 1;
    match job.stage {
        Stage::Strip => {
            job.warnings.extend(apply::strip(world));
            job.stage = Stage::Order;
        }
        Stage::Order => {
            let (made, warnings) = apply::order(world, &job.save);
            job.made = made;
            job.warnings.extend(warnings);
            (job.stage, job.frames) = (Stage::Wait, 0);
        }
        Stage::Wait => {
            job.ready = if apply::ready(world, &job.made) { job.ready + 1 } else { 0 };
            if job.ready >= READY_FRAMES || job.frames >= WAIT_FRAMES {
                job.stage = Stage::Apply;
            }
        }
        Stage::Apply => {
            job.warnings.extend(apply::apply(world, &job.save, &job.made));
            world.resource_mut::<Time<Virtual>>().unpause();
            (job.stage, job.frames) = (Stage::Settle, 0);
        }
        Stage::Settle => {
            if job.ticks >= SETTLE_TICKS || job.frames >= SETTLE_FRAMES {
                finish(world, job);
                return;
            }
        }
    }
    world.insert_resource(job);
}

/// The world is the saved game: it is written from here on, and the player has it.
fn finish(world: &mut World, job: LoadJob) {
    for warning in &job.warnings {
        warn!("load: {warning}");
    }
    let mut told = job.backup.then_some(LocKey::LoadFromBackup);
    let mut keep = true;
    if !job.warnings.is_empty() {
        // Before the next saves leave out for good what could not be restored.
        match io::keep_partial(&job.from, &job.slot) {
            Ok(copy) => {
                info!("load: not all of it: the file is kept as {}", copy.display());
                told = Some(LocKey::LoadPartial);
            }
            Err(error) => {
                error!("load: not all of it, and no copy could be made: {error}");
                told = Some(LocKey::LoadNotKept);
                keep = false;
            }
        }
    }
    if let Some(mut hands) = world.get_resource_mut::<HandsState>() {
        hands.pending_sfx.clear();
        hands.toast_timer = 0.0;
    }
    if keep && !world.resource_mut::<SaveWriter>().arm(Some(&job.slot)) {
        warn!("load: another copy of the game has the slot: this one is not saved");
        told = Some(LocKey::SaveElsewhere);
    }
    if let Some(told) = told {
        say(world, told);
    }
    info!("load: done in {:.2} s", job.began.elapsed().as_secs_f64());
    world.resource_mut::<NextState<PlayState>>().set(PlayState::Running);
}
