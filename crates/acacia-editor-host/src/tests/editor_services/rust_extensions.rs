use super::*;

#[path = "rust_extensions/commands.rs"]
mod commands;

#[test]
fn a_rust_editor_result_puts_each_failure_or_its_error_in_the_console() {
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(acacia_editor::state::EditorState::default()),
    );
    let before = services.session().borrow().snapshot().console_entries.len();

    services.report_rust_result(Ok(serde_json::json!(["a window failed", "a panel failed"])));
    services.report_rust_result(Err("the package editor session stopped".to_string()));
    services.report_rust_result(Ok(serde_json::json!([])));

    let entries = services.session().borrow().snapshot().console_entries[before..].to_vec();
    let error = |message| acacia_editor::state::ConsoleEntry::error(message, "Rust editor extensions");
    assert_eq!(
        entries,
        [
            error("a window failed"),
            error("a panel failed"),
            error("the package editor session stopped"),
        ]
    );
}
