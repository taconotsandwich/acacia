//! Integration tests exercising `acacia-zone-editor/shell` (`ZoneTool2D`/`3D` and windows).

use acacia_editor::session::EditorSession;
use acacia_editor_rs::{
    DeclaredEditorTool, DeclaredEditorWindow, EditorTool, EditorWindow, ToolModifiers, ToolPointerButton,
    ToolPointerEvent, ToolPointerPhase, ToolResponse,
};
use acacia_script_host::{editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind};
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

#[test]
fn debugger_refresh_and_profile_paint_update_elements_and_propagate_errors() {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::rc::Rc;

    use acacia_editor_rs::native::{HostRequest, PresentationOperation};
    use acacia_editor_rs::ui::{
        UIActionBatch, UIActionCursor, UIActionEvent, UICommandResult, UICommandResultValue, UICommandResultValueData,
        UIDirectResult, UIDocumentInstanceId, UIElementId, UIMessage, UIMessageRootKind, UIMessageWriter,
        UIOptionActionReadError, UIPresentationCommandData, UIPropertyId, UIPropertyValueData,
    };
    use acacia_editor_rs::{LinkedEditorSession, LinkedEditors, json};

    fn empty_actions(cursor: u64) -> Vec<u8> {
        let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
        let events = writer.push_list::<UIActionEvent>(&[]).unwrap();
        writer
            .finish(&UIActionBatch {
                first_cursor: UIActionCursor::new(cursor),
                next_cursor: UIActionCursor::new(cursor),
                error: UIOptionActionReadError::none(),
                events,
            })
            .unwrap()
    }

    fn execute(
        message: &[u8],
        elements: &mut Vec<String>,
        texts: &mut BTreeMap<String, String>,
        refused: &Option<String>,
    ) -> Result<Vec<u8>, String> {
        let parsed = UIMessage::parse(message).unwrap();
        let commands = parsed.presentation_commands().unwrap();
        let id = commands[0].command().unwrap();
        let value = match commands[0].data().unwrap() {
            UIPresentationCommandData::TryGetDocumentInstance(_) => {
                UICommandResultValue::new(UICommandResultValueData::DocumentInstance(UIDocumentInstanceId::new(1)))
            }
            UIPresentationCommandData::TryFindElement(find) => {
                let authored = parsed.string(find.authored_id).unwrap().to_owned();
                let index = match elements.iter().position(|known| *known == authored) {
                    Some(index) => index,
                    None => {
                        elements.push(authored);
                        elements.len() - 1
                    }
                };
                let slot = u64::try_from(index).unwrap() + 1;
                UICommandResultValue::new(UICommandResultValueData::Element(UIElementId::new(slot, 1)))
            }
            UIPresentationCommandData::WriteControlProperty(set) if set.property == UIPropertyId::TEXT => {
                if let Ok(UIPropertyValueData::String(text)) = set.value.data() {
                    let index = usize::try_from(set.element.slot).unwrap() - 1;
                    if refused.as_ref() == Some(&elements[index]) {
                        return Err(format!("Refused '{}'", elements[index]));
                    }
                    let text = parsed.string(text).unwrap().to_owned();
                    texts.insert(elements[index].clone(), text);
                }
                UICommandResultValue::none()
            }
            _ => UICommandResultValue::none(),
        };
        let mut writer = UIMessageWriter::new(UIMessageRootKind::DirectResult);
        let results = writer.push_list(&[UICommandResult::served(id, value)]).unwrap();
        Ok(writer.finish(&UIDirectResult { results }).unwrap())
    }

    let project = tempfile::tempdir().unwrap();
    let profile_path = project.path().join("assets/zones/shell_test.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        "type = \"acacia.zone.zoneprofile\"\n\n[[overrides]]\ntype_name = \"Unknown.Block\"\nfields = []\n",
    )
    .unwrap();

    let elements = Rc::new(RefCell::new(Vec::<String>::new()));
    let texts = Rc::new(RefCell::new(BTreeMap::<String, String>::new()));
    let refused = Rc::new(RefCell::new(None::<String>));
    let tokens = Cell::new(1_u64 << 62);
    let elements_ref = Rc::clone(&elements);
    let texts_ref = Rc::clone(&texts);
    let refused_ref = Rc::clone(&refused);

    let host = Box::new(move |request| match request {
        HostRequest::Editor { api, .. } => Err(format!("No route '{api}'")),
        HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
        HostRequest::Presentation {
            operation: PresentationOperation::ReadActions { cursor },
            ..
        } => Ok(json!(empty_actions(cursor).as_slice())),
        HostRequest::Presentation {
            operation: PresentationOperation::Execute { message },
            ..
        } => execute(
            &message,
            &mut elements_ref.borrow_mut(),
            &mut texts_ref.borrow_mut(),
            &refused_ref.borrow(),
        )
        .map(|result| json!(result)),
        HostRequest::PluginFunction { .. } => Err("No plugin function".into()),
    });

    let session = LinkedEditorSession::default();
    let plugins = BTreeSet::from(["acacia_zone_editor".to_owned()]);
    let failures = session
        .initialize(&plugins, Some(project.path()), &serde_json::Value::Null, host)
        .unwrap();
    assert_eq!(failures, json!([]));

    let debugger = <ZoneQueryDebuggerWindow as DeclaredEditorWindow>::ID;
    let profile = <ZoneProfileWindow as DeclaredEditorWindow>::ID;
    session.call("windowOpen", &json!(debugger)).unwrap();
    session.call("windowOpen", &json!(profile)).unwrap();
    session.call("windowVisibility", &json!([debugger, profile])).unwrap();
    session
        .call("windowPresent", &json!({ debugger: 1, profile: 1 }))
        .unwrap();
    session.call("windowUpdate", &json!(0.0)).unwrap();
    session.call("windowUpdate", &json!(200.0)).unwrap();
    assert!(
        texts
            .borrow()
            .get("zone-debugger-summary")
            .is_some_and(|summary| summary.contains("Not playing")),
        "debugger refresh updates zone-debugger-summary"
    );

    session
        .call(
            "windowAssetOpened",
            &json!({
                "id": profile,
                "asset": "11111111-1111-1111-1111-111111111111",
                "path": "assets/zones/shell_test.acaciadata"
            }),
        )
        .unwrap();
    assert!(
        texts
            .borrow()
            .get("zone-profile-summary")
            .is_some_and(|summary| summary.contains("shell_test.acaciadata")),
        "profile paint updates zone-profile-summary"
    );

    *refused.borrow_mut() = Some("zone-debugger-summary".to_owned());
    session.call("windowUpdate", &json!(400.0)).unwrap();
    let snapshot = session.call("windowSnapshot", &serde_json::Value::Null).unwrap();
    let snapshot_failures = snapshot["failures"].as_array().cloned().unwrap_or_default();
    assert!(
        !snapshot_failures.is_empty(),
        "debugger refresh propagates presentation error"
    );

    *refused.borrow_mut() = Some("zone-profile-summary".to_owned());
    let paint_err = session.call(
        "windowAssetOpened",
        &json!({
            "id": profile,
            "asset": "11111111-1111-1111-1111-111111111111",
            "path": "assets/zones/shell_test.acaciadata"
        }),
    );
    assert!(paint_err.is_err(), "profile paint propagates presentation error");
}
