//! What a component field's carried inspector attributes show on its
//! Inspector row.

use super::*;
use acacia_api_desc::{FieldAttribute, FieldDescriptor, FieldType};
use acacia_editor::presentation::inspector::InspectorRow;

/// A field named `name` carrying `attributes`, as a C# field attribute or a
/// Rust `#[field(..)]` argument lowers them.
fn field(name: &str, ty: FieldType, attributes: &[(&str, serde_json::Value)]) -> FieldDescriptor {
    let mut field = acacia_api_desc::field_descriptor!(name, name, ty);
    field.attributes = attributes
        .iter()
        .map(|(name, arguments)| FieldAttribute {
            name: (*name).to_string(),
            arguments: arguments.clone(),
        })
        .collect();
    field
}

/// An editor whose selected node carries a Health component declaring
/// `fields`.
fn attributes_fixture(fields: Vec<FieldDescriptor>) -> (App, SessionThread, acacia_core::Entity) {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey,
    };
    let thread = SessionThread::spawn(move || {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Health").unwrap(),
            "Health",
            "Health",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        descriptor.fields = fields;
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(session
            .attach_component_to_node(&node, "Health")
            .is_success());
        session
    })
    .unwrap();
    fixture_from(thread)
}

/// The Health row labelled `name`, scrolled into view.
fn row(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    name: &str,
) -> InspectorRow {
    let rows = fields::panel(thread).rows;
    let index = rows
        .iter()
        .position(|row| row.component == "Health" && row.name == name && !row.field_key.is_empty())
        .unwrap_or_else(|| panic!("no Health row {name}: {rows:?}"));
    fields::scroll(app, entity, index as f32 * 26.0);
    rows[index].clone()
}

/// A field's `Tooltip` shows while the pointer rests on its label; a field
/// without one shows none there.
#[test]
fn a_fields_tooltip_shows_on_its_label() {
    let (mut app, thread, entity) = attributes_fixture(vec![
        field(
            "hp",
            FieldType::I64,
            &[(
                "Tooltip",
                serde_json::json!({ "text": "Health left before the node dies" }),
            )],
        ),
        field("speed", FieldType::F32, &[]),
    ]);
    run_until_idle(&mut app);
    let hp = row(&mut app, &thread, entity, "hp");
    let hp = fields::element(&app, entity, &hp, "field-name");
    assert_eq!(
        tooltips::hint(&mut app, entity, hp).as_deref(),
        Some("Health left before the node dies")
    );
    let speed = row(&mut app, &thread, entity, "speed");
    let speed = fields::element(&app, entity, &speed, "field-name");
    assert_eq!(tooltips::hint(&mut app, entity, speed), None);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
