use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiBool;

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    has_device("Keyboard")
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    has_device("Mouse")
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    with_world(|world| world.resource::<InputResource>().frame).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_delta() -> f64 {
    with_world(|world| world.resource::<InputResource>().frame_delta).unwrap_or(0.0)
}

fn has_device(layout: &str) -> FfiBool {
    FfiBool::from(
        with_world(|world| {
            world.get_resource::<InputResource>().is_some_and(|input| {
                input
                    .providers
                    .devices()
                    .iter()
                    .any(|device| device.layout == layout)
            })
        })
        .unwrap_or(false),
    )
}
