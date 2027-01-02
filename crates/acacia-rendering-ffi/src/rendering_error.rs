//! The typed reason the last rendering call of this thread was refused, which
//! C# reads to throw the exception of that call's error type.

use core::cell::Cell;
use core::fmt::Display;

use acacia_gpu::engine::{runtime_render_texture_error_code, runtime_texture_error_code};
use acacia_gpu::{RuntimeRenderTextureError, RuntimeTextureError};
use acacia_render::engine::{color_vision_error_code, graphics_error_code, text_renderer_error_code};
use acacia_render::{ColorVisionError, GraphicsError, TextRendererError};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

/// The code that stands for no error.
pub const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static REFUSED: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// An error enum with a C# twin of the same numbers.
pub(crate) trait RenderingError: Display + Copy {
    /// The place of the error in its C# enum.
    fn code(self) -> u8;

    /// The status a call refused with the error returns.
    fn status(self) -> StatusCode {
        StatusCode::InvalidArgument
    }
}

impl RenderingError for RuntimeTextureError {
    fn code(self) -> u8 {
        runtime_texture_error_code(self)
    }

    fn status(self) -> StatusCode {
        match self {
            Self::MissingResource(_) => StatusCode::InternalError,
            _ => StatusCode::InvalidArgument,
        }
    }
}

impl RenderingError for RuntimeRenderTextureError {
    fn code(self) -> u8 {
        runtime_render_texture_error_code(self)
    }

    fn status(self) -> StatusCode {
        match self {
            Self::MissingResource(_) => StatusCode::InternalError,
            _ => StatusCode::InvalidArgument,
        }
    }
}

impl RenderingError for GraphicsError {
    fn code(self) -> u8 {
        graphics_error_code(self)
    }

    fn status(self) -> StatusCode {
        match self {
            Self::BlitAssetNotLoaded | Self::RenderersNotAssembled => StatusCode::NotReady,
            Self::MissingResource(_) | Self::GpuUnavailable => StatusCode::InternalError,
            _ => StatusCode::InvalidArgument,
        }
    }
}

impl RenderingError for ColorVisionError {
    fn code(self) -> u8 {
        color_vision_error_code(self)
    }
}

impl RenderingError for TextRendererError {
    fn code(self) -> u8 {
        text_renderer_error_code(self)
    }
}

/// Run a rendering call that can be refused, forgetting the error of an
/// earlier call for [`acacia_rendering_last_error`].
pub fn rendering_call(call: impl FnOnce() -> StatusCode) -> StatusCode {
    REFUSED.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep `code`, the place of an error in its C# enum, for
/// [`acacia_rendering_last_error`].
pub fn keep_code(code: u8) {
    REFUSED.set(code);
}

/// Keep the code of `error` for [`acacia_rendering_last_error`].
pub(crate) fn keep<E: RenderingError>(error: &E) {
    keep_code(error.code());
}

/// Keep the code and the text of `error`, and answer the call's status.
pub(crate) fn refuse(error: impl RenderingError) -> StatusCode {
    keep(&error);
    set_last_error(&error.to_string());
    error.status()
}

/// The status of what a call did in the bound world, or of a call without one.
pub(crate) fn status_of<E: RenderingError>(done: Option<Result<(), E>>) -> StatusCode {
    match done {
        Some(Ok(())) => StatusCode::Ok,
        Some(Err(error)) => refuse(error),
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// The place in its C# error enum of the error that the last runtime texture,
/// render texture, graphics, color vision, text, line, trail or billboard
/// renderer, runtime mesh or material override call on this thread was refused
/// with. 255 when that call succeeded or failed for another
/// reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rendering_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.get())
}
