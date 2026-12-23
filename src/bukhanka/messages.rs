//! What happened to the van, for whoever has to react at once.

use bevy::prelude::*;

/// A part came off the van.
#[derive(Message, Debug, Clone)]
pub struct PartDetached {
    pub part: Entity,
    pub name: String,
}

/// A part was fitted again.
#[derive(Message, Debug, Clone)]
pub struct PartInstalled {
    pub part: Entity,
    pub name: String,
}
