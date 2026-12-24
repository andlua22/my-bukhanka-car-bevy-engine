//! The saved game. This part knows nothing of the running world: what a save holds (`dto`), the
//! file it is kept in (`io`), how a file is laid over the world as it was born (`merge`) and how
//! two saves are told apart (`diff`). Every field is visited through `walk`.

pub mod diff;
pub mod dto;
pub mod io;
pub mod merge;
mod walk;

pub use diff::diff;
pub use dto::*;
pub use merge::merge;
