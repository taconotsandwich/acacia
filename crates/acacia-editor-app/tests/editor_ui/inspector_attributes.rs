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
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey};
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
        assert!(session.attach_component_to_node(&node, "Health").is_success());
        session
    })
    .unwrap();
    fixture_from(thread)
}

/// The Health row labelled `name`, scrolled into view.
fn row(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity, name: &str) -> InspectorRow {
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

fn rect(app: &App, entity: acacia_core::Entity, element: acacia_core::Entity) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

/// A number field's `Range` shows a slider beside its value: a press on the
/// track sets the value there when it ends and the knob moves to it, while a
/// press on the knob leaves the value as it was.
#[test]
fn a_ranged_fields_slider_sets_its_value() {
    let (mut app, thread, entity) = attributes_fixture(vec![field(
        "hp",
        FieldType::I64,
        &[("Range", serde_json::json!({ "min": 0, "max": 200 }))],
    )]);
    run_until_idle(&mut app);
    let value = |thread: &SessionThread| -> i64 {
        let rows = fields::panel(thread).rows;
        let row = rows
            .iter()
            .find(|row| row.component == "Health" && row.field_key == "hp");
        row.unwrap().value.parse().unwrap()
    };
    let hp = row(&mut app, &thread, entity, "hp");
    let slider = rect(&app, entity, fields::element(&app, entity, &hp, "field-range"));
    let half_knob = 6.0;
    let track = [slider[0] + half_knob, slider[2] - half_knob * 2.0];
    let middle = slider[1] + slider[3] / 2.0;
    click_at(&mut app, [track[0] + track[1] * 0.75, middle]);
    let set = value(&thread);
    assert!((140..=160).contains(&set), "{set}");
    let hp = row(&mut app, &thread, entity, "hp");
    let knob = {
        let element = fields::element(&app, entity, &hp, "field-range");
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document.resolve(&app.world, element).unwrap();
        acacia_ui_mount::systems::controls::slider_thumb_rect(&app.world, document, node).unwrap()
    };
    let centre = knob.x() + knob.width() / 2.0;
    let expected = track[0] + track[1] * set as f32 / 200.0;
    assert!((centre - expected).abs() < 1.5, "{centre} {expected}");
    click_at(&mut app, [centre + 2.0, middle]);
    assert_eq!(value(&thread), set);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A ranged field's knob sits where the number it holds does, though the
/// text it shows rounds that number away.
#[test]
fn a_ranged_fields_knob_sits_at_the_number_its_text_rounds() {
    let (mut app, thread, entity) = attributes_fixture(vec![field(
        "speed",
        FieldType::F32,
        &[("Range", serde_json::json!({ "min": 0, "max": 0.001 }))],
    )]);
    thread
        .handle()
        .with_session(|session| {
            let node = session.snapshot().selected_node_id;
            let result = session.set_node_component_field(&node, "Health", "speed", "0.0004");
            assert!(result.is_success(), "{result:?}");
        })
        .unwrap();
    run_until_idle(&mut app);
    let speed = row(&mut app, &thread, entity, "speed");
    assert_eq!(speed.value, "0.000");
    let slider = rect(&app, entity, fields::element(&app, entity, &speed, "field-range"));
    let half_knob = 6.0;
    let track = [slider[0] + half_knob, slider[2] - half_knob * 2.0];
    let knob = {
        let element = fields::element(&app, entity, &speed, "field-range");
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document.resolve(&app.world, element).unwrap();
        acacia_ui_mount::systems::controls::slider_thumb_rect(&app.world, document, node).unwrap()
    };
    let centre = knob.x() + knob.width() / 2.0;
    let expected = track[0] + track[1] * 0.4;
    assert!((centre - expected).abs() < 1.5, "{centre} {expected}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A `Range` on an array of numbers shows a slider on each element's row,
/// between its label and its value and clear of its move and remove
/// buttons, and a press on the track sets that element alone.
#[test]
fn a_ranged_arrays_elements_slide_their_values() {
    let (mut app, thread, entity) = attributes_fixture(vec![field(
        "weights",
        FieldType::Array {
            element: Box::new(FieldType::F32),
        },
        &[("Range", serde_json::json!({ "min": 0, "max": 2 }))],
    )]);
    thread
        .handle()
        .with_session(|session| {
            let node = session.snapshot().selected_node_id;
            for _ in 0..2 {
                let op = acacia_editor::state::ComponentArrayOp::Insert;
                let result = session.mutate_node_component_array(&node, "Health", "weights", op);
                assert!(result.is_success(), "{result:?}");
            }
        })
        .unwrap();
    run_until_idle(&mut app);
    let values = |thread: &SessionThread| -> Vec<f32> {
        fields::panel(thread)
            .rows
            .into_iter()
            .filter(|row| row.component == "Health" && row.array_index >= 0)
            .map(|row| row.value.parse().unwrap())
            .collect()
    };
    let element = row(&mut app, &thread, entity, "[1]");
    let part = |app: &App, id| fields::element(app, entity, &element, id);
    let range = part(&app, "field-range");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let shown = !acacia_ui_mount::presentation_hidden(&app.world, store.get(entity).unwrap(), range).unwrap();
        assert!(shown, "the element row shows a slider");
    }
    let slider = rect(&app, entity, range);
    let name = rect(&app, entity, part(&app, "field-name"));
    let value = rect(&app, entity, part(&app, "field-value"));
    let up = rect(&app, entity, part(&app, "field-array-up"));
    assert!(name[0] + name[2] <= slider[0], "{name:?} {slider:?}");
    assert!(slider[0] + slider[2] <= value[0], "{slider:?} {value:?}");
    assert!(value[0] + value[2] <= up[0], "{value:?} {up:?}");
    let half_knob = 6.0;
    let track = [slider[0] + half_knob, slider[2] - half_knob * 2.0];
    click_at(&mut app, [track[0] + track[1] * 0.75, slider[1] + slider[3] / 2.0]);
    let set = values(&thread);
    assert_eq!(set.len(), 2);
    assert_eq!(set[0], 0.0);
    assert!((1.4..=1.6).contains(&set[1]), "{set:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The Health rows below the section header, a foldout header named in
/// brackets.
fn shown(thread: &SessionThread) -> Vec<String> {
    fields::panel(thread)
        .rows
        .into_iter()
        .filter(|row| row.component == "Health" && row.editor_kind != "section-header")
        .map(|row| match row.editor_kind.as_str() {
            "group-header" => format!("[{}]", row.group),
            _ => row.name,
        })
        .collect()
}

/// A `Group` heads its fields with a foldout, whose rows sit indented under
/// it and which a click on it collapses and expands again.
#[test]
fn a_group_folds_its_fields_under_a_foldout() {
    let (mut app, thread, entity) = attributes_fixture(vec![
        field("hp", FieldType::I64, &[]),
        field(
            "speed",
            FieldType::F32,
            &[("Group", serde_json::json!({ "label": "Motion" }))],
        ),
        field("drag", FieldType::F32, &[("EndGroup", serde_json::Value::Null)]),
        field("armor", FieldType::F32, &[]),
    ]);
    run_until_idle(&mut app);
    assert_eq!(shown(&thread), ["hp", "[Motion]", "speed", "drag", "armor"]);
    let name = |app: &mut App, name| {
        let found = row(app, &thread, entity, name);
        rect(app, entity, fields::element(app, entity, &found, "field-name"))[0]
    };
    let (hp, speed, armor) = (name(&mut app, "hp"), name(&mut app, "speed"), name(&mut app, "armor"));
    assert!(speed > hp + 8.0, "{hp} {speed}");
    assert_eq!(armor, hp);
    let foldout = || {
        fields::panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.editor_kind == "group-header")
            .unwrap()
    };
    for expected in [
        vec!["hp", "[Motion]", "armor"],
        vec!["hp", "[Motion]", "speed", "drag", "armor"],
    ] {
        let header = rect(&app, entity, fields::element(&app, entity, &foldout(), "field-foldout"));
        click_at(&mut app, [header[0] + header[2] / 2.0, header[1] + header[3] / 2.0]);
        assert_eq!(shown(&thread), expected);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A `Group` inside a nested table heads the table's rows after it with a
/// foldout inside the table's own, its header and rows a step deeper than
/// the outer one's, and a click on it folds its rows alone. The table
/// declares no default, so the row that says whether it is set leads its
/// foldout.
#[test]
fn a_group_inside_a_table_folds_a_step_deeper() {
    let group = |label: &str| ("Group", serde_json::json!({ "label": label }));
    let limits = FieldType::Table {
        fields: vec![
            field("low", FieldType::F32, &[]),
            field("high", FieldType::F32, &[group("Upper")]),
            field("cap", FieldType::F32, &[]),
        ],
    };
    let (mut app, thread, entity) = attributes_fixture(vec![
        field("hp", FieldType::I64, &[]),
        field(
            "limits",
            limits,
            &[group("Bounds"), ("EndGroup", serde_json::Value::Null)],
        ),
        field("armor", FieldType::F32, &[]),
    ]);
    run_until_idle(&mut app);
    let open = ["hp", "[Bounds]", "limits", "low", "[Upper]", "high", "cap", "armor"];
    assert_eq!(shown(&thread), open);
    let name = |app: &mut App, name| {
        let found = row(app, &thread, entity, name);
        rect(app, entity, fields::element(app, entity, &found, "field-name"))[0]
    };
    let [hp, limits, low, high, cap, armor] =
        ["hp", "limits", "low", "high", "cap", "armor"].map(|label| name(&mut app, label));
    assert!(low > hp + 8.0, "{hp} {low}");
    assert_eq!(limits, low);
    assert!(high > low + 8.0, "{low} {high}");
    assert_eq!(cap, high);
    assert_eq!(armor, hp);
    let header = |label: &str| {
        fields::panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.editor_kind == "group-header" && row.group == label)
            .unwrap()
    };
    let title = |app: &App, label: &str| {
        rect(
            app,
            entity,
            fields::element(app, entity, &header(label), "field-foldout-title"),
        )[0]
    };
    let (bounds, upper) = (title(&app, "Bounds"), title(&app, "Upper"));
    assert!(upper > bounds + 8.0, "{bounds} {upper}");
    assert_eq!(bounds, low);
    assert_eq!(upper, high);
    let folded = vec!["hp", "[Bounds]", "limits", "low", "[Upper]", "armor"];
    for expected in [folded, open.to_vec()] {
        let band = rect(
            &app,
            entity,
            fields::element(&app, entity, &header("Upper"), "field-foldout"),
        );
        click_at(&mut app, [band[0] + band[2] / 2.0, band[1] + band[3] / 2.0]);
        assert_eq!(shown(&thread), expected);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
