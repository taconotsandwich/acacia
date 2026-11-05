//! One text field's state, and the one reducer that changes it.
//!
//! Every editable control -- whatever tag it was authored with -- holds the
//! same three things beside its value: what it has selected, what an input
//! method is composing into it, and what it can be stepped back through. They
//! are one state here rather than three books kept beside each other, because
//! they are read together on every frame and every rule that relates them (a
//! composition owns the caret, a step back is not itself an edit, a run of
//! typing ends where focus leaves) has to be stated exactly once to be true
//! everywhere.
//!
//! The value itself is not here. A field's text belongs to the document that
//! holds it, so [`TextFieldState::apply`] is handed the current value and
//! reports the new one; the caller writes it back where it lives. That is what
//! lets the same reducer serve a mounted DOM node, an editor inspector row, and
//! a test with a `String`.

use crate::TextAffinity;

use super::{
    ClipboardAction, TextEditHistory, TextEditKeys, TextEditKind, TextEditSnapshot,
    TextFieldPolicy, TextSelection, apply_clipboard_action, apply_text_edit,
    clamp_grapheme_boundary,
};

/// The uncommitted text an input method is composing into a field.
///
/// It is kept apart from the value on purpose: preedit is a proposal, and a
/// proposal that reached the value would be read back by scripts, recorded in
/// the history and reported as a change the person never made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextComposition {
    /// The characters being composed.
    pub preedit: String,
    /// The clause the input method has selected inside its own preedit, as
    /// byte positions in it, or `None` while it has selected nothing.
    pub selection: Option<(usize, usize)>,
}

impl TextComposition {
    /// The composition an input method reports, with its clause snapped to
    /// grapheme boundaries of the preedit it indexes.
    pub fn new(preedit: impl Into<String>, selection: Option<(usize, usize)>) -> Self {
        let preedit = preedit.into();
        let selection = selection.map(|(start, end)| {
            (
                clamp_grapheme_boundary(&preedit, start),
                clamp_grapheme_boundary(&preedit, end),
            )
        });
        Self { preedit, selection }
    }

    /// `committed` with the preedit standing in for `replaced`, which is the
    /// range the field had selected when the composition opened.
    pub fn display_text(&self, committed: &str, replaced: std::ops::Range<usize>) -> String {
        let (start, end) = Self::bounds(committed, replaced);
        let mut display = String::with_capacity(committed.len() + self.preedit.len());
        display.push_str(&committed[..start]);
        display.push_str(&self.preedit);
        display.push_str(&committed[end..]);
        display
    }

    /// Where the caret stands in the displayed text: inside the preedit where
    /// the input method put it, and at its end while it has put it nowhere.
    pub fn display_caret(&self, start: usize) -> usize {
        start + self.selection.map_or(self.preedit.len(), |(_, end)| end)
    }

    /// The preedit's own bytes in the displayed text, which is what the field
    /// underlines to show that they are not committed.
    pub fn display_range(&self, start: usize) -> std::ops::Range<usize> {
        start..start + self.preedit.len()
    }

    /// The clause the input method has selected inside its preedit, in the
    /// displayed text's coordinates, or `None` while it has selected nothing.
    pub fn display_clause(&self, start: usize) -> Option<std::ops::Range<usize>> {
        let (from, to) = self.selection?;
        (from < to).then(|| start + from..start + to)
    }

    /// `replaced` moved onto grapheme boundaries of the text it indexes, so a
    /// value that changed under an open composition cannot split a character.
    fn bounds(committed: &str, replaced: std::ops::Range<usize>) -> (usize, usize) {
        let start = clamp_grapheme_boundary(committed, replaced.start);
        let end = clamp_grapheme_boundary(committed, replaced.end.max(start));
        (start, end)
    }
}

/// Which way through its own history one step takes a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryStep {
    /// Back to the state before the last transaction.
    Back,
    /// Forward again to a state a step back left behind.
    Forward,
}

/// One thing asked of a field.
///
/// Each is what some part of a frame *meant*, not what produced it: a key map,
/// a platform event and a script call that all mean "insert these characters"
/// arrive as the same [`TextFieldOp::Commit`] and are answered the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldOp<'a> {
    /// Navigate or delete with this frame's editing keys.
    Keys(TextEditKeys),
    /// Insert committed characters, replacing whatever is selected. Text that
    /// arrives while composing is the composition's own result.
    Commit(&'a str),
    /// Set the open composition, or end it with `None`.
    Compose(Option<&'a TextComposition>),
    /// Copy, cut or paste.
    Clipboard(ClipboardAction<'a>),
    /// One transaction back or forward.
    History(HistoryStep),
    /// Seat the caret at a byte position in the value, keeping the anchor when
    /// `extend` is set.
    Place {
        offset: usize,
        affinity: TextAffinity,
        extend: bool,
    },
    /// Select the whole value.
    SelectAll,
}

/// What one operation did to a field.
///
/// Nothing here is applied for the caller: the value has to be written where it
/// lives, and what the change costs the frame is the caller's to spend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFieldChange {
    /// The value the field now holds, when the operation changed it.
    pub value: Option<String>,
    /// Text to hand to the platform clipboard, when the operation gave any up.
    pub copied: Option<String>,
    /// Whether the caret or the selected range moved.
    pub selection_moved: bool,
    /// Whether the open composition started, changed or ended.
    pub composition_moved: bool,
}

/// Everything an editable control holds besides its value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFieldState {
    selection: TextSelection,
    composition: Option<TextComposition>,
    history: TextEditHistory,
}

impl TextFieldState {
    /// What the field has selected, and where its caret is.
    pub fn selection(&self) -> TextSelection {
        self.selection
    }

    /// The composition open on this field, if one is.
    pub fn composition(&self) -> Option<&TextComposition> {
        self.composition.as_ref()
    }

    /// Whether an input method is composing into this field. While it is, the
    /// composition owns the field's display and its caret, so everything else
    /// asked of the field waits for it to end.
    pub fn is_composing(&self) -> bool {
        self.composition.is_some()
    }

    /// The preedit being composed, or `""` when nothing is.
    pub fn preedit(&self) -> &str {
        self.composition
            .as_ref()
            .map_or("", |active| active.preedit.as_str())
    }

    /// End the open run of typing, so what is typed next is a transaction of
    /// its own. Focus leaving a field ends what was being typed into it.
    pub fn seal(&mut self) {
        self.history.seal();
    }

    /// Give up focus: the run of typing ends, nothing stays selected, and any
    /// composition is abandoned. The history survives, because a field focused
    /// again is the same field.
    ///
    /// Reports what the caller has to repair, which is the same report an
    /// operation makes.
    pub fn blur(&mut self) -> TextFieldChange {
        let mut change = self.set_aside();
        change.selection_moved = std::mem::take(&mut self.selection) != TextSelection::default();
        change
    }

    /// Give up focus until it is handed back: the run of typing ends and any
    /// composition is abandoned, as [`Self::blur`] does, but the selection and
    /// caret stay for [`Self::resume`]. Slint's text input keeps both through
    /// focus a popup takes and gives back.
    pub fn set_aside(&mut self) -> TextFieldChange {
        self.seal();
        TextFieldChange {
            composition_moved: self.composition.take().is_some(),
            ..TextFieldChange::default()
        }
    }

    /// Take focus back after [`Self::set_aside`], with the selection and caret
    /// where they were inside `value`, which may have been rewritten while the
    /// field was set aside.
    pub fn resume(&mut self, value: &str) -> TextFieldChange {
        let kept = self.selection.clamped(value);
        TextFieldChange {
            selection_moved: std::mem::replace(&mut self.selection, kept) != kept,
            ..TextFieldChange::default()
        }
    }

    /// Seat the caret after a value the field did not edit for itself: text
    /// written by a script or by the platform lands whole, with the caret after
    /// it and nothing selected.
    pub fn seat_after(&mut self, value: &str) {
        self.selection = TextSelection::collapsed(value.len());
    }

    /// Apply one operation to a field currently holding `value` under `policy`.
    pub fn apply(
        &mut self,
        value: &str,
        policy: TextFieldPolicy,
        op: TextFieldOp<'_>,
    ) -> TextFieldChange {
        match op {
            TextFieldOp::Compose(composition) => self.compose(composition),
            // An open composition owns the field until it ends: what is
            // displayed is not what is committed, so a position in it names
            // nothing the selection, the clipboard or the history can hold.
            _ if self.is_composing() && !matches!(op, TextFieldOp::Commit(_)) => {
                TextFieldChange::default()
            }
            TextFieldOp::Keys(keys) => self.keys(value, policy, keys),
            TextFieldOp::Commit(text) => self.commit_text(value, policy, text),
            TextFieldOp::Clipboard(action) => self.clipboard(value, policy, action),
            TextFieldOp::History(_) if policy.read_only => TextFieldChange::default(),
            TextFieldOp::History(step) => self.step(value, step),
            TextFieldOp::Place {
                offset,
                affinity,
                extend,
            } => {
                let mut selection = self.selection.clamped(value);
                selection.place(clamp_grapheme_boundary(value, offset), affinity, extend);
                self.seat(selection)
            }
            TextFieldOp::SelectAll => {
                self.seat(TextSelection::new(0, value.len(), TextAffinity::Downstream))
            }
        }
    }

    /// Navigate or delete with this frame's keys.
    fn keys(
        &mut self,
        value: &str,
        policy: TextFieldPolicy,
        keys: TextEditKeys,
    ) -> TextFieldChange {
        if !keys.any() {
            return TextFieldChange::default();
        }
        // Removing a range is one edit however it was selected; removing what
        // nothing selected is a keystroke, and joins the keystrokes around it.
        let kind = self.kind_or_atomic(TextEditKind::Deleting);
        let (text, selection) = apply_text_edit(value, self.selection, "", keys, policy);
        self.commit(value, text, selection, kind)
    }

    /// Insert committed characters.
    fn commit_text(&mut self, value: &str, policy: TextFieldPolicy, text: &str) -> TextFieldChange {
        // Text that ends a composition is the input method's word rather than a
        // keystroke: one edit, however many characters it carries.
        let kind = if self.is_composing() {
            TextEditKind::Atomic
        } else {
            self.kind_or_atomic(TextEditKind::Typing)
        };
        let ended = self.composition.take().is_some();
        let (new_text, selection) =
            apply_text_edit(value, self.selection, text, TextEditKeys::default(), policy);
        TextFieldChange {
            composition_moved: ended,
            ..self.commit(value, new_text, selection, kind)
        }
    }

    /// Run one clipboard exchange.
    fn clipboard(
        &mut self,
        value: &str,
        policy: TextFieldPolicy,
        action: ClipboardAction<'_>,
    ) -> TextFieldChange {
        let outcome = apply_clipboard_action(value, self.selection, policy, action);
        let copied = outcome.copied;
        let Some((text, selection)) = outcome.edited else {
            return TextFieldChange {
                copied,
                ..TextFieldChange::default()
            };
        };
        // What arrives from the clipboard arrives whole and steps back whole.
        TextFieldChange {
            copied,
            ..self.commit(value, text, selection, TextEditKind::Atomic)
        }
    }

    /// Take the field one transaction back or forward.
    fn step(&mut self, value: &str, step: HistoryStep) -> TextFieldChange {
        let current = TextEditSnapshot::new(value, self.selection);
        let restored = match step {
            HistoryStep::Back => self.history.undo(current),
            HistoryStep::Forward => self.history.redo(current),
        };
        let Some(restored) = restored else {
            return TextFieldChange::default();
        };
        // Written straight back: a step through the history is not itself an
        // edit to be recorded, or stepping back could never reach anything.
        self.selection = restored.selection.clamped(&restored.text);
        TextFieldChange {
            selection_moved: true,
            value: (restored.text != value).then_some(restored.text),
            ..TextFieldChange::default()
        }
    }

    /// Open, replace or end the composition.
    fn compose(&mut self, composition: Option<&TextComposition>) -> TextFieldChange {
        let ended = match composition {
            Some(next) if self.composition.as_ref() == Some(next) => return Default::default(),
            Some(next) => self.composition.replace(next.clone()).is_some(),
            None => self.composition.take().is_some(),
        };
        TextFieldChange {
            composition_moved: ended || composition.is_some(),
            ..TextFieldChange::default()
        }
    }

    /// Store an edit's result, recording the state it replaced.
    fn commit(
        &mut self,
        value: &str,
        text: String,
        selection: TextSelection,
        kind: TextEditKind,
    ) -> TextFieldChange {
        if text != value {
            let before = TextEditSnapshot::new(value, self.selection);
            self.history.record(&before, selection.caret(), kind);
            self.selection = selection;
            return TextFieldChange {
                value: Some(text),
                selection_moved: true,
                ..TextFieldChange::default()
            };
        }
        self.seat(selection)
    }

    /// Move the caret without touching the value.
    fn seat(&mut self, selection: TextSelection) -> TextFieldChange {
        if selection == self.selection {
            return TextFieldChange::default();
        }
        self.selection = selection;
        TextFieldChange {
            selection_moved: true,
            ..TextFieldChange::default()
        }
    }

    /// `kind` when the field has nothing selected, and one atomic edit when it
    /// has: replacing a range is a single act whatever key asked for it.
    fn kind_or_atomic(&self, kind: TextEditKind) -> TextEditKind {
        if self.selection.is_empty() {
            kind
        } else {
            TextEditKind::Atomic
        }
    }
}
