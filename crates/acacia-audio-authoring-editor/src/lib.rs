#[cfg(feature = "shell")]
mod curve;
#[cfg(feature = "shell")]
pub mod delivery;
#[cfg(feature = "shell")]
pub mod event;
#[cfg(feature = "shell")]
pub mod music;
#[cfg(feature = "shell")]
pub mod sync;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document_templates.rs"]
mod document_template_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}
