//! Why the last compute shader or compute buffer call failed, which C# reads
//! to throw a `ComputeShaderException` or a `ComputeBufferException`.

use core::cell::Cell;
use core::fmt;

use acacia_gpu::compute_buffer::ComputeDataError;
use acacia_gpu::compute_shader::{ComputeInputError, ComputeQueueError};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_shader::ComputePackageError;

/// The code that stands for no error.
pub(crate) const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static SHADER: Cell<u8> = const { Cell::new(NO_ERROR) };
    static BUFFER: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Why a compute shader call failed.
#[derive(Debug)]
pub(crate) enum ShaderCallError {
    MissingResource(&'static str),
    ShaderNotLoaded,
    Package(ComputePackageError),
    ModuleNotCreated(String),
    Queue(ComputeQueueError),
    Input(ComputeInputError),
}

impl ShaderCallError {
    /// The place of the error in C# `ComputeShaderError`.
    pub(crate) const fn code(&self) -> u8 {
        match self {
            Self::MissingResource(_) => 0,
            Self::ShaderNotLoaded => 1,
            Self::Package(ComputePackageError::MissingComputeMetadata { .. }) => 2,
            Self::Package(_) => 3,
            Self::ModuleNotCreated(_) => 4,
            Self::Queue(ComputeQueueError::InvalidShaderHandle)
            | Self::Input(ComputeInputError::InvalidShaderHandle) => 5,
            Self::Queue(ComputeQueueError::KernelNotFound { .. }) => 6,
            Self::Queue(ComputeQueueError::ForeignKernel) => 7,
            Self::Input(ComputeInputError::InputNotFound { .. }) => 8,
            Self::Input(ComputeInputError::ForeignInput) => 9,
            Self::Input(ComputeInputError::InputTypeMismatch { .. }) => 10,
            Self::Input(ComputeInputError::NonFiniteValue { .. }) => 11,
            Self::Input(ComputeInputError::InvalidBuffer { .. }) => 12,
            Self::Input(ComputeInputError::NilTexture { .. }) => 13,
            Self::Input(ComputeInputError::StorageFormatMismatch { .. }) => 14,
            Self::Input(ComputeInputError::MultisampledStorageTexture { .. }) => 15,
            Self::Input(ComputeInputError::InvalidRenderTexture { .. }) => 16,
            Self::Queue(ComputeQueueError::EmptyGroupCount) => 17,
            Self::Queue(ComputeQueueError::InputNotSet { .. }) => 18,
            Self::Queue(ComputeQueueError::InvalidIndirectBuffer) => 19,
            Self::Queue(ComputeQueueError::MisalignedIndirectOffset { .. }) => 20,
            Self::Queue(ComputeQueueError::IndirectArgumentsOutOfRange { .. }) => 21,
        }
    }

    const fn status(&self) -> StatusCode {
        match self {
            Self::MissingResource(_) | Self::ModuleNotCreated(_) => StatusCode::InternalError,
            _ => StatusCode::InvalidArgument,
        }
    }
}

impl fmt::Display for ShaderCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingResource(name) => write!(f, "the world has no {name}, which compute shaders need"),
            Self::ShaderNotLoaded => f.write_str("the shader asset is not loaded"),
            Self::Package(error) => error.fmt(f),
            Self::ModuleNotCreated(error) => write!(f, "cannot create the compute shader module: {error}"),
            Self::Queue(error) => error.fmt(f),
            Self::Input(error) => error.fmt(f),
        }
    }
}

impl From<ComputePackageError> for ShaderCallError {
    fn from(error: ComputePackageError) -> Self {
        Self::Package(error)
    }
}

impl From<ComputeQueueError> for ShaderCallError {
    fn from(error: ComputeQueueError) -> Self {
        Self::Queue(error)
    }
}

impl From<ComputeInputError> for ShaderCallError {
    fn from(error: ComputeInputError) -> Self {
        Self::Input(error)
    }
}

/// Why a compute buffer call failed.
#[derive(Debug)]
pub(crate) enum BufferCallError {
    MissingRegistry,
    InvalidSize,
    Data(ComputeDataError),
}

impl BufferCallError {
    /// The place of the error in C# `ComputeBufferError`.
    pub(crate) const fn code(&self) -> u8 {
        match self {
            Self::MissingRegistry => 0,
            Self::InvalidSize => 1,
            Self::Data(ComputeDataError::InvalidBufferHandle) => 2,
            Self::Data(ComputeDataError::DataLengthMismatch { .. }) => 3,
        }
    }

    const fn status(&self) -> StatusCode {
        match self {
            Self::MissingRegistry => StatusCode::InternalError,
            _ => StatusCode::InvalidArgument,
        }
    }
}

impl fmt::Display for BufferCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRegistry => f.write_str("the world has no ComputeBufferRegistry, which compute buffers need"),
            Self::InvalidSize => write!(
                f,
                "a compute buffer needs a positive count and stride and at most {} bytes",
                acacia_gpu::MAX_COMPUTE_BUFFER_BYTES
            ),
            Self::Data(error) => error.fmt(f),
        }
    }
}

impl From<ComputeDataError> for BufferCallError {
    fn from(error: ComputeDataError) -> Self {
        Self::Data(error)
    }
}

/// Run a compute shader call, keeping the error it fails with for
/// [`acacia_compute_shader_last_error`], and none of an earlier call.
pub(crate) fn shader_call(call: impl FnOnce() -> Result<StatusCode, ShaderCallError>) -> StatusCode {
    SHADER.set(NO_ERROR);
    acacia_ffi_abi::guard(|| {
        call().unwrap_or_else(|error| {
            SHADER.set(error.code());
            set_last_error(&error.to_string());
            error.status()
        })
    })
}

/// Run a compute buffer call, keeping the error it fails with for
/// [`acacia_compute_buffer_last_error`], and none of an earlier call.
pub(crate) fn buffer_call(call: impl FnOnce() -> Result<StatusCode, BufferCallError>) -> StatusCode {
    BUFFER.set(NO_ERROR);
    acacia_ffi_abi::guard(|| {
        call().unwrap_or_else(|error| {
            BUFFER.set(error.code());
            set_last_error(&error.to_string());
            error.status()
        })
    })
}

/// What a call did in the bound world, or the status of a call without one.
pub(crate) fn in_world<E>(called: Option<Result<StatusCode, E>>) -> Result<StatusCode, E> {
    called.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Ok(StatusCode::InternalError)
    })
}

/// The `ComputeShaderError` the last compute shader call on this thread failed
/// with. 255 when that call succeeded or failed for another reason. Reading it
/// does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || SHADER.get())
}

/// The `ComputeBufferError` the last compute buffer call on this thread failed
/// with. 255 when that call succeeded or failed for another reason. Reading it
/// does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || BUFFER.get())
}
