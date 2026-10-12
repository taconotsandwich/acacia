use super::*;

#[test]
fn same_key_reported_many_times_produces_one_console_entry() {
    let mut state = EditorState::default();

    for _ in 0..100 {
        state.report_error_once("missing-manifest", "Manifest is missing.", "assets");
    }

    assert_eq!(state.console_entries.len(), 1);
    assert_eq!(
        state.console_entries[0],
        ConsoleEntry::error("Manifest is missing.", "assets")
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
