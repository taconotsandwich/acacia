//! Text input sessions: a C# script's claim on text input.
//!
//! The sessions live in the input state, shared with Rust scripts; these
//! exports open and end C# ones, tagged with the script session that began
//! them, so ending it ends every one and a forgotten `Dispose` cannot outlive
//! play. After each change the primary window is told at once what the
//! sessions add up to, so the script reads the window's answer in the same
//! call; `claim_game_text_input` is that claim, which the runtime also
//! runs every frame for Rust scripts' sessions.

use acacia_ffi_abi::{Out, copy_truncating, query_out_slice};
use acacia_input::engine::InputState;
use acacia_input::raw::{KeyboardState, TextInputPurpose};
use acacia_input::{TextInputError, TextInputOptions};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiBool, StatusCode, report};

use crate::ffi_types::FfiTextInputPurpose;

fn area_from_ffi(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    has_area: u8,
) -> Result<Option<acacia_core::Rect>, StatusCode> {
    match has_area {
        0 => Ok(None),
        1 => Ok(Some(acacia_core::engine::rect(x, y, width, height))),
        _ => {
            set_last_error("invalid text input candidate area flag");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// The purpose a script asks for, or `None` for a value that names none.
fn purpose_from_ffi(purpose: FfiTextInputPurpose) -> Option<TextInputPurpose> {
    Some(match purpose {
        FfiTextInputPurpose::TEXT => TextInputPurpose::Text,
        FfiTextInputPurpose::NUMBER => TextInputPurpose::Number,
        FfiTextInputPurpose::DECIMAL => TextInputPurpose::Decimal,
        FfiTextInputPurpose::EMAIL => TextInputPurpose::Email,
        FfiTextInputPurpose::URL => TextInputPurpose::Url,
        FfiTextInputPurpose::PASSWORD => TextInputPurpose::Password,
        FfiTextInputPurpose::SEARCH => TextInputPurpose::Search,
        FfiTextInputPurpose::PHONE => TextInputPurpose::Phone,
        _ => return None,
    })
}

fn report_text_error(error: TextInputError) -> StatusCode {
    crate::errors::refuse(&error);
    match error {
        TextInputError::Ended => StatusCode::InvalidHandle,
        _ => StatusCode::InvalidArgument,
    }
}

/// Run `f` on the input state, then claim the window for what the sessions
/// add up to now.
fn with_sessions<T>(f: impl FnOnce(&mut InputState) -> T) -> Result<T, StatusCode> {
    write_world(|world| {
        let mut input = world.get_resource_mut::<acacia_input::Input>()?;
        let result = f(InputState::of_mut(&mut input));
        #[cfg(feature = "window")]
        claim_game_text_input(world);
        Some(result)
    })
    .flatten()
    .ok_or_else(|| {
        set_last_error("no script world with input is set");
        StatusCode::InvalidHandle
    })
}

/// Bring the game's claim on the primary window's text input in line with the
/// open text sessions: claimed while any is open, composing where the newest
/// one does, for the kind of text it asks for. A world without input is left
/// alone, and one without windows gets them only once a session is open.
#[cfg(feature = "window")]
pub fn claim_game_text_input(world: &mut acacia_ecs::World) {
    let Some(wanted) = world
        .get_resource::<acacia_input::Input>()
        .map(|input| InputState::of(&input).text_input_claim())
    else {
        return;
    };
    if world.get_resource::<acacia_window::Windows>().is_none() {
        if wanted.is_none() {
            return;
        }
        acacia_window_ffi::ensure_window_resources(world);
    }
    let primary = world.resource::<acacia_window::Windows>().primary;
    let claim = wanted.map(|(candidate_area, purpose)| acacia_window::TextInputClaim {
        candidate_area,
        purpose,
    });
    let held = world
        .get_resource::<acacia_window::TextInputClaims>()
        .and_then(|claims| claims.get(primary, acacia_window::TextInputOwner::Game));
    if held == claim {
        return;
    }
    acacia_window::claim_text_input(world, primary, acacia_window::TextInputOwner::Game, claim);
}

/// Opens a text session for the script session `generation` and returns its
/// handle, or zero with the last error set. `has_area` is 1 when `x`, `y`,
/// `width` and `height` give where it composes, in the primary window's
/// physical pixels, and 0 to let the platform place its candidates.
/// `purpose` is the kind of text it asks for.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_session_begin(
    generation: u64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    has_area: u8,
    block_gameplay_keys: u8,
    purpose: FfiTextInputPurpose,
) -> u64 {
    acacia_ffi_abi::guard(|| {
        let candidate_area = match area_from_ffi(x, y, width, height, has_area) {
            Ok(area) => area,
            Err(_) => return 0,
        };
        if block_gameplay_keys > 1 {
            set_last_error("invalid gameplay key blocking flag");
            return 0;
        }
        let Some(purpose) = purpose_from_ffi(purpose) else {
            set_last_error("invalid text input purpose");
            return 0;
        };
        let mut options = TextInputOptions::default()
            .with_block_gameplay_keys(block_gameplay_keys == 1)
            .with_purpose(purpose);
        options.candidate_area = candidate_area;
        match with_sessions(|input| input.begin_text_session(generation, options)) {
            Ok(Ok(handle)) => handle,
            Ok(Err(error)) => {
                report_text_error(error);
                0
            }
            Err(_) => 0,
        }
    })
}

/// Moves where the text session `handle` composes; `has_area` as for
/// [`acacia_input_text_session_begin`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_session_set_candidate_area(
    handle: u64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    has_area: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let candidate_area = match area_from_ffi(x, y, width, height, has_area) {
            Ok(area) => area,
            Err(status) => return status,
        };
        match with_sessions(|input| input.set_text_session_candidate_area(handle, candidate_area)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(error)) => report_text_error(error),
            Err(status) => status,
        }
    })
}

/// Ends the text session `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_session_end(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| match with_sessions(|input| input.end_text_session(handle)) {
        Ok(true) => StatusCode::Ok,
        Ok(false) => report_text_error(TextInputError::Ended),
        Err(status) => status,
    })
}

/// Ends every text session the script session `generation` opened.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_sessions_end(generation: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_sessions(|input| input.end_text_sessions(generation))
            .map(|()| StatusCode::Ok)
            .unwrap_or_else(|status| status)
    })
}

/// Copies the keyboard's uncommitted composition (its preedit) as UTF-8 and
/// returns its byte length. `out_selection`, when not null, takes the byte
/// range the platform selected inside it, or -1 and -1 when it selected
/// nothing.
///
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_text_composition(
    out_ptr: *mut u8,
    out_capacity: i32,
    out_selection: Out<'_, [i32; 2]>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        read_world(|world| {
            let input = world.get_resource::<acacia_input::Input>()?;
            let input = InputState::of(&input);
            let composition = input.raw_state.keyboard.composition();
            let (start, end) = composition
                .selection
                .map(|(start, end)| (to_i32(start), to_i32(end)))
                .unwrap_or((-1, -1));
            out_selection.write([start, end]);
            Some(copy_truncating(out, composition.preedit.as_bytes()).required as i32)
        })
        .flatten()
        .unwrap_or(0)
    })
}

fn to_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Read the keyboard text sessions read, false without a world with input.
fn read_keyboard(read: impl FnOnce(&KeyboardState) -> bool) -> FfiBool {
    let value = read_world(|world| {
        let input = world.get_resource::<acacia_input::Input>()?;
        Some(read(&InputState::of(&input).raw_state.keyboard))
    })
    .flatten()
    .unwrap_or(false);
    FfiBool::from(value)
}

/// Whether the player submitted the text this frame: Enter outside a
/// composition, or Done on the engine UI's on-screen keyboard.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_submitted() -> FfiBool {
    acacia_ffi_abi::guard(|| read_keyboard(KeyboardState::submitted_this_frame))
}

/// Whether the player cancelled the text this frame: Escape outside a
/// composition, or Cancel on the engine UI's on-screen keyboard.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_cancelled() -> FfiBool {
    acacia_ffi_abi::guard(|| read_keyboard(KeyboardState::cancelled_this_frame))
}
