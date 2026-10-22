use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiBool;

#[no_mangle]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    has_device("Keyboard")
}

#[no_mangle]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    has_device("Mouse")
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    with_world(|world| world.resource::<InputResource>().frame).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_delta() -> f64 {
    with_world(|world| world.resource::<InputResource>().frame_delta).unwrap_or(0.0)
}

fn has_device(device_type: &str) -> FfiBool {
    FfiBool::from(
        with_world(|world| {
            world.get_resource::<InputResource>().is_some_and(|input| {
                input
                    .providers
                    .devices()
                    .iter()
                    .any(|device| device.device_type == device_type)
            })
        })
        .unwrap_or(false),
    )
}
