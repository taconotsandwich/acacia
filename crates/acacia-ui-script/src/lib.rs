#![forbid(unsafe_code)]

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
//! records they project: `UIPresentationCommands`, `UIPresentationSnapshot` and
//! `UIActionEvent` are one fact each, and a host registers whichever of the two
//! spellings its language surface reads.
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
mod event;
mod project;
mod proxy;
mod query;
mod rows;
pub use direct::{
    apply_presentation_messages, canvas_owns_element, canvas_owns_listener, execute_presentation_message,
    remove_listeners_of,
};
pub use proxy::{
    UIPresentationForward, UIPresentationForwarder, UIPresentationProxy, UIPresentationProxyBinding, UIProxyError,
};
pub use rows::{UICollectionRow, UICollectionRows};
mod snapshot;
mod systems;
mod tree;
mod value;

pub use action::{UIActionEvent, UIScriptActionCursor};
pub use arena::{UIMessageArena, arena_slice, arena_str};
pub use commands::UIPresentationCommands;
pub use event::UIEvent;
pub use snapshot::{UIDocumentSnapshot, UIPresentationSnapshot, UIScriptCommandResults};
pub use systems::{ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system};

pub mod script;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;
