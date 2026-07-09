use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::StatusCode;

/// Register the 3D collision event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnCollision3DFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_collision_callback_3d(
    callback: Option<acacia_scripting_core::dispatch::OnCollision3DFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_collision_3d = callback;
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

/// Register the 3D trigger event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnTrigger3DFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_trigger_callback_3d(
    callback: Option<acacia_scripting_core::dispatch::OnTrigger3DFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_trigger_3d = callback;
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

/// Register the 2D collision event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnCollision2DFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_collision_callback_2d(
    callback: Option<acacia_scripting_core::dispatch::OnCollision2DFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_collision_2d = callback;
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

/// Register the 2D trigger event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnTrigger2DFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_trigger_callback_2d(
    callback: Option<acacia_scripting_core::dispatch::OnTrigger2DFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_trigger_2d = callback;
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
