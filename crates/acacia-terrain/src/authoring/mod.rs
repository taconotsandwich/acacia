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
//! - [`sculpt`]: the [`TerrainTool`] trait and the four height-modifying
//!   tools (Raise, Lower, Smooth, Flatten).
//! - [`paint`]: the splatmap paint tool that targets a single material
//!   layer and proportionally redistributes weight in the same RGBA
//!   splatmap byte.
//! - [`hole`]: hole-punch tool that toggles [`crate::hole_mask::HoleMask`]
//!   bits inside the brush footprint.
//! - `undo`: lands in the follow-up commit.

pub mod brush;
pub mod hole;
pub mod paint;
pub mod sculpt;

pub use brush::{
    brush_intensity, BrushFalloff, BrushShape, TerrainBrush, MAX_CUSTOM_FALLOFF_SAMPLES,
};
pub use hole::{HoleAction, HoleTool};
pub use paint::{PaintTool, CHANNELS_PER_SPLATMAP, LAYERS_PER_SPLATMAP};
pub use sculpt::{brush_texel_rect, FlattenTool, LowerTool, RaiseTool, SmoothTool, TerrainTool};
