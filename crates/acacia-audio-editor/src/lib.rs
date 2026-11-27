//! The acacia-audio package's editor. Each module holds one part of the audio
//! editor, and its documents live under `editor-assets/<module>/`, loaded as
//! `package://acacia-audio/<module>/<document>`.
//!
//! The session editor is the host they share: a module mounts a panel with
//! `audio_panel!` and checks a document with `document_check!`, from its own
//! files.

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document.rs"]
mod document_tests;
#[cfg(feature = "shell")]
mod window;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document/check.rs"]
mod document_check_tests;
