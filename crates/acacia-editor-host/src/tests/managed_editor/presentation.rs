use super::*;
use crate::managed_editor::{CommandDeclaration, EditorWindowDeclaration, ShortcutDeclaration};

#[test]
fn managed_command_entries_carry_titles_and_global_shortcuts() {
    let declarations = ManagedEditorDeclarations {
        commands: vec![
            CommandDeclaration {
                id: "studio.beta".into(),
                display_name: "Beta Action".into(),
                category: "Tools".into(),
                description: String::new(),
            },
            CommandDeclaration {
                id: "studio.blank".into(),
                display_name: "   ".into(),
                category: "Tools".into(),
                description: String::new(),
            },
        ],
        shortcuts: vec![
            ShortcutDeclaration {
                command_id: "studio.beta".into(),
                shortcut: "F9".into(),
                context: None,
            },
            ShortcutDeclaration {
                command_id: "studio.blank".into(),
                shortcut: "F8".into(),
                context: Some("studio.window".into()),
            },
        ],
        ..Default::default()
    };

    let entries = managed_command_entries(&declarations);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].title, "Beta Action");
    assert_eq!(entries[0].command_id, "studio.beta");
    assert_eq!(entries[0].shortcut, Some(ShortcutChord::parse("F9").unwrap()));
    assert_eq!(entries[1].title, "studio.blank");
    assert_eq!(entries[1].shortcut, None);
}

#[test]
fn resolved_window_title_prefers_runtime_then_declared_then_id() {
    let declarations = ManagedEditorDeclarations {
        windows: vec![EditorWindowDeclaration {
            id: "studio.tool".into(),
            title: "Declared Tool".into(),
            category: "Tools".into(),
            default_dock_area: "Right".into(),
            instances: Default::default(),
            opens: Vec::new(),
        }],
        ..Default::default()
    };

    assert_eq!(
        resolved_window_title(&declarations, "studio.tool#2", "studio.tool", "Runtime Title"),
        "Runtime Title"
    );
    assert_eq!(
        resolved_window_title(&declarations, "studio.tool#2", "studio.tool", "   "),
        "Declared Tool"
    );
    assert_eq!(
        resolved_window_title(&declarations, "studio.unknown", "studio.unknown", ""),
        "studio.unknown"
    );
}

#[test]
fn asset_path_matches_extensions_handles_slashes_case_and_empty_filters() {
    let empty: Vec<String> = Vec::new();
    assert!(asset_path_matches_extensions(&empty, None));
    assert!(asset_path_matches_extensions(&empty, Some("assets/icon.png")));

    let filters = vec![".txt".to_string(), "md".to_string()];
    assert!(!asset_path_matches_extensions(&filters, None));
    assert!(!asset_path_matches_extensions(&filters, Some("assets/.txt")));
    assert!(!asset_path_matches_extensions(&filters, Some("assets/icon.png")));
    assert!(asset_path_matches_extensions(&filters, Some("assets/notes/README.TXT")));
    assert!(asset_path_matches_extensions(&filters, Some("assets\\notes\\guide.md")));
}
