//! The acacia-timeline package's editor. It reads and writes timeline
//! documents, edits their tracks, clips, keys and markers from the Timeline
//! panel, and previews a timeline in the scene, registering each with the
//! editor rather than the editor knowing timelines.

#![forbid(unsafe_code)]

pub mod project;
pub mod session;
// The Timeline panel in the editor shell.
#[cfg(feature = "shell")]
mod shell;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}
