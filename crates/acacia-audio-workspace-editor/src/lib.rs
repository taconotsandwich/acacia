//! The audio workspace hub and composition checks for the package's editors.

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document.rs"]
mod document_tests;
#[cfg(feature = "shell")]
mod window;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document/check.rs"]
mod document_check_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}
