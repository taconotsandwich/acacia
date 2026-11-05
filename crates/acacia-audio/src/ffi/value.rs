use acacia_scripting_core::{StatusCode, error_buffer::set_last_error};

pub(super) fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

pub(super) unsafe fn name<'a>(data: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    if data.is_null() || len <= 0 {
        return Err(invalid("audio name must be nonempty UTF-8"));
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| invalid("audio name is not valid UTF-8"))
}

pub(super) unsafe fn write<T>(out: *mut T, result: Result<T, StatusCode>) -> StatusCode {
    if out.is_null() {
        return invalid("audio output pointer is null");
    }
    match result {
        Ok(value) => {
            unsafe {
                out.write(value);
            }
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

pub(super) unsafe fn copy_text(value: &str, out: *mut u8, capacity: i32) -> i32 {
    if capacity < 0 {
        invalid("audio text capacity must be non-negative");
        return -1;
    }
    let Ok(len) = i32::try_from(value.len()) else {
        invalid("audio text exceeds the ABI length limit");
        return -1;
    };
    if !out.is_null() && capacity >= len {
        unsafe {
            std::ptr::copy_nonoverlapping(value.as_ptr(), out, value.len());
        }
    }
    len
}
