use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::StatusCode;

/// Register the collision event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnCollisionFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_collision_callback(
    callback: Option<acacia_scripting_core::dispatch::OnCollisionFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_collision = callback;
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("ScriptDispatcher resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Register the trigger event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnTriggerFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_trigger_callback(
    callback: Option<acacia_scripting_core::dispatch::OnTriggerFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_trigger = callback;
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("ScriptDispatcher resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
