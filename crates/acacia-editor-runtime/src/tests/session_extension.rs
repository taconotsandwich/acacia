//! Which of the packages a session links an input reaches.

use std::cell::RefCell;

use acacia_editor_play::PlayInput;

use crate::session::PlaySession;
use crate::session_extension::PlaySessionExtension;

use super::*;

/// Text both packages below take, which no other test sends.
const SHARED_TEXT: &str = "text two packages take";

thread_local! {
    /// The packages this thread's sessions gave an input to, in order.
    static TAKEN: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// A package that takes a freed cursor and [`SHARED_TEXT`].
struct Holder(&'static str);

const FIRST: &'static dyn PlaySessionExtension = &Holder("first");
const SECOND: &'static dyn PlaySessionExtension = &Holder("second");

impl PlaySessionExtension for Holder {
    fn send_input(&self, _session: &mut PlaySession, input: &PlayInput) -> Option<Result<(), PlayError>> {
        let takes = match input {
            PlayInput::FreeCursor => true,
            PlayInput::Text(text) => text == SHARED_TEXT,
            _ => false,
        };
        takes.then(|| {
            TAKEN.with_borrow_mut(|taken| taken.push(self.0));
            Ok(())
        })
    }
}

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(FIRST);
    registry.add(SECOND);
}

/// A game's cursor is held by more than one package, so freeing it reaches
/// all of them, while any other input goes to the first that takes it.
#[test]
fn a_freed_cursor_reaches_every_package_and_other_input_one() {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();

    backend.send_input(PlayInput::Text(SHARED_TEXT.to_owned())).unwrap();
    assert_eq!(TAKEN.take(), ["first"]);

    backend.send_input(PlayInput::FreeCursor).unwrap();
    assert_eq!(TAKEN.take(), ["first", "second"]);
    backend.exit().unwrap();
}
