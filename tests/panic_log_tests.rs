//! The log a panic leaves. The hook is the whole process's, so there is one test and no other in
//! this binary.

use std::backtrace::Backtrace;
use std::fs;
use std::panic;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use my_golf_4_car::bukhanka::panic_log::{FILE_NAME, MAX_BYTES, MAX_ENTRY_BYTES, NO_NAMES, OLD_NAME, install};

/// Stands for the hook that was there: it only counts.
static SAID: AtomicUsize = AtomicUsize::new(0);

/// The line of the panic, for the log to name.
const BOLT_LINE: u32 = line!() + 4;

#[inline(never)]
fn drop_the_bolt() {
    panic!("a bolt of {} mm", 17)
}

/// Whether this build knows its functions' names: the release one is stripped of them.
#[inline(never)]
fn names_are_known() -> bool {
    Backtrace::force_capture().to_string().contains("names_are_known")
}

#[test]
fn a_panic_is_logged_as_well_as_said_and_the_log_stays_small() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("panic-log");
    let _ = fs::remove_dir_all(&root);
    let dir = root.join("data");
    let (log, old) = (dir.join(FILE_NAME), dir.join(OLD_NAME));
    panic::set_hook(Box::new(|_| {
        SAID.fetch_add(1, Ordering::SeqCst);
    }));
    install(Some(dir.clone()));
    let made_early = dir.exists();

    let caught = panic::catch_unwind(drop_the_bolt).is_err();
    let first = fs::read_to_string(&log).unwrap_or_default();

    let named = std::thread::Builder::new().name("worker".into()).spawn(|| panic!("on another thread"));
    let joined = named.expect("a thread").join().is_err();
    let second = fs::read_to_string(&log).unwrap_or_default();

    // A path under the home directory is not to carry the player's name into the log.
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).expect("a home directory");
    let inside = PathBuf::from(&home).join("yard.ron").display().to_string();
    let _ = panic::catch_unwind(|| panic!("cannot open {inside}"));
    let third = fs::read_to_string(&log).unwrap_or_default();

    // A message out of all measure, many times over: two logs, neither past its size.
    let mut entries = Vec::new();
    for _ in 0..12 {
        let before = fs::metadata(&log).map_or(0, |m| m.len());
        let _ = panic::catch_unwind(|| panic!("{}", "ї".repeat(MAX_ENTRY_BYTES)));
        let after = fs::metadata(&log).map_or(0, |m| m.len());
        entries.push(if after > before { after - before } else { after });
    }
    let sizes = [&log, &old].map(|path| fs::metadata(path).map_or(0, |m| m.len()));
    let readable = fs::read_to_string(&log).is_ok() && fs::read_to_string(&old).is_ok();

    // A log that cannot be set aside is begun again instead.
    let _ = fs::remove_file(&old);
    fs::create_dir_all(old.join("in the way")).unwrap();
    for _ in 0..8 {
        let _ = panic::catch_unwind(|| panic!("{}", "x".repeat(MAX_ENTRY_BYTES)));
    }
    let stuck = fs::metadata(&log).map_or(0, |m| m.len());

    // Nowhere to write: the panic goes on as any other.
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, "a file where the folder was").unwrap();
    let survived = panic::catch_unwind(|| panic!("nowhere to put this")).is_err();

    // The usual hook again, so that what fails below says why.
    drop(panic::take_hook());

    assert!(!made_early, "nothing is made before there is something to write");
    assert!(caught && joined && survived);
    assert_eq!(SAID.load(Ordering::SeqCst), 3 + 12 + 8 + 1, "the hook before is still called");
    for part in ["a bolt of 17 mm", &format!("panic_log_tests.rs:{BOLT_LINE}:"), "unix time", env!("CARGO_PKG_VERSION")] {
        assert!(first.contains(part), "no {part:?} in:\n{first}");
    }
    // The backtrace names what was running; with no names to give, it says that and nothing more.
    if names_are_known() {
        assert!(first.contains("drop_the_bolt") && !first.contains(NO_NAMES), "{first}");
    } else {
        assert!(first.contains(NO_NAMES) && !first.contains("<unknown>"), "{first}");
    }
    assert!(second.starts_with(&first) && second.contains("thread worker") && second.contains("on another thread"));
    let under_home = PathBuf::from("~").join("yard.ron").display().to_string();
    assert!(third.contains(&format!("cannot open {under_home}")) && !third.contains(&home), "{third}");
    assert!(entries.iter().all(|&n| n > 0 && n <= MAX_ENTRY_BYTES as u64), "{entries:?}");
    assert!(sizes.iter().all(|&n| n > 0 && n <= MAX_BYTES), "{sizes:?}");
    assert!(readable, "cut between characters");
    assert!(stuck > 0 && stuck <= MAX_BYTES, "{stuck}");
    assert_eq!(fs::read_to_string(&dir).unwrap(), "a file where the folder was");
}
