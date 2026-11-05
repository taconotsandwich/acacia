use super::common::action_id_from_ffi;
use super::helpers::decode_str;
use acacia_ecs::World;
use acacia_input::config::InputConfig;
use acacia_input::mapping::ControlScheme;
use acacia_input::{ActionPhase, ActionValue, FrameActionState, FrameInput, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{write_resource, write_world as with_world_mut};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiActionPhase, StatusCode};

/// Allocates a `World` holding a default `InputResource` and a fixed clock at
/// tick zero, sets it as the calling thread's script world, and returns it as
/// an opaque handle. Returns zero when a world is already set on this thread.
///
/// For the managed test suite, which has no engine world of its own; pair
/// every install with [`acacia_input_test_world_uninstall`].
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_test_world_install() -> u64 {
    let mut world = Box::new(World::new());
    world.insert_resource(InputResource::new());
    world.insert_resource(super::test_haptics::HapticLog::default());
    world.insert_resource(acacia_ecs::FixedTimestep::new());
    let ptr = Box::into_raw(world);
    if !set_world_ptr(ptr) {
        drop(unsafe { Box::from_raw(ptr) });
        set_last_error("script world pointer already set");
        return 0;
    }
    ptr as u64
}

/// Clears the script world set by [`acacia_input_test_world_install`] and
/// frees it. Returns 0 when `handle` is zero or the world could not be cleared.
///
/// # Safety
/// `handle` must be zero or a value [`acacia_input_test_world_install`]
/// returned on this thread and not yet uninstalled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_uninstall(handle: u64) -> u8 {
    if handle == 0 || !clear_world_ptr() {
        return 0;
    }
    drop(unsafe { Box::from_raw(handle as *mut World) });
    1
}

/// Injects one frame in which the Button action `action_id` (an FFI action
/// id) enters `phase` for the user at `user_index`, and polls it, so the next
/// event drain of that user reports it. Started and Performed leave the
/// action actuated for that frame.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_test_world_inject_button(
    user_index: i32,
    action_id: u64,
    phase: FfiActionPhase,
) -> StatusCode {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        set_last_error("invalid action id");
        return StatusCode::InvalidArgument;
    };
    let phase = crate::conversions::action_phase_from_ffi(phase);
    let pressed = matches!(phase, ActionPhase::Started | ActionPhase::Performed);
    let status = with_world_mut(|world| {
        let Some(input) = world.get_resource_mut::<InputResource>() else {
            set_last_error("no input resource");
            return StatusCode::InternalError;
        };
        let Some(user) = u32::try_from(user_index)
            .ok()
            .and_then(|index| input.user_at(index))
        else {
            set_last_error("input user is invalid or has been removed");
            return StatusCode::InvalidHandle;
        };
        let frame = input.frame + 1;
        let state = FrameActionState {
            action_id,
            phase,
            value: ActionValue::Bool(pressed),
        };
        // A press frame ends with the action actuated, as a polled frame
        // would: the Actuated record is what the state reads see as held.
        let actuated = if pressed {
            vec![state.clone()]
        } else {
            Vec::new()
        };
        let injected = input.inject_frame_input(
            user,
            FrameInput {
                delta_actions: Vec::new(),
                frame,
                timestamp: 0.0,
                actions: vec![state],
                actuated,
            },
        );
        if injected.is_err() {
            set_last_error("input user is invalid or has been removed");
            return StatusCode::InvalidHandle;
        }
        match input.poll_tick(1.0 / 60.0) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&format!("input poll failed: {error}"));
                StatusCode::InternalError
            }
        }
    });
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Declares the control scheme `name` in the test world, so scripts can switch
/// to it. The first declared scheme is the default. It requires no device: the
/// test world has none, and a scheme missing a required device is unavailable,
/// so the next frame would drop the script's choice.
///
/// # Safety
/// `name_ptr` must point to `name_len` valid UTF-8 bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_declare_scheme(
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        set_last_error("invalid scheme string");
        return StatusCode::InvalidArgument;
    };
    write_resource::<InputResource, _>(|input| {
        let default = input.action_maps.schemes.is_empty();
        input.action_maps.schemes.push(ControlScheme {
            name: name.to_owned(),
            requires: Vec::new(),
            default,
        });
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}

/// Advances the test world one input frame with no new input, so the changes
/// made this frame become drainable.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_test_world_advance_frame() -> StatusCode {
    write_resource::<InputResource, _>(|input| {
        input.resolve_current_raw_state(1.0 / 60.0);
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}

/// Loads the input asset `json` (an input asset's tables, as JSON) into the
/// test world as its only asset, so its actions read and raise events the way
/// an imported asset's do.
///
/// # Safety
/// `json_ptr` must point to `json_len` valid UTF-8 bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_load_actions(
    json_ptr: *const u8,
    json_len: i32,
) -> StatusCode {
    let Some(json) = (unsafe { decode_str(json_ptr, json_len) }) else {
        set_last_error("invalid input asset string");
        return StatusCode::InvalidArgument;
    };
    let config = match serde_json::from_str::<InputConfig>(json) {
        Ok(config) => config,
        Err(error) => {
            set_last_error(&format!("invalid input asset: {error}"));
            return StatusCode::InvalidArgument;
        }
    };
    write_resource::<InputResource, _>(|input| {
        match input.prepare_asset_maps("test-world", &config) {
            Ok(prepared) => {
                input.apply_prepared_asset_maps(prepared);
                StatusCode::Ok
            }
            Err(error) => {
                set_last_error(&format!("input asset does not build: {error}"));
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}

/// Holds exactly the keyboard keys named in `names` (newline-separated
/// control names such as `Space`; empty holds none) and advances the test
/// world one input frame, so the actions they drive become drainable.
///
/// # Safety
/// `names_ptr` must point to `names_len` valid UTF-8 bytes, or be null when
/// `names_len` is zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_hold_keys(
    names_ptr: *const u8,
    names_len: i32,
) -> StatusCode {
    let names = if names_len == 0 {
        ""
    } else {
        let Some(names) = (unsafe { decode_str(names_ptr, names_len) }) else {
            set_last_error("invalid key name string");
            return StatusCode::InvalidArgument;
        };
        names
    };
    let keys: Vec<&str> = names.split('\n').filter(|name| !name.is_empty()).collect();
    write_resource::<InputResource, _>(|input| {
        input.drive_keyboard_held(&keys);
        input.resolve_current_raw_state(1.0 / 60.0);
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}

/// Enters the test world's next fixed step: its fixed clock's tick advances
/// by one, as the scheduler's does before each fixed iteration. Input is not
/// polled, so the step sees only the frames already resolved.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_test_world_step_fixed() -> StatusCode {
    write_resource::<acacia_ecs::FixedTimestep, _>(|fixed| {
        fixed.tick_count += 1;
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("fixed clock is unavailable");
        status
    })
}

/// Reports one text fact to the test world's keyboard in the current frame,
/// as the platform does: `kind` 0 opens a composition, 1 sets its preedit to
/// the text (with the byte range `selection_start..selection_end` selected,
/// or nothing when `selection_start` is negative), 2 commits the text and 3
/// ends the composition. Holding keys starts the next frame.
///
/// # Safety
/// `text_ptr` must point to `text_len` valid UTF-8 bytes, or be null when
/// `text_len` is zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_text(
    kind: i32,
    text_ptr: *const u8,
    text_len: i32,
    selection_start: i32,
    selection_end: i32,
) -> StatusCode {
    use acacia_input::raw::TextInputEvent;
    let text = if text_len == 0 {
        ""
    } else {
        let Some(text) = (unsafe { decode_str(text_ptr, text_len) }) else {
            set_last_error("invalid text string");
            return StatusCode::InvalidArgument;
        };
        text
    };
    let selection = usize::try_from(selection_start)
        .ok()
        .zip(usize::try_from(selection_end).ok());
    let event = match kind {
        0 => TextInputEvent::CompositionEnabled,
        1 => TextInputEvent::Preedit {
            text: text.to_owned(),
            selection,
        },
        2 => TextInputEvent::Commit(text.to_owned()),
        3 => TextInputEvent::CompositionDisabled,
        _ => {
            set_last_error("invalid text event kind");
            return StatusCode::InvalidArgument;
        }
    };
    write_resource::<InputResource, _>(|input| {
        input.raw_state.keyboard.push_text_event(event);
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}
