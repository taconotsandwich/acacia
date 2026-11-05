//! Editor gizmos: translate, rotate, scale handles.

pub mod math;

pub use math::{
    GizmoAxis, GizmoTool, gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis,
    project_mouse_onto_plane,
};
