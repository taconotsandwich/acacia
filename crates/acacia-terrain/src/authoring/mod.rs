//! Authoring tools for editor-time terrain modification.
//!
//! Spec the design notes section 8 ("Authoring (Editor Tools)").
//! The authoring layer lives entirely on the CPU side of the runtime
//! and is consumed by the editor (Tauri + C#). It is intentionally
//! decoupled from the streaming/render systems so authoring code can
//! be unit-tested without a GPU or asset server.
//!
//! Module layout (one tool per file, mirroring the spec's directory
//! tree at §14):
//!
//! - [`brush`]: [`TerrainBrush`] description (radius, falloff,
//!   strength, shape) plus the distance-to-intensity math the
//!   sculpt/paint/hole tools share.
//! - `sculpt`, `paint`, `hole`, `undo`: land in follow-up commits.

pub mod brush;

pub use brush::{
    brush_intensity, BrushFalloff, BrushShape, TerrainBrush, MAX_CUSTOM_FALLOFF_SAMPLES,
};
