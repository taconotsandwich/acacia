use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::FfiBool;
use acacia_scripting_core::ffi::access::read_world as with_world;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    acacia_scripting_core::abi::guard(|| has_device("Keyboard"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    acacia_scripting_core::abi::guard(|| has_device("Mouse"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    acacia_scripting_core::abi::guard(|| with_world(|world| world.resource::<InputResource>().frame).unwrap_or(0))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_delta() -> f64 {
    acacia_scripting_core::abi::guard(|| {
        with_world(|world| world.resource::<InputResource>().frame_delta).unwrap_or(0.0)
    })
}

fn has_device(layout: &str) -> FfiBool {
    FfiBool::from(
        with_world(|world| {
            world
                .get_resource::<InputResource>()
                .is_some_and(|input| input.providers.devices().iter().any(|device| device.layout == layout))
        })
        .unwrap_or(false),
    )
}
