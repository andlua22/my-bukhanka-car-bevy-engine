//! What a crash leaves behind: a log beside the saves with the message and the place (source file
//! and line) of every panic. There is a backtrace too where the build kept its function names; the
//! release build is stripped of them, and the log says so. A death that is no panic (the graphics
//! driver's own, a kill) leaves nothing here. The log is made to be sent to someone: the home
//! directory's path, which has the player's name in it, is written as `~`.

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
    let home = env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        before(info);
        // Nothing here may panic, and a log that cannot be written is let be.
        let _ = append(&dir, &entry(info, &home));
    }));
}

/// One panic as the log has it, cut short where it is out of all measure.
fn entry(info: &PanicHookInfo, home: &str) -> String {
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
    text = without_home(&text, home);
    let mut end = text.len().min(MAX_ENTRY_BYTES - 2);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n\n");
    text
}

/// `text` with `~` wherever it has the path `home`, as it is and as `Debug` quotes it.
fn without_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    for home in [home.replace('\\', "\\\\"), home.to_owned()] {
        let mut parts = out.split(&home);
        let mut done = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            // Not where it is only the start of a longer name.
            let longer = part.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-');
            done.push_str(if longer { &home } else { "~" });
            done.push_str(part);
        }
        out = done;
    }
    out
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

#[cfg(test)]
mod tests {
    use super::without_home;

    #[test]
    fn the_home_path_gives_way_and_nothing_else_does() {
        let text = "at /home/ann/.cargo/x.rs, /home/anna/y, \"/home/ann\" and /home/ann";
        assert_eq!(without_home(text, "/home/ann"), "at ~/.cargo/x.rs, /home/anna/y, \"~\" and ~");
        assert_eq!(without_home(text, "/home/ann/"), without_home(text, "/home/ann"));
        assert_eq!(without_home(r#"C:\Users\Ann\a "C:\\Users\\Ann\\b""#, r"C:\Users\Ann"), r#"~\a "~\\b""#);
        for none in ["", "/"] {
            assert_eq!(without_home(text, none), text);
        }
    }
}
