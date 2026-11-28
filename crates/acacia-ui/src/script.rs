//! The presentation surface a Rust script reads and writes.
//!
//! A script never holds a mounted document, a DOM node, a style or a layout
//! box. What it holds are three declared things: a queue it writes presentation
//! commands into, a snapshot the frame publishes back, and the semantic actions
//! the frame produced. Two of those are resources and one is an event stream,
//! which is exactly what the script access model can declare, check and
//! schedule -- so a script that touches the UI says so in its declared access
//! and is scheduled against every other script that does.
//!
//! The types here deliberately carry the same names as the canonical wire
//! records they project: `UiPresentationCommands`, `UiPresentationSnapshot` and
//! `UiActionEvent` are one fact each, and a host registers whichever of the two
//! spellings its language surface reads. They are not re-exported at the crate
//! root for that reason: `acacia_ui_api::UiActionEvent` stays the canonical record,
//! and the script-facing one is always spelled `acacia_ui::script::UiActionEvent`.
//!
//! The commands themselves are the closed set the manifest fixes. Nothing here
//! adds a command, widens one, or reaches a facet the presentation surface does
//! not already offer to a direct Rust caller.

mod action;
mod apply;
mod arena;
mod collection;
mod commands;
mod direct;
mod draw;
mod project;
mod proxy;
mod query;
mod rows;
pub use direct::{apply_presentation_messages, execute_presentation_message};
pub use proxy::{
    UiPresentationForward, UiPresentationForwarder, UiPresentationProxy,
    UiPresentationProxyBinding, UiProxyError,
};
pub use rows::{UiCollectionRow, UiCollectionRows};
mod snapshot;
mod systems;
mod tree;
mod value;

pub use action::{UiActionEvent, UiScriptActionCursor};
pub use arena::{UiMessageArena, arena_slice, arena_str};
pub use commands::UiPresentationCommands;
pub use snapshot::{UiDocumentSnapshot, UiPresentationSnapshot, UiScriptCommandResults};
pub use systems::{
    ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system,
};

#[cfg(test)]
#[path = "tests/script/mod.rs"]
pub(crate) mod tests;
