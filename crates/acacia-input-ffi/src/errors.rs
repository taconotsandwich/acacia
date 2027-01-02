//! The input error a refused call keeps for C#, which throws the exception of
//! that error.

use std::cell::Cell;
use std::fmt::Display;

use acacia_input::TextInputError;
#[cfg(feature = "input-maps")]
use acacia_input::{BindingError, InputContextError, InputRumbleError, InputUserError};
use acacia_scripting_core::error_buffer::set_last_error;

/// What [`acacia_input_last_error`] answers when no input error is kept.
const NO_ERROR: u32 = 0;

thread_local! {
    /// The input error the last refused call on this thread failed with, by
    /// its number, until it is read.
    static REFUSED: Cell<u32> = const { Cell::new(NO_ERROR) };
}

/// Take the input error a call on this thread failed with, and forget it: the
/// error's type above the low byte and its number in it. 0 when there is none,
/// as after a call that failed for another reason.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_last_error() -> u32 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.replace(NO_ERROR))
}

/// An error a refused input call reports to C# by number.
pub(crate) trait InputFailure: Display {
    /// The number of the error's type, from 1.
    const KIND: u32;

    /// The error's number in the C# enum of its type.
    fn number(&self) -> u32;
}

/// Keep `error` for [`acacia_input_last_error`] and its message as the last
/// error.
pub(crate) fn refuse<E: InputFailure>(error: &E) {
    REFUSED.set((E::KIND << 8) | error.number());
    set_last_error(&error.to_string());
}

#[cfg(feature = "input-maps")]
impl InputFailure for InputUserError {
    const KIND: u32 = 1;

    fn number(&self) -> u32 {
        *self as u32
    }
}

#[cfg(feature = "input-maps")]
impl InputFailure for BindingError {
    const KIND: u32 = 2;

    fn number(&self) -> u32 {
        acacia_input::engine::binding_error_number(self)
    }
}

#[cfg(feature = "input-maps")]
impl InputFailure for InputContextError {
    const KIND: u32 = 3;

    fn number(&self) -> u32 {
        *self as u32
    }
}

#[cfg(feature = "input-maps")]
impl InputFailure for InputRumbleError {
    const KIND: u32 = 4;

    fn number(&self) -> u32 {
        acacia_input::engine::rumble_error_number(self)
    }
}

impl InputFailure for TextInputError {
    const KIND: u32 = 5;

    fn number(&self) -> u32 {
        *self as u32
    }
}
