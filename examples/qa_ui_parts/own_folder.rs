//! The probes that go through the game's own path delete what is in the slot there. Only a folder
//! that a probe has to itself will do: never the player's, whatever `XDG_DATA_HOME` is set to.

use std::path::{Path, PathBuf};

/// Says a folder of the game's is a probe's.
const MARKER: &str = "qa_probe.marker";

/// `slot`, the game's own, once its folder is known to be a probe's: it lies under an absolute
/// `XDG_DATA_HOME`, it is not where the game keeps the player's files without one, and it was empty
/// when a probe first came to it. Panics otherwise, before anything is touched.
pub fn claim(slot: Option<&Path>) -> PathBuf {
    let xdg = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap_or_default());
    // A relative or empty one is ignored by the game, and the player's own file would be next.
    let slot = slot.filter(|p| xdg.is_absolute() && p.starts_with(&xdg));
    let slot = slot.expect("set XDG_DATA_HOME to an absolute folder of the probe's own");
    let dir = slot.parent().expect("a slot lies in a folder");
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
    if let Some(home) = std::env::var_os("HOME") {
        let share = PathBuf::from(home).join(".local/share");
        assert!(
            real(&xdg) != real(&share) && real(dir) != real(&share.join("bukhanka")),
            "{} is the player's own: give the probe another XDG_DATA_HOME",
            dir.display()
        );
    }
    let marker = dir.join(MARKER);
    if !marker.exists() {
        let empty = std::fs::read_dir(dir).map_or(true, |mut entries| entries.next().is_none());
        assert!(empty, "{} holds files that no probe marked as its own: give it an empty folder", dir.display());
        std::fs::create_dir_all(dir).expect("the probe's folder");
        std::fs::write(&marker, "").expect("the probe's marker");
    }
    slot.to_owned()
}
