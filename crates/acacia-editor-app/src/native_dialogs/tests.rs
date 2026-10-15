use super::*;
use acacia_editor::state::{ConsoleEntry, ConsoleLevel};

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
