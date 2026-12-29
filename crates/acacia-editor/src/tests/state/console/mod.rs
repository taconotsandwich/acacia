use super::*;

#[test]
fn same_key_reported_many_times_produces_one_console_entry() {
    let mut state = EditorState::default();

    for _ in 0..100 {
        state.report_error_once("missing-manifest", "Manifest is missing.", "assets");
    }

    assert_eq!(state.console_entries.len(), 1);
    let entry = &state.console_entries[0];
    assert_eq!(
        (
            entry.level,
            entry.message.as_str(),
            entry.source.as_str(),
            entry.instance.as_deref(),
            entry.frame,
            entry.stack_trace.as_deref(),
        ),
        (ConsoleLevel::Error, "Manifest is missing.", "assets", None, 0, None)
    );
}

#[test]
fn different_keys_produce_distinct_console_entries() {
    let mut state = EditorState::default();

    state.report_error_once("asset:first", "Import failed.", "assets");
    state.report_error_once("asset:second", "Import failed.", "assets");

    assert_eq!(state.console_entries.len(), 2);
}

#[test]
fn clearing_reported_errors_allows_same_key_again() {
    let mut state = EditorState::default();

    state.report_error_once("missing-manifest", "Manifest is missing.", "assets");
    state.clear_reported_errors();
    state.report_error_once("missing-manifest", "Manifest is missing.", "assets");

    assert_eq!(state.console_entries.len(), 2);
}

#[test]
fn console_entry_records_timestamp_frame_stack_trace_and_event_levels() {
    assert_eq!(ConsoleLevel::Info.event_label(), "Log");
    assert_eq!(ConsoleLevel::Warn.event_label(), "Warning");
    assert_eq!(ConsoleLevel::Error.event_label(), "Error");

    let before = std::time::SystemTime::now();
    let entry = ConsoleEntry::warn("slow tick", "engine")
        .with_frame(12)
        .with_stack_trace(Some("at Update()".into()));
    let after = std::time::SystemTime::now();
    assert!(entry.timestamp >= before && entry.timestamp <= after);
    assert_eq!(entry.frame, 12);
    assert_eq!(entry.stack_trace.as_deref(), Some("at Update()"));

    let empty_stack = ConsoleEntry::error("no trace", "engine").with_stack_trace(Some(String::new()));
    assert_eq!(empty_stack.stack_trace, None);
}

#[test]
fn console_entries_from_tracks_frame_and_monotonic_sequences_across_clear_and_trim() {
    let mut state = EditorState::default();
    assert_eq!(state.console_next_sequence(), 1);
    assert!(state.console_entries_from(1).is_empty());

    state.set_console_frame(5);
    state.report_info("editor frame", "editor");
    state.push_console_entry(ConsoleEntry::error("explicit frame", "play").with_frame(99));
    let batch = state.console_entries_from(1);
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].0, 1);
    assert_eq!(batch[0].1.frame, 5);
    assert_eq!(batch[1].0, 2);
    assert_eq!(batch[1].1.frame, 99);
    assert!(state.console_entries_from(3).is_empty());

    state.clear_console();
    assert_eq!(state.console_next_sequence(), 3);
    assert!(state.console_entries_from(3).is_empty());

    state.advance_console_frame();
    state.report_warn("after clear", "editor");
    let after_clear = state.console_entries_from(3);
    assert_eq!(after_clear.len(), 1);
    assert_eq!(after_clear[0].0, 3);
    assert_eq!(after_clear[0].1.frame, 6);

    for index in 0..2_005 {
        state.report_info(format!("line {index}"), "test");
    }
    let trimmed = state.console_entries_from(4);
    assert_eq!(trimmed.last().unwrap().0, 2_008);
    assert_eq!(trimmed.last().unwrap().1.message, "line 2004");
    assert!(
        trimmed[0].0 > 4,
        "trimmed entries keep their monotonic sequence numbers"
    );
}
