//! First-class 2D and 3D gizmos, GPU primitive streams, and interactive editor handles.

#![forbid(unsafe_code)]

pub mod codec;
pub mod config;
mod descriptor;
pub mod engine;
pub mod gizmos2d;
pub mod gizmos3d;
pub mod handles;
pub mod math;
pub mod plugin;
mod recorder;
pub mod retained;
pub mod stream;
pub mod style;
mod tessellate;
pub mod transform_gizmo;

pub use codec::{
    GIZMO_STREAM_MAGIC, GIZMO_STREAM_VERSION, GizmoCodecError, GizmoCommandDecoder, GizmoCommandEncoder, GizmoOpcode,
    MAX_COMMAND_ELEMENTS, MAX_STACK_DEPTH,
};
pub use config::{GizmoConfig, GizmoConfigStore, GizmoGroupConfig, GizmoGroupStyleError};
pub use descriptor::register_gizmo_renderer_descriptors;
pub use gizmos2d::{GizmoScope2D, Gizmos2D};
pub use gizmos3d::{GizmoScope3D, Gizmos3D};
pub use handles::{HandleChange, HandleInput, HandleState, Handles2D, Handles3D};
pub use math::{GizmoAxis, gizmo_hit_test, gizmo_screen_scale, gizmo_tool_from_str};
pub use plugin::{ADVANCE_GIZMOS_SET, COLLECT_GIZMOS_SET, GizmosPlugin};
pub use retained::{GizmoRenderer2D, GizmoRenderer3D, RetainedGizmo2D, RetainedGizmo3D};
pub use stream::{
    GizmoBatchTransform, GizmoIconDraw, GizmoMarker, GizmoPrimitiveBatch, GizmoRenderFrame, GizmoSegment,
    GizmoTextLabel, GizmoTriangle, pack_style_flags, unpack_cap, unpack_depth_mode_tag, unpack_is_2d, unpack_join,
    unpack_line_style, unpack_occluded_alpha, with_depth_override, with_is_2d,
};
pub use style::{GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoMarkerShape, GizmoStyle};
pub use transform_gizmo::{
    GizmoCameraView, GizmoSnapSpec, TransformGizmoPalette, TransformGizmoPart, TransformGizmoState,
    draw_transform_gizmo_2d, draw_transform_gizmo_3d, gizmo_basis, grazing_fade, hit_test_transform_gizmo,
    hit_test_transform_gizmo_2d, hit_test_transform_gizmo_2d_with_rect, hit_test_transform_gizmo_with_rect,
    octant_signs, snap_scalar, wrap_angle_pi,
};

pub mod script;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
