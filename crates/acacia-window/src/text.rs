//! Per-window committed text and IME composition.
//!
//! The platform reports text apart from key edges. A printable keystroke or an
//! input-method commit produces committed text; an open composition produces an
//! uncommitted preedit that belongs to no value until the platform commits it.
//! Both are per-window facts and live in that window's
//! [`WindowInputFrame`](crate::WindowInputFrame) next to its pointer and key
//! facts, so every window -- not just the primary one -- keeps its own text.

/// One text fact the platform reported for a window inside a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowTextEvent {
    /// The platform opened a composition. Nothing is committed yet.
    CompositionStarted,
    /// The uncommitted preedit changed. `selection` is a byte range inside
    /// `text`, exactly as the platform reported it.
    CompositionUpdated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    /// Text the platform committed to the window.
    Committed(String),
    /// The composition ended. Any preedit it still held is gone and was never
    /// committed.
    CompositionEnded,
}

/// The uncommitted composition a window currently holds.
///
/// This survives across frames: the platform opens a composition, refines its
/// preedit over several frames, and only then commits or ends it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WindowComposition {
    active: bool,
    preedit: String,
    selection: Option<(usize, usize)>,
}

impl WindowComposition {
    /// Whether the platform holds a composition open on this window.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Uncommitted text the platform is still composing. It is never part of a
    /// committed value.
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// Byte range the platform selected inside the preedit.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }
}

/// Rectangle the platform places its candidate window against, in physical
/// window pixels.
///
/// Converting a caret from logical coordinates is the consumer's job: it knows
/// the target window's scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowCandidateArea {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One window's text facts.
///
/// `composition` is retained across frames; `committed` and `events` describe
/// only the current frame and are dropped by [`WindowTextInput::begin_frame`].
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct WindowTextInput {
    composition: WindowComposition,
    committed: String,
    events: Vec<WindowTextEvent>,
}

impl WindowTextInput {
    pub(crate) fn composition(&self) -> &WindowComposition {
        &self.composition
    }

    pub(crate) fn committed(&self) -> &str {
        &self.committed
    }

    pub(crate) fn events(&self) -> &[WindowTextEvent] {
        &self.events
    }

    /// Drop the previous frame's text, keeping the open composition.
    pub(crate) fn begin_frame(&mut self) {
        self.committed.clear();
        self.events.clear();
    }

    pub(crate) fn ingest(&mut self, event: &WindowTextEvent) {
        match event {
            WindowTextEvent::CompositionStarted => self.composition.active = true,
            WindowTextEvent::CompositionUpdated { text, selection } => {
                self.composition.active = true;
                self.composition.preedit.clone_from(text);
                self.composition.selection = *selection;
            }
            WindowTextEvent::Committed(text) => {
                // A commit consumes the preedit it was composed from, but the
                // platform keeps the composition open for the next one.
                self.committed.push_str(text);
                self.composition.preedit.clear();
                self.composition.selection = None;
            }
            WindowTextEvent::CompositionEnded => self.composition = WindowComposition::default(),
        }
        self.events.push(event.clone());
    }

    /// Drop the composition the window still held. Focus left, so its preedit
    /// is gone uncommitted and consumers hear the same end the platform would
    /// have reported. Text committed earlier in the frame stays committed.
    pub(crate) fn lose_focus(&mut self) {
        if self.composition == WindowComposition::default() {
            return;
        }
        self.composition = WindowComposition::default();
        self.events.push(WindowTextEvent::CompositionEnded);
    }
}

#[cfg(test)]
#[path = "tests/text/mod.rs"]
mod tests;
