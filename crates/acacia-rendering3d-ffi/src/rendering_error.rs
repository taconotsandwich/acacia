//! The errors of the 3D renderers as the codes that
//! [`acacia_rendering_last_error`](acacia_rendering_ffi::acacia_rendering_last_error)
//! answers, and the status of the call each refuses.

use acacia_line::LineRendererError;
use acacia_line::engine::line_renderer_error_code;
use acacia_render3d::engine::{billboard_renderer_error_code, material_override_error_code, runtime_mesh_error_code};
use acacia_render3d::{BillboardRendererError, Camera3DError, MaterialOverrideError, RuntimeMeshError};
use acacia_rendering_ffi::rendering_error::keep_code;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

/// Keep the code of `error`, whose text a checked write records itself.
pub(crate) fn line_refused(error: &LineRendererError) -> StatusCode {
    keep_code(line_renderer_error_code(*error));
    StatusCode::InvalidArgument
}

/// Keep the code and the text of `error`.
pub(crate) fn refuse_camera(error: Camera3DError) -> StatusCode {
    keep_code(error as u8);
    set_last_error(&error.to_string());
    match error {
        Camera3DError::EntityDead => StatusCode::EntityDead,
        Camera3DError::MissingCamera => StatusCode::ComponentNotFound,
        Camera3DError::SingularViewProjection
        | Camera3DError::DegenerateProjection
        | Camera3DError::DegenerateRay
        | Camera3DError::RayParallelToCameraPlane
        | Camera3DError::MissingOverlayStack => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}

/// Keep the code and the text of `error`.
pub(crate) fn refuse_billboard(error: BillboardRendererError) -> StatusCode {
    keep_code(billboard_renderer_error_code(error));
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

/// Keep the code and the text of `error`.
pub(crate) fn refuse_mesh(error: RuntimeMeshError) -> StatusCode {
    keep_code(runtime_mesh_error_code(error));
    set_last_error(&error.to_string());
    match error {
        RuntimeMeshError::MissingResource(_) => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}

/// Keep the code and the text of `error`.
pub(crate) fn refuse_override(error: MaterialOverrideError) -> StatusCode {
    keep_code(material_override_error_code(error));
    set_last_error(&error.to_string());
    match error {
        MaterialOverrideError::MissingRenderer => StatusCode::ComponentNotFound,
        MaterialOverrideError::MissingMaterialLayouts => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}
