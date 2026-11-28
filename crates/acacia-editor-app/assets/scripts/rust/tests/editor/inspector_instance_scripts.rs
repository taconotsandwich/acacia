use super::*;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue,
    FieldType,
};
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor::state::{NewNodeParent, NodeDimension};

const SCRIPT: &str = "test::Mover";

fn row(thread: &SessionThread, key: &str) -> InspectorRow {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.script && row.field_key == key)
        .unwrap()
}

fn scroll_to(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    key: &str,
) -> InspectorRow {
    let panel = fields::panel(thread);
    let (index, row) = panel
        .rows
        .into_iter()
        .enumerate()
        .find(|(_, row)| row.script && row.field_key == key)
        .unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    row
}

#[test]
fn inspector_member_script_fields_show_modified_marks_and_revert() {
    let (temp, mut app, thread, entity) = asset_preview::project_fixture();
    let manifest = temp
        .path()
        .join("preview/builds/editor/debug/scripts-native/native_behavior_manifest.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://Rust/test::Mover").unwrap(),
        "Mover",
        "Mover",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut speed = acacia_api_desc::field_descriptor!("speed", "Speed", FieldType::F32);
    speed.default_value = Some(DescriptorValue::new(3.5));
    let mut scores = acacia_api_desc::field_descriptor!(
        "scores",
        "Scores",
        FieldType::Array {
            element: Box::new(FieldType::I32)
        }
    );
    scores.default_value = Some(DescriptorValue::new(serde_json::json!([1, 2])));
    descriptor.fields = vec![speed, scores];
    std::fs::write(manifest, serde_json::json!({
        "schemaVersion": 1, "behaviors": [{"fullName": SCRIPT, "name": "Mover", "typeId": 73, "callbackMask": 1, "descriptor": descriptor}]
    }).to_string()).unwrap();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.reload_native_script_behaviors().is_success());
            let (result, root) = session.create_node_with_options(
                Some("Root"),
                NewNodeParent::TopLevel,
                None,
                NodeDimension::General,
            );
            assert!(result.is_success(), "{result:?}");
            let root = root.unwrap();
            let (result, child) = session.create_node_with_options(
                Some("Script Member"),
                NewNodeParent::Under(&root),
                None,
                NodeDimension::General,
            );
            assert!(result.is_success(), "{result:?}");
            let child = child.unwrap();
            assert!(session.attach_script_to_node(&child, SCRIPT).is_success());
            let (result, path) = session.create_node_asset(&root, "Script Instance");
            assert!(result.is_success(), "{result:?}");
            let instance = session
                .instantiate_node_asset(&path.unwrap(), None)
                .unwrap();
            let member = session
                .snapshot()
                .nodes
                .into_iter()
                .find(|node| {
                    node.parent_id.as_deref() == Some(instance.as_str())
                        && node.name == "Script Member"
                })
                .unwrap()
                .id;
            assert!(session.select_node(&member).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let speed = scroll_to(&mut app, &thread, entity, "speed");
    assert!(speed.editable);
    let source = {
        let field = fields::element(&app, entity, &speed, "field-value");
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UiActionSource::new(document, document.resolve(field).unwrap())
    };
    type_field(&mut app, entity, &source, "9");
    submit_field(&mut app, entity, source);
    let edited = row(&thread, "speed");
    assert!(edited.is_overridden);
    assert_eq!(edited.revert_value, "3.500");
    let panel = fields::panel(&thread);
    let (index, header) = panel
        .rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.script && row.editor_kind == "section-header")
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    assert!(header.is_modified);
    let mark = fields::element(&app, entity, header, "field-modified");
    assert!(
        acacia_ui_mount::presentation_visible(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            mark
        )
        .unwrap()
    );
    scroll_to(&mut app, &thread, entity, "speed");
    let point = inspector_actions::row_point(&app, entity, &edited, "field-revert");
    click_at(&mut app, point);
    assert_eq!(row(&thread, "speed").value, "3.500");
    assert!(!row(&thread, "speed").is_overridden);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert!(row(&thread, "speed").is_overridden);
    let array = scroll_to(&mut app, &thread, entity, "scores");
    assert!(array.editable);
    assert_eq!(array.editor_kind, "array-header");
    let point = inspector_actions::row_point(&app, entity, &array, "field-array-add");
    click_at(&mut app, point);
    assert_eq!(row(&thread, "scores").value, "3");
    assert!(row(&thread, "scores").is_overridden);
    assert!(row(&thread, "scores[2]").editable);
    let point = menus::point(&app, entity, "inspector-overrides", None);
    click_at(&mut app, point);
    let point = menus::point(
        &app,
        entity,
        "inspector-overrides-menu",
        Some("inspector-revert"),
    );
    click_at(&mut app, point);
    assert_eq!(row(&thread, "speed").value, "3.500");
    assert_eq!(row(&thread, "scores").value, "2");
    assert!(
        !fields::panel(&thread)
            .rows
            .iter()
            .any(|row| row.script && row.is_overridden)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
