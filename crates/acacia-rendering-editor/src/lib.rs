//! Rendering support linked into the editor and its Play host.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod gpu;
#[cfg(feature = "runtime")]
mod graphics;
#[cfg(feature = "runtime")]
mod offscreen_render;
#[cfg(feature = "runtime")]
mod present;
#[cfg(feature = "runtime")]
mod render_preview;

#[cfg(feature = "project-tests")]
mod editor_capture;

#[cfg(all(test, feature = "runtime"))]
mod tests;
