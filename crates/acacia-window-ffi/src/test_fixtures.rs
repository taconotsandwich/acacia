//! Native half of the managed window clipboard tests: a stand-in for the
//! window backend, which answers the clipboard commands C# queued. Built only
//! with `test-fixtures`, which `.config/just/managed-native-ffi` turns on
//! through `acacia-runtime`, so no shipped runtime exports it.

use acacia_ecs::{Resource, World};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_window::{
    WindowClipboardOutcome, WindowClipboardResult, WindowCommand, WindowCommands, WindowEvent, WindowEventKind,
    WindowInputFrames,
};

use super::ensure_window_resources;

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
