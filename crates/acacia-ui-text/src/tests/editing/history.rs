use super::*;

/// A snapshot of `text` with the caret at its end, which is where typing leaves
/// it.
fn state(text: &str) -> TextEditSnapshot {
    TextEditSnapshot::new(text, caret(text.len()))
}

/// Type `typed` at the end of `history`'s current text, one character per edit,
/// answering the text each edit left behind.
fn type_run(history: &mut TextEditHistory, start: &str, typed: &str) -> String {
    let mut text = start.to_owned();
    for ch in typed.chars() {
        let before = state(&text);
        text.push(ch);
        history.record(&before, text.len(), TextEditKind::Typing);
    }
    text
}

#[test]
fn a_run_of_typing_is_one_transaction() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "abc");
    assert_eq!(text, "abc");

    let back = history.undo(state(&text)).expect("something to undo");
    assert_eq!(
        back.text, "",
        "one step takes back everything that was typed"
    );
    assert!(
        !history.can_undo(),
        "and there was only the one transaction"
    );
}

#[test]
fn a_caret_that_moved_between_keystrokes_splits_the_run() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "ab");

    // A click put the caret at the front; the next character continues nothing.
    let before = TextEditSnapshot::new(&text, caret(0));
    history.record(&before, 1, TextEditKind::Typing);
    let text = format!("z{text}");

    assert_eq!(
        history.undo(state(&text)).expect("the second run").text,
        "ab"
    );
    assert_eq!(history.undo(state("ab")).expect("the first run").text, "");
}

#[test]
fn deleting_coalesces_on_its_own_and_never_with_typing() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "abcd");

    let mut text = text;
    for _ in 0..2 {
        let before = state(&text);
        text.pop();
        history.record(&before, text.len(), TextEditKind::Deleting);
    }
    assert_eq!(text, "ab");

    assert_eq!(
        history.undo(state(&text)).expect("the deletions").text,
        "abcd",
        "both backspaces come back together"
    );
    assert_eq!(
        history.undo(state("abcd")).expect("the typing").text,
        "",
        "and the typing before them is its own transaction"
    );
}

#[test]
fn an_atomic_edit_stands_alone_between_two_runs_of_typing() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "ab");

    let before = state(&text);
    let pasted = format!("{text}XY");
    history.record(&before, pasted.len(), TextEditKind::Atomic);
    let text = type_run(&mut history, &pasted, "c");

    assert_eq!(text, "abXYc");
    assert_eq!(history.undo(state(&text)).expect("the typing").text, "abXY");
    assert_eq!(history.undo(state("abXY")).expect("the paste").text, "ab");
    assert_eq!(history.undo(state("ab")).expect("the typing").text, "");
    assert!(!history.can_undo());
}

#[test]
fn two_atomic_edits_never_join_each_other() {
    let mut history = TextEditHistory::default();
    history.record(&state(""), 1, TextEditKind::Atomic);
    history.record(&state("X"), 2, TextEditKind::Atomic);

    assert_eq!(history.undo(state("XY")).expect("the second").text, "X");
    assert_eq!(history.undo(state("X")).expect("the first").text, "");
}

#[test]
fn a_step_back_and_forward_restores_the_selection_with_the_text() {
    let mut history = TextEditHistory::default();
    let before = TextEditSnapshot::new("abcd", TextSelection::new(1, 3, TextAffinity::Downstream));
    history.record(&before, 2, TextEditKind::Atomic);
    let after = TextEditSnapshot::new("aXd", caret(2));

    let back = history.undo(after.clone()).expect("something to undo");
    assert_eq!(back, before, "what was selected is part of the state");
    assert_eq!(history.redo(back).expect("a way forward"), after);
    assert!(!history.can_redo(), "and only the one way forward");
}

#[test]
fn editing_after_a_step_back_abandons_the_way_forward() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "ab");
    let back = history.undo(state(&text)).expect("something to undo");
    assert!(history.can_redo());

    type_run(&mut history, &back.text, "z");
    assert!(
        !history.can_redo(),
        "the state that was undone is no longer reachable"
    );
}

#[test]
fn a_step_back_ends_the_open_run() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "ab");
    let back = history.undo(state(&text)).expect("something to undo");

    // Typing again from the same caret must not be folded into the run that
    // was just taken back.
    let text = type_run(&mut history, &back.text, "z");
    assert_eq!(history.undo(state(&text)).expect("the new typing").text, "");
}

#[test]
fn sealing_ends_the_run_the_way_losing_focus_does() {
    let mut history = TextEditHistory::default();
    let text = type_run(&mut history, "", "ab");
    history.seal();
    let text = type_run(&mut history, &text, "c");

    assert_eq!(
        history.undo(state(&text)).expect("after the seal").text,
        "ab"
    );
    assert_eq!(history.undo(state("ab")).expect("before it").text, "");
}

#[test]
fn the_history_is_bounded_and_forgets_the_oldest_transactions() {
    let mut history = TextEditHistory::with_depth(2);
    for step in 0..4 {
        history.record(&state(&"x".repeat(step)), step + 1, TextEditKind::Atomic);
    }

    assert_eq!(history.undo(state("xxxx")).expect("one").text, "xxx");
    assert_eq!(history.undo(state("xxx")).expect("two").text, "xx");
    assert!(
        !history.can_undo(),
        "only the last two transactions are kept"
    );
}

#[test]
fn a_history_with_no_depth_keeps_nothing() {
    let mut history = TextEditHistory::with_depth(0);
    history.record(&state(""), 1, TextEditKind::Typing);
    assert!(!history.can_undo());
    assert_eq!(history.undo(state("a")), None);
}

#[test]
fn stepping_past_either_end_answers_nothing() {
    let mut history = TextEditHistory::default();
    assert_eq!(history.undo(state("a")), None);
    assert_eq!(history.redo(state("a")), None);
}
