//! The saved game. What a save holds (`dto`), the file it is kept in (`io`), how a file is laid
//! over the world as it was born (`merge`) and how two saves are told apart (`diff`) know nothing
//! of the running world; `capture` reads it, `apply` writes it, `game` says when it is saved and
//! `load` leads a load through its stages. Every field is visited through `walk`.

pub mod apply;
pub mod capture;
pub mod diff;
pub mod dto;
pub mod game;
pub mod io;
pub mod load;
pub mod merge;
mod walk;

pub use capture::capture;
pub use diff::diff;
pub use dto::*;
pub use game::{Autosave, Baseline, SaveNotice, SavePlugin, goes_unsaved};
pub use merge::merge;
