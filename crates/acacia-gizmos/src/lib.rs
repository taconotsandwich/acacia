//! Editor gizmos: translate, rotate, scale handles.

pub mod geometry;
pub mod math;

pub use geometry::build_gizmo_vertices;
pub use math::{
    gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis, project_mouse_onto_plane,
    GizmoAxis, GizmoTool,
};
