use acacia_app::AppExit;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::StatusCode;

#[no_mangle]
pub extern "C" fn acacia_application_quit(exit_code: i32) -> StatusCode {
    match access::read_resource::<AppExit, _>(|exit| exit.request_with_code(exit_code)) {
        Ok(()) => StatusCode::Ok,
        Err(status) => {
            set_last_error("application exit resource is unavailable");
            status
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/application/mod.rs"]
mod tests;
