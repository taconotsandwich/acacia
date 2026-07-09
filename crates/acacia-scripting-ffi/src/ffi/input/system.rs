use acacia_input::InputResource;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiBool;

#[no_mangle]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    FfiBool::TRUE
}

#[no_mangle]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    FfiBool::TRUE
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    with_world(|world| world.resource::<InputResource>().frame).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_timestamp() -> f64 {
    with_world(|world| world.resource::<InputResource>().time).unwrap_or(0.0)
}
