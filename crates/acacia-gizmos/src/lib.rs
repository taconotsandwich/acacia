//! Editor gizmos: translate, rotate, scale handles.

#![forbid(unsafe_code)]

pub mod math;

pub use math::{
    GizmoAxis, gizmo_hit_test, gizmo_screen_scale, gizmo_tool_from_str, project_mouse_onto_axis,
    project_mouse_onto_plane,
};
