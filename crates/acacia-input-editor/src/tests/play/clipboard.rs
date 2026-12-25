//! A game in Play has no clipboard of its own, so a script that asks for one
//! is told so instead of being left waiting.

use acacia_editor_runtime::test_support::two_root_world;
use acacia_window::engine::{read_window_clipboard_text, write_window_clipboard_text};
use acacia_window::{PRIMARY_WINDOW_ID, WindowError};

use super::*;

#[test]
fn a_clipboard_task_in_play_ends_as_unavailable_in_the_next_frame() {
    crate::initialize_editor_registry();
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    backend.step(1).unwrap();

    let world = backend.play_session_mut().unwrap().world_mut();
    let read = read_window_clipboard_text(world, PRIMARY_WINDOW_ID).expect("a game in Play has a window");
    let write = write_window_clipboard_text(world, PRIMARY_WINDOW_ID, "cut".to_owned()).expect("its window");
    backend.step(1).unwrap();
    assert!(!read.is_done(), "the request is taken at the end of its own frame");

    backend.step(1).unwrap();
    assert_eq!(read.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));
    assert_eq!(write.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));
}
