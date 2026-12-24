//! What a crash leaves behind: a log beside the saves with the message and the place (source file
//! and line) of every panic. There is a backtrace too where the build kept its function names; the
//! release build is stripped of them, and the log says so. A death that is no panic (the graphics
//! driver's own, a kill) leaves nothing here.

use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::{self, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, thread};

use super::settings::data_dir;

pub const FILE_NAME: &str = "panic.log";
/// The log before this one.
pub const OLD_NAME: &str = "panic.log.old";
/// A log that would pass this is set aside, over the one set aside before, and begun again.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The most one panic may add: a message can quote a whole structure.
pub const MAX_ENTRY_BYTES: usize = 64 * 1024;
/// What stands for a backtrace that could name nothing.
pub const NO_NAMES: &str = "no backtrace: this build has no function names";

/// The folder the saves are in, which is where the log goes.
pub fn usual_dir() -> Option<PathBuf> {
    let var = |name| env::var_os(name);
    data_dir(var("XDG_DATA_HOME"), var("HOME"), var("APPDATA"))
}

/// From here on every panic is written into `dir` as well as said as it was before. Nothing is made
/// there until there is something to write.
pub fn install(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        before(info);
        // Nothing here may panic, and a log that cannot be written is let be.
        let _ = append(&dir, &entry(info));
    }));
}

/// One panic as the log has it, cut short where it is out of all measure.
fn entry(info: &PanicHookInfo) -> String {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let thread = thread::current();
    // This hook is a frame of every backtrace: where any name is known, its own is.
    let trace = Backtrace::force_capture().to_string();
    let trace = if trace.contains("panic_log::") { trace.as_str() } else { NO_NAMES };
    let mut text = format!(
        "---- unix time {at}, version {}, {} {}, thread {}\n{info}\n{trace}",
        env!("CARGO_PKG_VERSION"),
        env::consts::OS,
        env::consts::ARCH,
        thread.name().unwrap_or("without a name"),
    );
    let mut end = text.len().min(MAX_ENTRY_BYTES - 2);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n\n");
    text
}

fn append(dir: &Path, text: &str) -> io::Result<()> {
    // Threads can panic together: one at a time looks at the size and moves the file.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(dir)?;
    let path = dir.join(FILE_NAME);
    let full = fs::metadata(&path).is_ok_and(|m| m.len() + text.len() as u64 > MAX_BYTES);
    // A full log that cannot be set aside is begun again where it lies: it must not grow.
    let over = full && fs::rename(&path, dir.join(OLD_NAME)).is_err();
    let mut file = OpenOptions::new().create(true).write(true).append(!over).truncate(over).open(path)?;
    file.write_all(text.as_bytes())
}
