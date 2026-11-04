//! What the windows over the live link show. Each view is a model of plain
//! functions over what the link hears, which its tests drive against a real
//! game, and a thin window that writes the model's text to a document.

pub mod analysis;
mod present;
pub mod profiler;
mod source;

pub use present::{Refresh, Shown, VIEW_REFRESH};
pub use source::{LiveSource, mix_edit, status_line};

#[cfg(test)]
#[path = "../../tests/live/views/testing.rs"]
mod testing;
