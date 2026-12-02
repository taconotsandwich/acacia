//! Integration tests exercising `acacia-zone-editor/shell` (`ZoneTool2D`/`3D` and windows).

use acacia_editor::session::EditorSession;
use acacia_editor_rs::{
    DeclaredEditorTool, DeclaredEditorWindow, EditorTool, EditorWindow, ToolModifiers, ToolPointerButton,
    ToolPointerEvent, ToolPointerPhase, ToolResponse,
};
use acacia_script_rs::editor::{EDITOR_DECLARATIONS, EditorDeclarationKind};
use acacia_zone_editor::debugger::report::{
    ZoneContributionReport, ZoneDebugDimension, ZoneDebugFieldReport, ZoneDebugQueryRequest, ZoneDebugSourceKind,
    ZoneQueryDebugReport, ZoneTypeResolutionReport,
};
use acacia_zone_editor::debugger::window::{ZoneQueryDebuggerModel, ZoneQueryDebuggerWindow};
use acacia_zone_editor::profile::window::{ZoneProfileWindow, ZoneProfileWindowModel};
use acacia_zone_editor::tools::{ZoneTool2D, ZoneTool3D};

#[test]
fn shell_windows_and_tools_compile_and_expose_zone_metadata() {
    assert_eq!(<ZoneTool2D as DeclaredEditorTool>::ID, "acacia-zone.bounds-2d");
    assert_eq!(<ZoneTool3D as DeclaredEditorTool>::ID, "acacia-zone.bounds-3d");
    assert_eq!(<ZoneProfileWindow as DeclaredEditorWindow>::ID, "acacia.zone.profile");
    assert_eq!(
        <ZoneQueryDebuggerWindow as DeclaredEditorWindow>::ID,
        "acacia.zone.query_debugger"
    );

    let _ = ZoneTool2D::default().is_available();
    let _ = ZoneTool3D::default().is_available();
    let _ = ZoneProfileWindow::default().save_changes_message();
    let _ = ZoneQueryDebuggerWindow::default().save_changes_message();

    let mut found_2d = false;
    let mut found_3d = false;
    let mut found_profile = false;
    let mut found_debugger = false;

    for decl in EDITOR_DECLARATIONS {
        match &decl.kind {
            EditorDeclarationKind::Tool(tool) if tool.id == "acacia-zone.bounds-2d" => {
                assert_eq!(tool.dimensions, &["2d"]);
                found_2d = true;
            }
            EditorDeclarationKind::Tool(tool) if tool.id == "acacia-zone.bounds-3d" => {
                assert_eq!(tool.dimensions, &["3d"]);
                found_3d = true;
            }
            EditorDeclarationKind::Window(win) if win.id == "acacia.zone.profile" => {
                assert!(
                    win.opens
                        .iter()
                        .any(|open| open.data_type == "acacia.zone.zoneprofile" && open.extension == "acaciadata")
                );
                found_profile = true;
            }
            EditorDeclarationKind::Window(win) if win.id == "acacia.zone.query_debugger" => {
                found_debugger = true;
            }
            _ => {}
        }
    }

    assert!(found_2d && found_3d && found_profile && found_debugger);
}

#[test]
fn shell_zone_tools_ignore_unselected_pointers_and_release_cleanly() {
    let mut tool2d = ZoneTool2D::default();
    let mut tool3d = ZoneTool3D::default();
    let up = ToolPointerEvent {
        phase: ToolPointerPhase::Up,
        button: ToolPointerButton::Primary,
        modifiers: ToolModifiers::default(),
        position: [0.0, 0.0],
        ray_origin: [0.0, 0.0, 10.0],
        ray_direction: [0.0, 0.0, -1.0],
        view_projection: glam::Mat4::IDENTITY.to_cols_array(),
        view_size: [800.0, 600.0],
    };
    assert!(matches!(tool2d.on_pointer(&up).unwrap(), ToolResponse::Ignored));
    assert!(matches!(tool3d.on_pointer(&up).unwrap(), ToolResponse::Ignored));
}

#[test]
fn shell_window_models_format_profile_blocks_and_debugger_reports() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let _ = EditorSession::create_project(&project_dir, None).unwrap();

    let profile_path = project_dir.join("assets/zones/shell_test.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        "type = \"acacia.zone.zoneprofile\"\n\n[[overrides]]\ntype_name = \"Unknown.Block\"\nfields = []\n",
    )
    .unwrap();
    let model = ZoneProfileWindowModel::load(
        &project_dir,
        "11111111-1111-1111-1111-111111111111",
        "assets/zones/shell_test.acaciadata",
        &profile_path,
    );
    assert_eq!(model.block_rows.len(), 1);
    assert!(!model.block_rows[0].2);

    let report = ZoneQueryDebugReport {
        source_kind: ZoneDebugSourceKind::SessionFallback,
        dimension: ZoneDebugDimension::TwoD,
        point: [1.0, 2.0, 0.0],
        layers: 1,
        snapshot_revision_2d: 1,
        snapshot_revision_3d: 0,
        active_snapshot_revision: 1,
        zone_count_2d: 1,
        zone_count_3d: 0,
        schema_count: 1,
        schema_revision: 42,
        anchors: Vec::new(),
        selected_anchor: None,
        types: vec![ZoneTypeResolutionReport {
            type_name: "Test.Shell".to_string(),
            resolve_mode: acacia_zone::ZoneResolveMode::Normalized,
            base_fields: vec![ZoneDebugFieldReport {
                name: "x".to_string(),
                label: "X".to_string(),
                units: String::new(),
                overrides: false,
                value_display: "0.000".to_string(),
            }],
            resolved_fields: vec![ZoneDebugFieldReport {
                name: "x".to_string(),
                label: "X".to_string(),
                units: String::new(),
                overrides: true,
                value_display: "1.000".to_string(),
            }],
            contributions: vec![ZoneContributionReport {
                source_bits: 1,
                source_name: "ZoneA".to_string(),
                profile_id: "p1".to_string(),
                priority: 5,
                is_global: false,
                layer_matched: true,
                type_eligible: true,
                factor: 1.0,
                resolved_weight: 1.0,
                fields: Vec::new(),
            }],
        }],
        diagnostics: Vec::new(),
    };
    let dbg_model = ZoneQueryDebuggerModel::from_report(&report, Some(&project_dir));
    assert!(dbg_model.summary.contains("Session (Authoring)"));
    assert_eq!(dbg_model.type_rows.len(), 1);
    assert_eq!(dbg_model.source_rows.len(), 1);
    let _ = ZoneDebugQueryRequest::default();
}
