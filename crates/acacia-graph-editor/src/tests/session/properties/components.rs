use super::*;

fn component_property(fixture: &mut GraphFixture, property: &str) -> Option<GraphValue> {
    fixture
        .service
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .node(fixture.node_id)
        .unwrap()
        .properties
        .get(&DescriptorKey::new(property).unwrap())
        .cloned()
}

#[test]
fn component_edit_replaces_only_the_targeted_component() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    // (property, component index, typed text, full value expected afterwards).
    let cases = [
        ("test.editor.vec2", 1, "9", GraphValue::Vec2([1.0, 9.0])),
        (
            "test.editor.vec3",
            2,
            "9",
            GraphValue::Vec3([1.0, 2.0, 9.0]),
        ),
        (
            "test.editor.vec4",
            0,
            "9",
            GraphValue::Vec4([9.0, 2.0, 3.0, 4.0]),
        ),
        (
            "test.editor.color",
            3,
            "0.75",
            GraphValue::Color([0.1, 0.2, 0.3, 0.75]),
        ),
        (
            "test.editor.rect",
            2,
            "99",
            GraphValue::Rect([10.0, 20.0, 99.0, 40.0]),
        ),
    ];
    for (property, component, text, expected) in cases {
        let (result, outcome) = fixture
            .service
            .graphs_mut()
            .set_graph_node_property_component_by_text(&node, property, component, text);
        assert_eq!(result.status, EditorCommandStatus::Succeeded, "{property}");
        assert!(outcome.is_some(), "{property}");
        assert_eq!(
            component_property(&mut fixture, property),
            Some(expected),
            "{property}"
        );
    }
}

#[test]
fn component_edit_rejects_out_of_range_component() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    let (result, outcome) = fixture
        .service
        .graphs_mut()
        .set_graph_node_property_component_by_text(&node, "test.editor.vec3", 3, "9");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(outcome.is_none());
    assert_eq!(
        component_property(&mut fixture, "test.editor.vec3"),
        Some(GraphValue::Vec3([1.0, 2.0, 3.0]))
    );
}

#[test]
fn component_edit_rejects_unparseable_and_non_finite_text() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    for text in ["not-a-number", "NaN"] {
        let (result, outcome) = fixture
            .service
            .graphs_mut()
            .set_graph_node_property_component_by_text(&node, "test.editor.vec2", 0, text);
        assert_eq!(result.status, EditorCommandStatus::Failed, "{text}");
        assert!(outcome.is_none(), "{text}");
        assert_eq!(
            component_property(&mut fixture, "test.editor.vec2"),
            Some(GraphValue::Vec2([1.0, 2.0])),
            "{text}"
        );
    }
}

#[test]
fn component_edit_rejects_scalar_property() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    let (result, outcome) = fixture
        .service
        .graphs_mut()
        .set_graph_node_property_component_by_text(&node, "test.editor.scalar", 0, "9");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(outcome.is_none());
    assert_eq!(
        component_property(&mut fixture, "test.editor.scalar"),
        Some(GraphValue::F64(0.5))
    );
}
