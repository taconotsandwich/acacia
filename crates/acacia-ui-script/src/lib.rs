#![forbid(unsafe_code)]

//! The presentation surface a Rust script reads and writes.
//!
//! A script never holds a mounted document, a DOM node, a style or a layout
//! box. It writes presentation commands into [`UIPresentationCommands`], reads
//! committed state from [`UIPresentationSnapshot`], and receives DOM UI events
//! through [`UIEvent`] listeners.
//!
//! The commands themselves are the closed set the manifest fixes. Nothing here
//! adds a command, widens one, or reaches a facet the presentation surface does
//! not already offer to a direct Rust caller.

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
pub use acacia_ui_api::{
    CommandEvent, DragEvent, FocusEvent, InputEvent, KeyboardEvent, PointerEvent, ToggleEvent, UIDispatchPhase,
    UIEvent, WheelEvent,
};
pub use direct::{
    add_canvas_event_listener, apply_presentation_messages, canvas_owns_element, canvas_owns_listener,
    execute_presentation_message, remove_canvas_event_listener, remove_listeners_of,
};
pub use proxy::{
    ForwardedUIEvent, UIPresentationForward, UIPresentationForwarder, UIPresentationProxy, UIPresentationProxyBinding,
    UIProxyError,
};
pub use rows::{UICollectionRow, UICollectionRows};
mod snapshot;
mod systems;
mod tree;
mod value;

pub use arena::{UIMessageArena, arena_slice, arena_str};
pub use commands::UIPresentationCommands;
pub use snapshot::{UIDocumentSnapshot, UIPresentationSnapshot, UIScriptCommandResults};
pub use systems::{ui_script_command_system, ui_script_snapshot_system};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;
