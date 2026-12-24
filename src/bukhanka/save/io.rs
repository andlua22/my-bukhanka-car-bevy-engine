//! The save file and what keeps a good one from being lost. It is written under another name and
//! moved into place, the one before it is kept as `.bak`, a file this game cannot read is moved
//! aside under a name that says why, never deleted or written over, and only one run of the game
//! writes a slot.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, TaskPool, block_on, poll_once};
use serde::Deserialize;

use super::dto::{SaveV1, VERSION};

/// Seconds since 1970, for `SaveV1::saved_at`.
pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Why a text is not a save of this game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    /// Written by a later version of the game.
    Newer(u32),
    /// Damaged, or not a save at all.
    Broken(String),
}

/// The version alone first: a later game's file may have any shape, and is not a broken one.
pub fn parse(text: &str) -> Result<SaveV1, Unreadable> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(default)]
        version: u32,
    }
    let broken = |error: ron::error::SpannedError| Unreadable::Broken(error.to_string());
    match ron::from_str::<Header>(text).map_err(broken)?.version {
        VERSION => ron::from_str(text).map_err(broken),
        newer if newer > VERSION => Err(Unreadable::Newer(newer)),
        other => Err(Unreadable::Broken(format!("version {other}"))),
    }
}

pub fn to_ron(save: &SaveV1) -> String {
    // Plain numbers, names and switches: there is nothing here that cannot be written.
    ron::ser::to_string_pretty(save, ron::ser::PrettyConfig::default()).expect("a save as RON")
}

/// Whether the RON text holds a `NaN` or an `inf`, outside its strings.
fn has_bad_number(text: &str) -> bool {
    let mut chars = text.chars();
    let mut word = String::new();
    while let Some(c) = chars.next() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if word == "NaN" || word == "inf" {
            return true;
        }
        word.clear();
        if c == '"' {
            while let Some(c) = chars.next() {
                match c {
                    '\\' => _ = chars.next(),
                    '"' => break,
                    _ => {}
                }
            }
        }
    }
    word == "NaN" || word == "inf"
}

/// The name of a file beside the slot: the slot's own name and then `suffix`.
fn beside(slot: &Path, suffix: &str) -> PathBuf {
    let mut name = slot.file_name().unwrap_or_default().to_owned();
    name.push(suffix);
    slot.with_file_name(name)
}

fn there(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// What one file holds; `None` if there is no file.
fn load(path: &Path) -> Option<Result<SaveV1, Unreadable>> {
    match fs::read_to_string(path) {
        Ok(text) => Some(parse(&text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => Some(Err(Unreadable::Broken(error.to_string()))),
    }
}

/// Whether there is anything to continue from.
pub fn exists(slot: &Path) -> bool {
    slot.is_file() || beside(slot, ".bak").is_file()
}

/// A save that was read, and the file it came from.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub save: SaveV1,
    pub from: PathBuf,
    /// The slot itself was damaged or missing: this is the one before.
    pub backup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    Missing,
    Newer(u32),
    Broken(String),
}

impl From<Unreadable> for ReadError {
    fn from(unreadable: Unreadable) -> Self {
        match unreadable {
            Unreadable::Newer(version) => Self::Newer(version),
            Unreadable::Broken(why) => Self::Broken(why),
        }
    }
}

/// The slot, else its `.bak`. A newer slot is not passed over for an older one. Changes no file.
pub fn read(slot: &Path) -> Result<Loaded, ReadError> {
    let why = match load(slot) {
        Some(Ok(save)) => return Ok(Loaded { save, from: slot.to_owned(), backup: false }),
        Some(Err(newer @ Unreadable::Newer(_))) => return Err(newer.into()),
        Some(Err(Unreadable::Broken(why))) => Some(why),
        None => None,
    };
    let bak = beside(slot, ".bak");
    match load(&bak) {
        Some(Ok(save)) => Ok(Loaded { save, from: bak, backup: true }),
        Some(Err(error)) => Err(error.into()),
        None => Err(why.map_or(ReadError::Missing, ReadError::Broken)),
    }
}

/// A name beside the slot that no file has yet.
fn unused(slot: &Path, what: &str) -> io::Result<PathBuf> {
    let stamp = unix_now();
    let mut path = beside(slot, &format!(".{what}-{stamp}"));
    let mut again = 1;
    while there(&path)? {
        path = beside(slot, &format!(".{what}-{stamp}-{again}"));
        again += 1;
    }
    Ok(path)
}

/// Moves a file that is not a save of this version out of the way. Returns whether it was one.
fn set_aside_unless_ours(path: &Path, slot: &Path) -> io::Result<bool> {
    let what = match load(path) {
        None => return Ok(false),
        Some(Ok(_)) => return Ok(true),
        Some(Err(Unreadable::Newer(version))) => format!("v{version}"),
        Some(Err(Unreadable::Broken(_))) => "broken".to_owned(),
    };
    let aside = unused(slot, &what)?;
    fs::rename(path, &aside)?;
    warn!("save: {} moved to {}", path.display(), aside.display());
    Ok(false)
}

/// Puts `text` in the slot. The old file is touched only once the new one is safely on the disk.
fn write(slot: &Path, text: &str) -> io::Result<()> {
    let dir = slot.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let part = beside(slot, ".tmp");
    let mut file = fs::File::create(&part)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    if there(slot)? && set_aside_unless_ours(slot, slot)? {
        let bak = beside(slot, ".bak");
        // What is about to be written over must be nothing but an older save of ours.
        set_aside_unless_ours(&bak, slot)?;
        fs::rename(slot, bak)?;
    }
    fs::rename(part, slot)?;
    // So that the renames survive a power cut. Not every system can open a folder.
    if let Ok(dir) = fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn copy_aside(from: &Path, slot: &Path, what: &str) -> io::Result<PathBuf> {
    let bytes = fs::read(from)?;
    let to = unused(slot, what)?;
    let mut file = fs::File::create_new(&to)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(to)
}

/// Before a new game over a saved one: copies the slot to `.old-<unix>`, which nothing writes over.
/// A slot that is damaged or missing leaves the `.bak` as the only save, so that is copied too.
/// Returns the copies. On an error the new game is not to start.
pub fn keep_old(slot: &Path) -> io::Result<Vec<PathBuf>> {
    let mut copies = Vec::new();
    for path in [slot.to_owned(), beside(slot, ".bak")] {
        if !there(&path)? {
            continue;
        }
        copies.push(copy_aside(&path, slot, "old")?);
        if matches!(load(&path), Some(Ok(_))) {
            break;
        }
    }
    Ok(copies)
}

/// After a load that dropped or changed something: copies the file it read to `.partial-<unix>`,
/// before the next saves leave that out for good.
pub fn keep_partial(from: &Path, slot: &Path) -> io::Result<PathBuf> {
    copy_aside(from, slot, "partial")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// No game is in progress, so what is in the world is nobody's game.
    Unarmed,
    /// The write before has not been collected yet.
    Busy,
    /// The save holds a `NaN` or an `inf`.
    NotFinite,
    Io(String),
}

fn write_save(slot: &Path, mut save: SaveV1) -> Result<(), WriteError> {
    // A save without it would be read back as broken.
    save.version = VERSION;
    let text = to_ron(&save);
    if has_bad_number(&text) {
        return Err(WriteError::NotFinite);
    }
    write(slot, &text).map_err(|error| WriteError::Io(error.to_string()))
}

/// The slot is another run's.
struct Taken;

/// Locks the file beside the slot, for as long as it is open. `None`: this folder takes no lock,
/// and what else is wrong with it the write will say.
fn lock(slot: &Path) -> Result<Option<fs::File>, Taken> {
    let path = beside(slot, ".lock");
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let Ok(file) = fs::File::options().create(true).append(true).open(&path) else { return Ok(None) };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Err(Taken),
        Err(fs::TryLockError::Error(error)) => {
            warn!("save: {} cannot be locked: {error}", path.display());
            Ok(None)
        }
    }
}

/// The only way to the slot's writer, so that there are never two. Writes nothing until armed: at
/// start, in the menu and during a load the world is not the player's game.
#[derive(Resource, Default)]
pub struct SaveWriter {
    armed: bool,
    task: Option<Task<Result<(), WriteError>>>,
    /// The lock of the slot taken, kept until the program ends.
    held: Option<(PathBuf, fs::File)>,
}

impl SaveWriter {
    /// A new game has started, or a load has finished. The slot is this run's from here until it
    /// ends, so that two copies of the game do not write over one another's progress. `false`:
    /// another copy has it, and this one stays unarmed.
    pub fn arm(&mut self, slot: Option<&Path>) -> bool {
        if let Some(slot) = slot
            && self.held.as_ref().is_none_or(|(held, _)| held != slot)
        {
            let Ok(file) = lock(slot) else { return false };
            self.held = file.map(|file| (slot.to_owned(), file));
        }
        self.armed = true;
        true
    }

    /// A load is starting. A write already begun goes on.
    pub fn disarm(&mut self) {
        self.armed = false;
    }

    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Whether a write is running or its result is waiting for `poll`.
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    /// Serialises and writes on the IO pool.
    pub fn start(&mut self, slot: PathBuf, save: SaveV1) -> Result<(), WriteError> {
        if !self.armed {
            return Err(WriteError::Unarmed);
        }
        if self.busy() {
            return Err(WriteError::Busy);
        }
        let pool = IoTaskPool::get_or_init(TaskPool::default);
        self.task = Some(pool.spawn(async move { write_save(&slot, save) }));
        Ok(())
    }

    /// The result of the write `start` began, once, when it is done.
    pub fn poll(&mut self) -> Option<Result<(), WriteError>> {
        let done = block_on(poll_once(self.task.as_mut()?))?;
        self.task = None;
        Some(done)
    }

    /// Waits for the write in progress, if any: before reading the slot, and before leaving.
    pub fn wait(&mut self) -> Option<Result<(), WriteError>> {
        self.task.take().map(block_on)
    }

    /// Writes before returning, after the write in progress: for when the game is closing.
    pub fn write_now(&mut self, slot: &Path, save: SaveV1) -> Result<(), WriteError> {
        if let Some(Err(error)) = self.wait() {
            warn!("save: the write before failed: {error:?}");
        }
        if !self.armed {
            return Err(WriteError::Unarmed);
        }
        write_save(slot, save)
    }
}
