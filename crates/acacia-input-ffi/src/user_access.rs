use crate::errors::{InputFailure, refuse};
use acacia_input::engine::InputState;
use acacia_input::{InputUser, users::UserState};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

pub(super) fn user_handle(input: &InputState, index: i32) -> Result<InputUser, StatusCode> {
    u32::try_from(index)
        .ok()
        .and_then(|index| input.user_at(index))
        .ok_or_else(|| {
            set_last_error("input user is invalid or has been removed");
            StatusCode::InvalidHandle
        })
}

pub(super) fn read_user<R>(index: i32, read: impl FnOnce(&InputState, &UserState) -> R) -> Result<R, StatusCode> {
    crate::read_input(|input| {
        let user = user_handle(input, index)?;
        let state = input.user(user).expect("user was validated");
        Ok(read(input, state))
    })
    .inspect_err(|_| {
        set_last_error("input resource is unavailable");
    })?
}

/// Runs `write` for user `index`, or refuses a user that does not exist with
/// `missing`, the error the caller's C# method throws for it.
pub(super) fn write_user<R>(
    index: i32,
    missing: impl InputFailure,
    write: impl FnOnce(&mut InputState, InputUser) -> R,
) -> Result<R, StatusCode> {
    crate::write_input(|input| {
        let user = user_handle(input, index).inspect_err(|_| refuse(&missing))?;
        Ok(write(input, user))
    })
    .inspect_err(|_| {
        set_last_error("input resource is unavailable");
    })?
}
