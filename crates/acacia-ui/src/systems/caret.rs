//! The blink of the focused field's caret.
//!
//! The caret is shown for half a second and hidden for half a second, the
//! cycle of Slint's text cursor, and it starts over shown whenever it moves,
//! its field gains focus, or its window comes back to the front. While text is
//! selected no caret is drawn, and a window without focus draws none; neither
//! blinks. Each change asks the host for the one frame it lands on, so a
//! focused field costs two frames a second and a canvas without one costs
//! none.

use acacia_ui_layout::DirtyFlags;

use crate::mounted::MountedUiInstance;

/// How long the caret stays shown, and then hidden, in seconds.
const HALF_CYCLE: f64 = 0.5;

/// How early a frame may come and still make the change it was asked for. A
/// host that wakes on its deadline can read a clock a hair short of it, and
/// that frame should show or hide the caret rather than ask for another.
const EARLY: f64 = 0.001;

/// Where a canvas's caret is in its blink.
#[derive(Clone, Debug, Default)]
pub(crate) struct CaretBlink {
    /// What the blink last started over for.
    watched: Option<Watched>,
    /// When it started over, in frame seconds.
    since: f64,
    /// The field whose caret is off the screen, if one is.
    hidden: Option<u32>,
}

/// What restarts the blink when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Watched {
    node: u32,
    window_focused: bool,
    anchor: usize,
    caret: usize,
    composing: bool,
}

impl CaretBlink {
    /// Whether the caret of `node` is drawn this frame.
    pub(crate) fn shown(&self, node: u32) -> bool {
        self.hidden != Some(node)
    }
}

/// Step `state`'s caret to `now`, in a window that has focus when
/// `window_focused` says so, and say how many seconds remain until it next
/// changes, if it is blinking at all.
pub(crate) fn step(state: &mut MountedUiInstance, window_focused: bool, now: f64) -> Option<f64> {
    let watched = state
        .focused_node
        .filter(|&node| crate::systems::controls::is_text_input(state.view(), node))
        .map(|node| {
            let field = state.text_field(node);
            let selection = field.map(acacia_ui_text::TextFieldState::selection);
            Watched {
                node,
                window_focused,
                anchor: selection.map_or(0, |selection| selection.anchor()),
                caret: selection.map_or(0, |selection| selection.caret()),
                composing: field.is_some_and(acacia_ui_text::TextFieldState::is_composing),
            }
        });
    let blink = &mut state.caret_blink;
    if watched != blink.watched {
        blink.watched = watched;
        blink.since = now;
    }
    let (hidden, wait) = match watched {
        None => (None, None),
        Some(watched) if !watched.window_focused => (Some(watched.node), None),
        // A selection draws no caret and a preedit draws its own, so neither
        // has anything to blink.
        Some(watched) if watched.composing || watched.anchor != watched.caret => (None, None),
        Some(watched) => {
            let elapsed = (now - blink.since).max(0.0);
            let phase = ((elapsed + EARLY) / HALF_CYCLE).floor();
            let off = phase % 2.0 == 1.0;
            (
                off.then_some(watched.node),
                Some((phase + 1.0) * HALF_CYCLE - elapsed),
            )
        }
    };
    let was = std::mem::replace(&mut blink.hidden, hidden);
    if was != hidden {
        for node in [was, hidden].into_iter().flatten() {
            if (node as usize) < state.nodes.len() {
                state.mark_dirty(node, DirtyFlags::PAINT_DIRTY);
            }
        }
    }
    wait
}
