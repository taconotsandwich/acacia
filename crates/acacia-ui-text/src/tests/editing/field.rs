use super::*;

/// A field driven the way a caller drives one: the value lives outside the
/// state, so every operation is answered with what to write back, and the test
/// writes it back.
struct Field {
    value: String,
    state: TextFieldState,
    policy: TextFieldPolicy,
}

impl Field {
    /// A field holding `value` with its caret after it, which is where seating
    /// a value leaves it.
    fn new(value: &str) -> Self {
        let mut state = TextFieldState::default();
        state.seat_after(value);
        Self {
            value: value.to_owned(),
            state,
            policy: TextFieldPolicy::default(),
        }
    }

    fn read_only(mut self) -> Self {
        self.policy.read_only = true;
        self
    }

    fn secret(mut self) -> Self {
        self.policy.secret = true;
        self
    }

    fn apply(&mut self, op: TextFieldOp<'_>) -> TextFieldChange {
        let change = self.state.apply(&self.value, self.policy, op);
        if let Some(value) = change.value.clone() {
            self.value = value;
        }
        change
    }

    /// Type `text` one character at a time, the way committed characters
    /// arrive.
    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            self.apply(TextFieldOp::Commit(character.encode_utf8(&mut [0; 4])));
        }
    }

    fn select(&mut self, range: std::ops::Range<usize>) {
        self.apply(TextFieldOp::Place {
            offset: range.start,
            affinity: TextAffinity::Downstream,
            extend: false,
        });
        self.apply(TextFieldOp::Place {
            offset: range.end,
            affinity: TextAffinity::Downstream,
            extend: true,
        });
    }

    fn compose(&mut self, preedit: &str, clause: Option<(usize, usize)>) -> TextFieldChange {
        let composition = TextComposition::new(preedit, clause);
        self.apply(TextFieldOp::Compose(Some(&composition)))
    }
}

#[test]
fn a_run_of_typing_steps_back_as_one_transaction() {
    let mut field = Field::new("");
    field.type_text("abc");
    assert_eq!(field.value, "abc");
    assert_eq!(field.state.selection().caret(), 3);

    let change = field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(field.value, "", "one step takes back the whole run");
    assert!(change.selection_moved);

    field.apply(TextFieldOp::History(HistoryStep::Forward));
    assert_eq!(field.value, "abc", "and one step forward returns it");
}

#[test]
fn an_open_composition_owns_the_field_until_it_ends() {
    let mut field = Field::new("ab");
    field.select(0..2);
    let opened = field.compose("に", None);
    assert!(opened.composition_moved);
    assert!(field.state.is_composing());

    // Everything that names a position in committed text waits: what the field
    // displays while composing is not what it holds.
    for op in [
        TextFieldOp::Keys(keys(&["backspace"])),
        TextFieldOp::Clipboard(ClipboardAction::Cut),
        TextFieldOp::History(HistoryStep::Back),
        TextFieldOp::SelectAll,
    ] {
        assert_eq!(
            field.apply(op),
            TextFieldChange::default(),
            "{op:?} should wait for the composition to end"
        );
    }
    assert_eq!(field.value, "ab");
    assert_eq!(field.state.selection().range(), 0..2);
}

#[test]
fn text_that_ends_a_composition_steps_back_as_one_word() {
    let mut field = Field::new("");
    field.compose("にほん", None);
    let committed = field.apply(TextFieldOp::Commit("日本"));
    assert_eq!(field.value, "日本");
    assert!(
        committed.composition_moved,
        "committing the word ends the composition"
    );
    assert!(!field.state.is_composing());

    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(
        field.value, "",
        "an input method's word is one edit however many characters it carries"
    );
}

#[test]
fn a_composing_field_displays_its_preedit_over_what_was_selected() {
    let mut field = Field::new("hello");
    field.select(1..3);
    field.compose("EL", Some((0, 1)));
    let composition = field.state.composition().expect("an open composition");
    let start = field.state.selection().range().start;

    assert_eq!(composition.display_text(&field.value, 1..3), "hELlo");
    assert_eq!(composition.display_range(start), 1..3);
    assert_eq!(composition.display_clause(start), Some(1..2));
    assert_eq!(
        composition.display_caret(start),
        2,
        "the caret stands where the input method put it inside its own preedit"
    );
    assert_eq!(field.state.preedit(), "EL");
}

#[test]
fn a_read_only_field_navigates_but_never_changes() {
    let mut field = Field::new("abc").read_only();
    let change = field.apply(TextFieldOp::Keys(keys(&["left"])));
    assert_eq!(field.value, "abc");
    assert_eq!(field.state.selection().caret(), 2, "the caret still moves");
    assert!(change.value.is_none());

    field.apply(TextFieldOp::Keys(keys(&["backspace"])));
    field.apply(TextFieldOp::Commit("z"));
    field.select(0..3);
    field.apply(TextFieldOp::Clipboard(ClipboardAction::Paste("zz")));
    assert_eq!(field.value, "abc", "and nothing it holds is edited");
    assert!(
        field
            .apply(TextFieldOp::History(HistoryStep::Back))
            .value
            .is_none(),
        "a field that was never edited has nothing to step back to"
    );
}

#[test]
fn a_read_only_field_still_hands_over_what_it_has_selected() {
    let mut field = Field::new("abc").read_only();
    field.select(0..2);
    let change = field.apply(TextFieldOp::Clipboard(ClipboardAction::Copy));
    assert_eq!(change.copied.as_deref(), Some("ab"));
    assert_eq!(field.value, "abc");
}

#[test]
fn a_secret_field_hands_nothing_over_and_a_refused_cut_removes_nothing() {
    let mut field = Field::new("hunter2").secret();
    field.select(0..7);
    let copied = field.apply(TextFieldOp::Clipboard(ClipboardAction::Copy));
    assert!(copied.copied.is_none());

    let cut = field.apply(TextFieldOp::Clipboard(ClipboardAction::Cut));
    assert!(cut.copied.is_none());
    assert_eq!(
        field.value, "hunter2",
        "a cut that hands nothing over removes nothing either"
    );

    // A secret can still be replaced; what is refused is handing the old one
    // out.
    field.apply(TextFieldOp::Clipboard(ClipboardAction::Paste("letmein")));
    assert_eq!(field.value, "letmein");
}

#[test]
fn a_paste_arrives_whole_and_steps_back_whole() {
    let mut field = Field::new("ac");
    field.apply(TextFieldOp::Place {
        offset: 1,
        affinity: TextAffinity::Downstream,
        extend: false,
    });
    field.apply(TextFieldOp::Clipboard(ClipboardAction::Paste("bbb")));
    assert_eq!(field.value, "abbbc");
    assert_eq!(field.state.selection().caret(), 4);

    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(field.value, "ac", "one step takes back the whole paste");
}

#[test]
fn selecting_everything_and_typing_replaces_it_in_one_step() {
    let mut field = Field::new("abc");
    let selected = field.apply(TextFieldOp::SelectAll);
    assert!(selected.selection_moved);
    assert_eq!(field.state.selection().range(), 0..3);

    field.type_text("xy");
    assert_eq!(field.value, "xy");
    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(
        field.value, "x",
        "the typing that followed joins nothing, because what it followed arrived whole"
    );
    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(
        field.value, "abc",
        "and replacing a range is one act of its own"
    );
}

#[test]
fn placing_the_caret_snaps_to_a_grapheme_boundary() {
    let mut field = Field::new("é");
    field.apply(TextFieldOp::Place {
        offset: 1,
        affinity: TextAffinity::Downstream,
        extend: false,
    });
    assert_eq!(
        field.state.selection().caret(),
        0,
        "a byte inside a character names the boundary before it"
    );
}

#[test]
fn blur_clears_the_selection_and_keeps_what_can_be_stepped_back() {
    let mut field = Field::new("");
    field.type_text("ab");
    field.compose("c", None);
    let change = field.state.blur();
    assert!(change.selection_moved && change.composition_moved);
    assert!(!field.state.is_composing());
    assert_eq!(field.state.selection(), TextSelection::default());

    // The run of typing ended with the focus, so what is typed next is a
    // transaction of its own -- and the run before it is still there.
    field.state.seat_after(&field.value);
    field.type_text("c");
    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(field.value, "ab");
    field.apply(TextFieldOp::History(HistoryStep::Back));
    assert_eq!(field.value, "");
}

#[test]
fn a_field_set_aside_keeps_its_selection_for_when_focus_comes_back() {
    let mut field = Field::new("hello");
    field.select(1..4);
    field.compose("x", None);

    let change = field.state.set_aside();
    assert!(change.composition_moved && !change.selection_moved);
    assert!(!field.state.is_composing());
    let kept = TextSelection::new(1, 4, TextAffinity::Downstream);
    assert_eq!(field.state.selection(), kept);

    assert_eq!(field.state.resume(&field.value), TextFieldChange::default());
    assert_eq!(field.state.selection(), kept);
}

#[test]
fn a_field_resumed_over_rewritten_text_keeps_its_selection_inside_it() {
    let mut field = Field::new("hello");
    field.select(1..4);
    field.state.set_aside();

    // A script wrote a shorter value while the field was set aside.
    let change = field.state.resume("he");
    assert!(change.selection_moved);
    assert_eq!(
        field.state.selection(),
        TextSelection::new(1, 2, TextAffinity::Downstream)
    );
}

#[test]
fn a_composition_that_ends_without_committing_leaves_the_value_alone() {
    let mut field = Field::new("ab");
    field.compose("c", None);
    let ended = field.apply(TextFieldOp::Compose(None));
    assert!(ended.composition_moved);
    assert_eq!(field.value, "ab");
    assert_eq!(field.state.preedit(), "");
    assert_eq!(
        field.apply(TextFieldOp::Compose(None)),
        TextFieldChange::default(),
        "ending a composition that is not open costs the frame nothing"
    );
}
