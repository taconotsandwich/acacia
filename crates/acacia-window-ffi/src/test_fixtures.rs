//! Native half of the managed window clipboard tests: a stand-in for the
//! window backend, which answers the clipboard commands C# queued. Built only
//! with `test-fixtures`, which `.config/just/managed-native-ffi` turns on
//! through `acacia-runtime`, so no shipped runtime exports it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_core::{Rect, WindowId};
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{ArgError, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::report;
use acacia_window::{
    PRIMARY_WINDOW_ID, ScreenOrientation, ScreenOrientations, WindowClipboardOutcome, WindowClipboardResult,
    WindowCommand, WindowCommands, WindowEvent, WindowEventKind, WindowFileDialogError, WindowFileDialogId,
    WindowFileDialogs, WindowIcons, WindowInputFrames, WindowSafeArea, WindowState, Windows,
};

use super::ensure_window_resources;
use crate::ffi_types::{FfiWindowDisplayCutout, FfiWindowSafeArea};

/// The stand-in platform refuses every exchange.
const REFUSE: u8 = 0;
/// The stand-in platform keeps what writes hand it and gives it to reads.
const SERVE: u8 = 1;
/// The window that asked loses focus instead of being answered.
const LOSE_FOCUS: u8 = 2;

/// The text the stand-in platform's clipboard holds, as writes left it.
#[derive(Default)]
struct FixtureClipboard(Option<String>);

impl Resource for FixtureClipboard {}

/// Give the bound world what a window backend gives it: the window list, the
/// input frames and the command queue. Returns 1, or 0 with the last error
/// set when no world is bound.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_install() -> u8 {
    acacia_ffi_abi::guard(|| {
        let installed = write_world(|world| {
            ensure_window_resources(world);
            if world.get_resource::<WindowInputFrames>().is_none() {
                world.insert_resource(WindowInputFrames::default());
            }
        });
        if installed.is_none() {
            set_last_error("no world pointer set");
        }
        u8::from(installed.is_some())
    })
}

/// Take the bound world's window commands as a backend does after a frame,
/// and answer the clipboard ones. `answer` 0 refuses each. 1 serves each from
/// the fixture's clipboard: a write leaves its text there, and a read gets
/// it, or no text while nothing was written. 2 takes focus from the window
/// that asked instead of answering it. Returns how many clipboard commands
/// it took, or -1 with the last error set for another `answer`, with no world
/// bound or in a world without the installed backend.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_serve_clipboard(answer: u8) -> i32 {
    acacia_ffi_abi::guard(|| {
        if !matches!(answer, REFUSE | SERVE | LOSE_FOCUS) {
            set_last_error("answer must be 0, 1 or 2");
            return -1;
        }
        match write_world(|world| serve_clipboard(world, answer)) {
            Some(Some(taken)) => taken,
            Some(None) => {
                set_last_error("the world has no installed window backend");
                -1
            }
            None => {
                set_last_error("no world pointer set");
                -1
            }
        }
    })
}

fn serve_clipboard(world: &mut World, answer: u8) -> Option<i32> {
    drop(world.get_resource::<WindowInputFrames>()?);
    let commands = std::mem::take(&mut world.get_resource_mut::<WindowCommands>()?.queue);
    let mut clipboard = world.remove_resource::<FixtureClipboard>().unwrap_or_default();
    let mut taken = 0;
    for command in commands {
        let (id, request, written) = match command {
            WindowCommand::ReadClipboardText { id, request } => (id, request, None),
            WindowCommand::WriteClipboardText { id, request, text } => (id, request, Some(text)),
            _ => continue,
        };
        taken += 1;
        let kind = if answer == LOSE_FOCUS {
            WindowEventKind::Focused(false)
        } else {
            let outcome = match written {
                _ if answer == REFUSE => WindowClipboardOutcome::Unavailable,
                Some(text) => {
                    clipboard.0 = Some(text);
                    WindowClipboardOutcome::Written
                }
                None => clipboard
                    .0
                    .clone()
                    .map_or(WindowClipboardOutcome::Empty, WindowClipboardOutcome::Text),
            };
            WindowEventKind::Clipboard(WindowClipboardResult { request, outcome })
        };
        world
            .resource_mut::<WindowInputFrames>()
            .ingest(&WindowEvent { id, kind });
    }
    world.insert_resource(clipboard);
    Some(taken)
}

#[derive(Default)]
struct FixtureTakenDialogs(BTreeMap<WindowId, WindowFileDialogId>);

impl Resource for FixtureTakenDialogs {}

const DIALOG_DISMISS: u8 = 0;
const DIALOG_SELECT_PATHS: u8 = 1;
const DIALOG_UNAVAILABLE: u8 = 2;
const DIALOG_CLOSE_WINDOW: u8 = 3;
const DIALOG_INVALID_UTF8: u8 = 4;

/// Enable or disable native file dialogs in the pinned test world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_enable_file_dialogs(enabled: u8) -> u8 {
    acacia_ffi_abi::guard(|| {
        let updated = write_world(|world| {
            ensure_window_resources(world);
            if world.get_resource::<WindowFileDialogs>().is_none() {
                world.insert_resource(WindowFileDialogs::default());
            }
            world.resource_mut::<WindowFileDialogs>().set_native(enabled != 0);
        });
        if updated.is_none() {
            set_last_error("no world pointer set");
        }
        u8::from(updated.is_some())
    })
}

/// Answer the open file dialog on `window_id` in the pinned test world:
/// 0 = dismiss, 1 = select length-prefixed UTF-8 paths in `payload_ptr/len`,
/// 2 = unavailable error, 3 = close window, 4 = include a non-UTF-8 path.
///
/// # Safety
///
/// `payload_ptr` must point to `payload_len` readable bytes unless `payload_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_window_backend_answer_file_dialog(
    window_id: u64,
    kind: u8,
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes readable bytes or len 0.
        let payload = match unsafe { slice(payload_ptr, payload_len) } {
            Ok(bytes) => bytes,
            Err(err) => {
                report("payload_ptr", err);
                return -1;
            }
        };
        let target = acacia_core::engine::window_id_from_raw(window_id);
        match write_world(|world| answer_file_dialog(world, target, kind, payload)) {
            Some(Ok(answered)) => i32::from(answered),
            Some(Err(message)) => {
                set_last_error(message);
                -1
            }
            None => {
                set_last_error("no world pointer set");
                -1
            }
        }
    })
}

fn decode_paths(bytes: &[u8]) -> Result<Vec<PathBuf>, &'static str> {
    if bytes.len() < 4 {
        return Err("path payload truncated");
    }
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let mut offset = 4usize;
    let mut paths = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        let end_len = offset.checked_add(4).ok_or("path payload truncated")?;
        let len_bytes = bytes.get(offset..end_len).ok_or("path payload truncated")?;
        let len = u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
        offset = end_len;
        let end = offset.checked_add(len).ok_or("path payload truncated")?;
        let raw = bytes.get(offset..end).ok_or("path payload truncated")?;
        offset = end;
        let text = std::str::from_utf8(raw).map_err(|_| "path payload invalid UTF-8")?;
        paths.push(PathBuf::from(text));
    }
    if offset != bytes.len() {
        return Err("path payload trailing bytes");
    }
    Ok(paths)
}

fn invalid_unicode_path() -> PathBuf {
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(OsString::from_vec(vec![b'/', b'b', b'a', b'd', b'/', 0xff, 0xfe]))
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        PathBuf::from(OsString::from_wide(&[b'C' as u16, b':' as u16, b'\\' as u16, 0xD800]))
    }
}

fn answer_file_dialog(world: &mut World, target: WindowId, kind: u8, payload: &[u8]) -> Result<bool, &'static str> {
    if world.get_resource::<WindowFileDialogs>().is_none() {
        return Ok(false);
    }
    let taken_requests = world.resource_mut::<WindowFileDialogs>().take_requests();
    let mut tracked = world.remove_resource::<FixtureTakenDialogs>().unwrap_or_default();
    for request in taken_requests {
        tracked.0.insert(request.window, request.id);
    }
    if kind == DIALOG_CLOSE_WINDOW {
        tracked.0.remove(&target);
        world.insert_resource(tracked);
        world.resource_mut::<WindowFileDialogs>().remove_window(target);
        if target != PRIMARY_WINDOW_ID
            && let Some(mut windows) = world.get_resource_mut::<Windows>()
        {
            windows.remove(target);
        }
        return Ok(true);
    }
    let Some(id) = tracked.0.remove(&target) else {
        world.insert_resource(tracked);
        return Ok(false);
    };
    world.insert_resource(tracked);
    let result = match kind {
        DIALOG_DISMISS => Ok(None),
        DIALOG_SELECT_PATHS => Ok(Some(decode_paths(payload)?)),
        DIALOG_UNAVAILABLE => Err(WindowFileDialogError::Unavailable(
            "fixture dialog unavailable".to_owned(),
        )),
        DIALOG_INVALID_UTF8 => Ok(Some(vec![PathBuf::from("/valid.txt"), invalid_unicode_path()])),
        _ => return Err("unknown file dialog fixture answer kind"),
    };
    Ok(world.resource_mut::<WindowFileDialogs>().finish(target, id, result))
}

/// Drain `SetKeepScreenAwake` commands from `WindowCommands` and record the
/// platform-applied state (`supported != 0 && keep_awake`) on `Windows` and
/// `WindowState`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_serve_keep_screen_awake(supported: u8) -> i32 {
    acacia_ffi_abi::guard(|| {
        match write_world(|world| {
            let mut handled = Vec::new();
            if let Some(mut cmds) = world.get_resource_mut::<WindowCommands>() {
                cmds.queue.retain(|cmd| match cmd {
                    WindowCommand::SetKeepScreenAwake { id, keep_awake } => {
                        handled.push((*id, *keep_awake));
                        false
                    }
                    _ => true,
                });
            }
            let count = handled.len() as i32;
            for (id, keep_awake) in handled {
                let applied = supported != 0 && keep_awake;
                if let Some(mut windows) = world.get_resource_mut::<Windows>()
                    && let Some(state) = windows.get_mut(id)
                {
                    state.keep_screen_awake = applied;
                }
                if id == PRIMARY_WINDOW_ID
                    && let Some(mut state) = world.get_resource_mut::<WindowState>()
                {
                    state.keep_screen_awake = applied;
                }
            }
            count
        }) {
            Some(count) => count,
            None => {
                set_last_error("no world pointer set");
                -1
            }
        }
    })
}

/// Write to window `id` as a backend does: to its entry in `Windows`, and for
/// the primary window to `WindowState` too.
fn update_window_state(world: &mut World, id: WindowId, update: impl Fn(&mut WindowState)) {
    if let Some(mut windows) = world.get_resource_mut::<Windows>()
        && let Some(state) = windows.get_mut(id)
    {
        update(state);
    }
    if id == PRIMARY_WINDOW_ID
        && let Some(mut state) = world.get_resource_mut::<WindowState>()
    {
        update(&mut state);
    }
}

/// Report a screen for window `window_id` as a phone's backend does: the
/// safe area, `cutout_count` display cutouts, and how the screen is turned,
/// 0 to 3 as `acacia_window_get_orientation_by_id` writes it or 255 for a
/// platform that does not say. Returns 1, or 0 with the last error set for a
/// bad argument or with no world bound.
///
/// # Safety
///
/// `safe_area` must be null or point to a readable safe area, and `cutouts`
/// must point to `cutout_count` readable cutouts unless `cutout_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_window_backend_report_screen(
    window_id: u64,
    safe_area: *const FfiWindowSafeArea,
    cutouts: *const FfiWindowDisplayCutout,
    cutout_count: i32,
    orientation: u8,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes null or a readable safe area.
        let Some(safe_area) = (unsafe { safe_area.as_ref() }) else {
            report("safe_area", ArgError::Null { len: None });
            return 0;
        };
        // SAFETY: Caller passes `cutout_count` readable cutouts or count 0.
        let cutouts = match unsafe { slice(cutouts, cutout_count) } {
            Ok(cutouts) => cutouts,
            Err(err) => {
                report("cutouts", err);
                return 0;
            }
        };
        let reported_orientation = match orientation {
            0 => Some(ScreenOrientation::Portrait),
            1 => Some(ScreenOrientation::PortraitUpsideDown),
            2 => Some(ScreenOrientation::LandscapeLeft),
            3 => Some(ScreenOrientation::LandscapeRight),
            255 => None,
            _ => {
                set_last_error("orientation must be 0 to 3 or 255");
                return 0;
            }
        };
        let display_cutouts: Vec<Rect> = cutouts
            .iter()
            .map(|cutout| acacia_core::engine::rect(cutout.x, cutout.y, cutout.width, cutout.height))
            .collect();
        let reported = write_world(|world| {
            ensure_window_resources(world);
            update_window_state(world, acacia_core::engine::window_id_from_raw(window_id), |state| {
                state.safe_area = WindowSafeArea {
                    top: safe_area.top,
                    right: safe_area.right,
                    bottom: safe_area.bottom,
                    left: safe_area.left,
                };
                state.display_cutouts.clone_from(&display_cutouts);
                state.reported_orientation = reported_orientation;
            });
        });
        if reported.is_none() {
            set_last_error("no world pointer set");
        }
        u8::from(reported.is_some())
    })
}

/// Drain `SetAllowedOrientations` commands from `WindowCommands` and record
/// the platform-applied set on `Windows` and `WindowState`: the set asked for
/// when `supported` is not 0, every orientation otherwise. Returns how many
/// commands it took, or -1 with the last error set when no world is bound.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_serve_allowed_orientations(supported: u8) -> i32 {
    acacia_ffi_abi::guard(|| {
        match write_world(|world| {
            let mut handled = Vec::new();
            if let Some(mut commands) = world.get_resource_mut::<WindowCommands>() {
                commands.queue.retain(|command| match command {
                    WindowCommand::SetAllowedOrientations { id, allowed } => {
                        handled.push((*id, *allowed));
                        false
                    }
                    _ => true,
                });
            }
            let count = handled.len() as i32;
            for (id, allowed) in handled {
                let applied = if supported != 0 {
                    allowed
                } else {
                    ScreenOrientations::ALL
                };
                update_window_state(world, id, |state| state.allowed_orientations = applied);
            }
            count
        }) {
            Some(count) => count,
            None => {
                set_last_error("no world pointer set");
                -1
            }
        }
    })
}

/// Remove `WindowIcons` from the pinned test world so C# tests can verify
/// `Window.SetIcon` behavior when `acacia-rendering` is absent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_window_backend_disable_icon_resolver() -> u8 {
    acacia_ffi_abi::guard(|| {
        let removed = write_world(|world| {
            let _ = world.remove_resource::<WindowIcons>();
        });
        if removed.is_none() {
            set_last_error("no world pointer set");
        }
        u8::from(removed.is_some())
    })
}
