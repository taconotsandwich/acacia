use acacia_input::provider::DeviceInfo;
use acacia_input::raw::touch::{TouchPhase, TouchState};
use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{FfiInputTouch, report};

fn device(input: &InputResource) -> Option<&DeviceInfo> {
    input
        .providers
        .devices()
        .iter()
        .find(|device| input.layouts().is(&device.layout, "TouchScreen"))
}

fn state(input: &InputResource) -> Option<&TouchState> {
    Some(&input.device_raw_state(device(input)?.id)?.touch)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_touchscreen_available() -> u8 {
    read_resource::<InputResource, _>(|input| u8::from(device(input).is_some())).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_touch_count() -> i32 {
    read_resource::<InputResource, _>(|input| {
        state(input).map_or(0, |touch| touch.active_touches().count() as i32)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_touch(index: i32, out_touch: Out<'_, FfiInputTouch>) -> u8 {
    let Ok(index) = usize::try_from(index) else {
        return 0;
    };
    let out_touch = match required(out_touch) {
        Ok(out) => out,
        Err(err) => {
            report("out_touch", err);
            return 0;
        }
    };
    read_resource::<InputResource, _>(|input| {
        let finger = state(input)?.active_touches().nth(index)?;
        let phase = match finger.phase {
            TouchPhase::Began => 0,
            TouchPhase::Moved => 1,
            TouchPhase::Stationary => 2,
            TouchPhase::Ended => 3,
            TouchPhase::Canceled => 4,
            TouchPhase::None => return None,
        };
        out_touch.write(FfiInputTouch {
            finger_id: finger.id as i32,
            phase,
            position_x: finger.position[0],
            position_y: finger.position[1],
            delta_x: finger.delta[0],
            delta_y: finger.delta[1],
            pressure: finger.pressure,
            radius: finger.radius,
        });
        Some(1)
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}
