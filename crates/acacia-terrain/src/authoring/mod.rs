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
//! - [`brush_gizmo`]: [`BrushGizmo`] editor preview — a projected ring
//!   of line segments showing the brush footprint draped over the
//!   terrain surface. Spec §8 "Editor Inspector" gizmo.
//! - [`sculpt`]: the [`TerrainTool`] trait and the four height-modifying
//!   tools (Raise, Lower, Smooth, Flatten).
//! - [`paint`]: the splatmap paint tool that targets a single material
//!   layer and proportionally redistributes weight in the same RGBA
//!   splatmap byte.
//! - [`hole`]: hole-punch tool that toggles [`crate::hole_mask::HoleMask`]
//!   bits inside the brush footprint.
//! - [`undo`]: [`TerrainEditSnapshot`] + bounded [`UndoStack`] backing
//!   the editor's Undo/Redo commands, plus the crop/paste helpers
//!   the tools and the undo stack share.

pub mod brush;
pub mod brush_gizmo;
pub mod hole;
pub mod paint;
pub mod persistence;
pub mod sculpt;
pub mod undo;

pub use brush::{
    brush_intensity, BrushFalloff, BrushShape, TerrainBrush, MAX_CUSTOM_FALLOFF_SAMPLES,
};
pub use brush_gizmo::{BrushGizmo, GizmoSink, RING_SEGMENTS};
pub use hole::{HoleAction, HoleTool};
pub use paint::{PaintAccumulator, PaintTool, CHANNELS_PER_SPLATMAP, LAYERS_PER_SPLATMAP};
pub use persistence::{persist_path, persist_tile_edits_system};
pub use sculpt::{
    brush_texel_rect, write_heights_region, FlattenTool, LowerTool, NoiseTool, RaiseTool,
    SmoothTool, StampError, StampMode, StampPattern, StampTool, TerrainTool,
};
pub use undo::{
    crop_heightmap, crop_hole_mask, crop_splatmap, paste_heightmap, paste_hole_mask,
    paste_splatmap, SnapshotError, SplatmapSnapshot, TerrainEditSnapshot, UndoStack,
    DEFAULT_UNDO_CAPACITY,
};
