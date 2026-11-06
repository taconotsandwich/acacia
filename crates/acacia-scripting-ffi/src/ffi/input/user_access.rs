use acacia_input::{InputResource, InputUser, users::UserState};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};

fn user_handle(input: &InputResource, index: i32) -> Result<InputUser, StatusCode> {
    u32::try_from(index)
        .ok()
        .and_then(|index| input.user_at(index))
        .ok_or_else(|| {
            set_last_error("input user is invalid or has been removed");
            StatusCode::InvalidHandle
        })
}

pub(super) fn read_user<R>(
    index: i32,
    read: impl FnOnce(&InputResource, &UserState) -> R,
) -> Result<R, StatusCode> {
    read_resource::<InputResource, _>(|input| {
        let user = user_handle(input, index)?;
        let state = input.user(user).expect("user was validated");
        Ok(read(input, state))
    })
    .inspect_err(|_| {
        set_last_error("input resource is unavailable");
    })?
}

pub(super) fn write_user<R>(
    index: i32,
    write: impl FnOnce(&mut InputResource, InputUser) -> R,
) -> Result<R, StatusCode> {
    write_resource::<InputResource, _>(|input| {
        let user = user_handle(input, index)?;
        Ok(write(input, user))
    })
    .inspect_err(|_| {
        set_last_error("input resource is unavailable");
    })?
}
