//! The acacia-audio package's editor. Each module holds one part of the audio
//! editor, and its documents live under `editor-assets/<module>/`, loaded as
//! `package://acacia-audio/<module>/<document>`.
//!
//! The session editor is the host they share: a module mounts a panel with
//! `audio_panel!` and checks a document with `document_check!`, from its own
//! files.

#[cfg(feature = "shell")]
mod curve;
#[cfg(feature = "shell")]
pub mod delivery;
#[cfg(feature = "shell")]
pub mod event;
#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "shell")]
pub mod live;
#[cfg(feature = "shell")]
pub mod media;
#[cfg(feature = "shell")]
pub mod mixer;
#[cfg(feature = "shell")]
pub mod music;
#[cfg(feature = "shell")]
pub mod preview;
#[cfg(feature = "shell")]
pub mod remote;
#[cfg(feature = "shell")]
pub mod spatial;
#[cfg(feature = "shell")]
pub mod sync;
#[cfg(feature = "timeline")]
pub mod timeline;
#[cfg(feature = "shell")]
mod window;
#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub use live::workloads;
#[cfg(all(test, feature = "shell"))]
#[path = "tests/document.rs"]
mod document_tests;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document_templates.rs"]
mod document_template_tests;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document/check.rs"]
mod document_check_tests;
