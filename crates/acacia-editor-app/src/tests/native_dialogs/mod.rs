use super::*;
use acacia_editor::state::{ConsoleEntry, ConsoleLevel};

#[test]
fn window_close_prompt_uses_save_discard_cancel_and_cancels_without_an_answer() {
    use rfd::MessageDialogResult;
    for (response, expected) in [
        (
            MessageDialogResult::Custom("Save".into()),
            SaveDecision::Save,
        ),
        (
            MessageDialogResult::Custom("Discard".into()),
            SaveDecision::Discard,
        ),
        (
            MessageDialogResult::Custom("Cancel".into()),
            SaveDecision::Cancel,
        ),
        (MessageDialogResult::Cancel, SaveDecision::Cancel),
        (MessageDialogResult::Yes, SaveDecision::Cancel),
    ] {
        assert_eq!(window_close::decision(response), expected);
    }
}

/// Revealing or opening an asset's source logs Slint's words under its
/// project path (`asset_actions/edit.rs` 51-106).
#[test]
fn asset_source_logs_name_the_project_path() {
    for (reveal, result, level, message) in [
        (
            true,
            Ok(()),
            ConsoleLevel::Info,
            "Revealed art/a.png in the file manager.",
        ),
        (
            false,
            Ok(()),
            ConsoleLevel::Info,
            "Opened art/a.png in the default app.",
        ),
        (
            true,
            Err("no handler"),
            ConsoleLevel::Error,
            "Failed to reveal art/a.png: no handler",
        ),
        (
            false,
            Err("no handler"),
            ConsoleLevel::Error,
            "Failed to open art/a.png: no handler",
        ),
    ] {
        assert_eq!(
            asset_source_entry("art/a.png", reveal, result),
            ConsoleEntry {
                level,
                message: message.into(),
                source: "assets".into(),
            }
        );
    }
}

/// A page the browser does not open, such as a component's help page, is
/// logged as an error naming the page.
#[test]
fn a_page_the_browser_does_not_open_is_logged() {
    assert_eq!(
        open_url_error("https://docs.example.com/health", "no browser"),
        ConsoleEntry {
            level: ConsoleLevel::Error,
            message: "Failed to open https://docs.example.com/health: no browser".into(),
            source: "editor".into(),
        }
    );
}

/// The rebuild prompt answers with the label of the button pressed, on
/// NSAlert and on zenity alike; any other answer is a prompt that failed to
/// open or closed without one, which leaves Play unentered.
#[test]
fn the_rebuild_prompt_decides_by_the_button_pressed() {
    use acacia_editor_host::play_presentation::RebuildDecision;
    use rfd::MessageDialogResult;
    let decided = |response| match rebuild::decision(response) {
        RebuildDecision::Build => "build",
        RebuildDecision::PlayAnyway => "play anyway",
        RebuildDecision::Cancel => "cancel",
    };
    for (response, decision) in [
        (
            MessageDialogResult::Custom("Rebuild and Play".into()),
            "build",
        ),
        (
            MessageDialogResult::Custom("Play Anyway".into()),
            "play anyway",
        ),
        (MessageDialogResult::Custom("Cancel".into()), "cancel"),
        (MessageDialogResult::Cancel, "cancel"),
        (MessageDialogResult::Yes, "cancel"),
    ] {
        assert_eq!(decided(response.clone()), decision, "{response:?}");
    }
}

/// The prompt asks Slint's question under the reason the build check gave
/// (`script_rebuild_dialog.slint` 12-60).
#[test]
fn the_rebuild_prompt_asks_under_its_reason() {
    assert_eq!(
        rebuild::description("A Rust script changed."),
        "A Rust script changed.\n\nRebuild before entering Play?"
    );
}
