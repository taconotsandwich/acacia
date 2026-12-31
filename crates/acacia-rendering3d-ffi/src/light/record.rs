//! How a light, reflection probe or probe volume record from the C ABI
//! replaces the component an entity has.

use core::cell::Cell;
use core::fmt;

use acacia_ffi_abi::{In, required};
use acacia_light3d::Light3DError;
use acacia_scripting_core::checked_write::write_component_with_status;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

thread_local! {
    static REFUSED: Cell<Option<Light3DError>> = const { Cell::new(None) };
}

pub(super) fn clear_refused() {
    REFUSED.set(None);
}

pub(super) fn set_refused(error: Option<Light3DError>) {
    REFUSED.set(error);
}

/// Why a record is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecordError {
    /// An enum or flag byte with no meaning, named by its message. No Rust
    /// setter takes such a value, so only the C ABI can meet one.
    Undefined(&'static str),
    /// A texture reference wire payload that violates the FFI layout contract.
    TextureRef(&'static str, acacia_core::engine::TextureRefWireError),
    /// A value the component's own setter refuses.
    Value(Light3DError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undefined(message) => f.write_str(message),
            Self::TextureRef(field, error) => write!(f, "{field}: {error}"),
            Self::Value(error) => error.fmt(f),
        }
    }
}

impl From<Light3DError> for RecordError {
    fn from(error: Light3DError) -> Self {
        Self::Value(error)
    }
}

/// Replace the entity's existing component `C` with what `decode` makes of
/// `current` and `data`. A missing component fails with `ComponentNotFound`
/// and nothing is added. A refused value is kept for [`acacia_light3d_last_error`].
pub(super) fn set_record<C, T>(
    entity: FfiEntity,
    data: In<'_, T>,
    overlay_key: &'static str,
    missing: &str,
    decode: impl FnOnce(&C, &T) -> Result<C, RecordError>,
) -> StatusCode
where
    C: acacia_ecs::Component + Clone + Send + Sync + 'static,
{
    REFUSED.set(None);
    let data = match required(data) {
        Ok(data) => data,
        Err(err) => return report("data", err),
    };
    write_component_with_status(
        entity.into(),
        overlay_key,
        missing,
        |current: &C| decode(current, data),
        |target, next| *target = next,
        |error| {
            if let RecordError::Value(error) = error {
                REFUSED.set(Some(*error));
            }
            StatusCode::InvalidArgument
        },
    )
}

/// The `Light3DError` for which the last light, reflection probe or probe
/// volume set on this thread was refused. 255 when that set succeeded or
/// failed for another reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light3d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| 255, || REFUSED.get().map_or(255, |error| error as u8))
}

#[cfg(test)]
#[path = "../tests/light/record.rs"]
mod tests;
