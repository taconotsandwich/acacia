use acacia_input::engine::InputState;
use acacia_input::{InputDeviceId, InputProvider};
use acacia_scripting_core::ffi::access::read_world as with_world;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_platform_user(device_id: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let input = world.resource::<acacia_input::Input>();
            InputState::of(&input)
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
                .and_then(|device| device.platform_user)
                .map_or(0, |platform_user| platform_user.value())
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_platform_user(user_index: i32) -> u64 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index), 0, {
            crate::read_input(|input| {
                u32::try_from(user_index)
                    .ok()
                    .and_then(acacia_input::InputUser::from_index)
                    .and_then(|user| input.user_platform_user(user))
                    .map_or(0, |user| user.value())
            })
            .unwrap_or(0)
        })
    })
}
