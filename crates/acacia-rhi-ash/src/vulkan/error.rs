use acacia_rhi::{BackendId, RhiError, SurfaceIssue};
use ash::vk;

use crate::AshShaderError;

pub(super) fn resource_error(operation: &'static str, error: vk::Result) -> RhiError {
    match error {
        vk::Result::ERROR_OUT_OF_HOST_MEMORY
        | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
        | vk::Result::ERROR_TOO_MANY_OBJECTS
        | vk::Result::ERROR_OUT_OF_POOL_MEMORY
        | vk::Result::ERROR_FRAGMENTED_POOL => RhiError::ResourceExhausted {
            reason: format!("{operation}: {error}"),
        },
        _ => backend_error(operation, error),
    }
}

pub(super) fn shader_error(operation: &'static str, error: vk::Result) -> RhiError {
    if error == vk::Result::ERROR_INVALID_SHADER_NV {
        AshShaderError::DriverRejected {
            operation,
            result: error,
        }
        .into_rhi()
    } else {
        backend_error(operation, error)
    }
}

pub(super) fn backend_error(operation: &'static str, error: vk::Result) -> RhiError {
    match error {
        vk::Result::ERROR_OUT_OF_HOST_MEMORY
        | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
        | vk::Result::ERROR_TOO_MANY_OBJECTS => RhiError::ResourceExhausted {
            reason: format!("{operation}: {error}"),
        },
        vk::Result::ERROR_DEVICE_LOST => RhiError::DeviceLost {
            reason: format!("{operation}: {error}"),
        },
        _ => RhiError::Backend {
            backend: BackendId::VULKAN,
            code: format!("{error:?}"),
            message: format!("{operation}: {error}"),
        },
    }
}

pub(super) fn surface_error(operation: &'static str, error: vk::Result) -> RhiError {
    match error {
        vk::Result::ERROR_OUT_OF_DATE_KHR => RhiError::Surface(SurfaceIssue::Outdated),
        vk::Result::ERROR_SURFACE_LOST_KHR => RhiError::Surface(SurfaceIssue::Lost),
        vk::Result::TIMEOUT | vk::Result::NOT_READY => RhiError::Surface(SurfaceIssue::Timeout),
        vk::Result::ERROR_OUT_OF_HOST_MEMORY | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY => {
            RhiError::Surface(SurfaceIssue::OutOfMemory)
        }
        _ => backend_error(operation, error),
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/error/mod.rs"]
mod tests;
