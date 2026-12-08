mod ui {
    use acacia_editor::presentation::asset_structure::AssetStructurePanel;
    use acacia_editor::presentation::inspector::InspectorPanel;
    use acacia_editor::presentation::preview::AssetPreviewSelection;
    use acacia_editor::presentation::preview::{UiDocumentPreviewMode, asset_preview_context};
    use acacia_editor::session::EditorSession;
    use acacia_editor::state::{AssetEntry, EditorState};

    fn fixture() -> (tempfile::TempDir, EditorSession) {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("assets")).unwrap();
        std::fs::write(
            temp.path().join("assets/ui.html"),
            "<panel data-acacia-id=\"root\"><button data-acacia-id=\"button\" id=\"submit\">Go</button></panel>",
        )
        .unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Loaded");
        state.set_assets(vec![AssetEntry::new(
            "ui",
            "UI",
            "acacia.uicore.compileduidocument",
            "assets/ui.html",
        )]);
        state.select_asset("ui");
        let mut session = EditorSession::from_state(state);
        session.presentation_mut().select_asset_element("ui", "button");
        (temp, session)
    }

    #[test]
    fn structure_inspector_and_preview_share_selection_without_frontend_state() {
        let (_temp, mut session) = fixture();
        assert!(session.select_asset_structure_row("button").is_success());
        assert_eq!(
            session.presentation().inspector.asset_detail.selection.element_id,
            "button"
        );
        let before = session.presentation().clone();
        assert!(!session.select_asset_structure_row("missing").is_success());
        assert_eq!(session.presentation(), &before);
        session.presentation_mut().ui_preview_mode = UiDocumentPreviewMode::Camera2D;
        let snapshot = session.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        assert_eq!(structure.selected_id, "button");
        assert_eq!(structure.selected_html_id, "submit");
        assert!(structure.authorable);
        let inspector = InspectorPanel::from_snapshot(&snapshot, &structure);
        assert_eq!(inspector.target.target_type, "ui-element");
        assert_eq!(inspector.asset_selection.element_id, "button");
        assert!(!inspector.target.can_rename);
        assert!(
            inspector
                .rows
                .iter()
                .any(|row| row.editor_kind == "ui-element" && row.field_key == "button")
        );
        let (_, detail, message, has_preview) = asset_preview_context(&snapshot, &structure);
        assert!(detail.contains("Selected structure row:"));
        assert!(message.contains("Camera2D"));
        assert!(has_preview);
        let selection = AssetPreviewSelection::from_snapshot(&snapshot);
        assert_eq!(selection.element_id, "button");
        assert_eq!(selection.ui_mode, UiDocumentPreviewMode::Camera2D);
        let another_structure = AssetStructurePanel::from_snapshot(&snapshot);
        assert_eq!(InspectorPanel::from_snapshot(&snapshot, &another_structure), inspector);
        assert_eq!(another_structure, structure);
    }

    #[test]
    fn removing_a_selected_element_clears_structure_and_inspector_focus() {
        let (temp, session) = fixture();
        std::fs::write(
            temp.path().join("assets/ui.html"),
            "<panel data-acacia-id=\"root\"></panel>",
        )
        .unwrap();
        let snapshot = session.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        assert!(structure.selected_id.is_empty());
        assert!(structure.selected_html_id.is_empty());
        let inspector = InspectorPanel::from_snapshot(&snapshot, &structure);
        assert_eq!(inspector.target.target_type, "asset");
        assert_eq!(inspector.target.id, "ui");
        assert!(AssetPreviewSelection::from_snapshot(&snapshot).element_id.is_empty());
    }

    #[test]
    fn unreadable_document_has_an_error_and_no_stale_selection() {
        let (temp, session) = fixture();
        std::fs::remove_file(temp.path().join("assets/ui.html")).unwrap();
        let snapshot = session.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        assert!(!structure.status.is_empty());
        assert!(structure.rows.is_empty());
        assert!(structure.selected_id.is_empty());
        assert!(!structure.authorable);
        let inspector = InspectorPanel::from_snapshot(&snapshot, &structure);
        assert_eq!(inspector.target.target_type, "asset");
        assert!(inspector.asset_selection.element_id.is_empty());
    }

    #[test]
    fn css_source_preview_returns_none_for_non_stylesheet_asset() {
        let mut snapshot = acacia_editor::session::EditorSession::default().snapshot();
        let temp = tempfile::tempdir().unwrap();
        snapshot.project_path = temp.path().to_string_lossy().into_owned();
        let non_css = acacia_editor::state::AssetEntry::new("id-1", "hud.html", "UIDocument", "assets/ui/hud.html");
        assert_eq!(
            crate::presentation::preview::css_source_preview(&snapshot, &non_css),
            None
        );

        std::fs::create_dir_all(temp.path().join("assets/ui")).unwrap();
        std::fs::write(temp.path().join("assets/ui/theme.css"), ".a { color: red; }\n").unwrap();
        let css = acacia_editor::state::AssetEntry::new("id-2", "theme.css", "CssStylesheet", "assets/ui/theme.css");
        assert_eq!(
            crate::presentation::preview::css_source_preview(&snapshot, &css).as_deref(),
            Some(".a { color: red; }\n")
        );
    }
}
