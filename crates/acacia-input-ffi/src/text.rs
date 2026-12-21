//! Text input sessions: a script's claim on text input.
//!
//! Each open session asks for text until it ends. While any is open the game
//! claims the primary window's input method, composing at the newest
//! session's candidate area, and while any that blocks gameplay keys is open
//! the keyboard drives no action. Text the editor injects reaches gameplay
//! only while one is open, as a built game's window gives it none otherwise.
//! Ending the script session that began them ends every one, so a forgotten
//! `Dispose` cannot outlive play.

use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{Out, copy_truncating, query_out_slice};
use acacia_input::engine::InputState;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{StatusCode, report};

/// One open text session.
struct TextSession {
    handle: u64,
    generation: u64,
    /// Where it composes, as x, y, width and height in the window's physical
    /// pixels.
    candidate_area: Option<[f32; 4]>,
    #[cfg(feature = "input-maps")]
    blocks_gameplay_keys: bool,
}

/// Every open text session, oldest first.
#[derive(Default)]
struct TextInputSessions {
    next: u64,
    open: Vec<TextSession>,
}

impl Resource for TextInputSessions {}

fn area_from_ffi(x: f32, y: f32, width: f32, height: f32, has_area: u8) -> Result<Option<[f32; 4]>, StatusCode> {
    match has_area {
        0 => Ok(None),
        1 if [x, y, width, height].iter().all(|value| value.is_finite()) => Ok(Some([x, y, width, height])),
        1 => {
            set_last_error("text input candidate area must be finite");
            Err(StatusCode::InvalidArgument)
        }
        _ => {
            set_last_error("invalid text input candidate area flag");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// Run `f` on the open sessions, then tell input and the window what they add
/// up to now.
fn with_sessions<T>(f: impl FnOnce(&mut TextInputSessions) -> T) -> Result<T, StatusCode> {
    write_world(|world| {
        if world.get_resource::<TextInputSessions>().is_none() {
            world.insert_resource(TextInputSessions::default());
        }
        let result = f(world.resource_mut::<TextInputSessions>());
        settle(world);
        result
    })
    .ok_or_else(|| {
        set_last_error("no script world is set");
        StatusCode::InvalidHandle
    })
}

fn settle(world: &mut World) {
    let sessions = world.resource::<TextInputSessions>();
    #[cfg(feature = "input-maps")]
    let blocks = sessions.open.iter().any(|session| session.blocks_gameplay_keys);
    let claimed = !sessions.open.is_empty();
    #[cfg(feature = "window")]
    let claim = claimed.then(|| acacia_window::TextInputClaim {
        candidate_area: sessions
            .open
            .last()
            .and_then(|session| session.candidate_area)
            .map(|[x, y, width, height]| acacia_core::Rect { x, y, width, height }),
        ..Default::default()
    });
    drop(sessions);
    if let Some(input) = world.get_resource_mut::<acacia_input::Input>() {
        let input = InputState::of_mut(input);
        #[cfg(feature = "input-maps")]
        input.set_gameplay_keys_blocked(blocks);
        input.set_text_input_claimed(claimed);
    }
    #[cfg(feature = "window")]
    {
        acacia_window_ffi::ensure_window_resources(world);
        let primary = world.resource::<acacia_window::Windows>().primary;
        acacia_window::claim_text_input(world, primary, acacia_window::TextInputOwner::Game, claim);
    }
}

/// Opens a text session for the script session `generation` and returns its
/// handle, or zero with the last error set. `has_area` is 1 when `x`, `y`,
/// `width` and `height` give where it composes, in the primary window's
/// physical pixels, and 0 to let the platform place its candidates.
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
        with_sessions(|sessions| {
            sessions.next += 1;
            let handle = sessions.next;
            sessions.open.push(TextSession {
                handle,
                generation,
                candidate_area,
                #[cfg(feature = "input-maps")]
                blocks_gameplay_keys: block_gameplay_keys == 1,
            });
            handle
        })
        .unwrap_or(0)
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
        with_sessions(
            |sessions| match sessions.open.iter_mut().find(|session| session.handle == handle) {
                Some(session) => {
                    session.candidate_area = candidate_area;
                    StatusCode::Ok
                }
                None => {
                    set_last_error("text input session is not open");
                    StatusCode::InvalidHandle
                }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Ends the text session `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_session_end(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_sessions(|sessions| {
            let before = sessions.open.len();
            sessions.open.retain(|session| session.handle != handle);
            if sessions.open.len() == before {
                set_last_error("text input session is not open");
                return StatusCode::InvalidHandle;
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Ends every text session the script session `generation` opened.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_text_sessions_end(generation: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_sessions(|sessions| {
            sessions.open.retain(|session| session.generation != generation);
            StatusCode::Ok
        })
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
