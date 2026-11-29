use super::*;

#[test]
fn an_edge_field_without_a_default_edits_from_its_blank_and_empties_back_to_unset() {
    const TARGET: &str = "test.editor.authored.property.target";
    const LABEL: &str = "test.editor.authored.property.label";
    const STAGES: &str = "test.editor.authored.property.stages";
    let nil = GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: acacia_core::AssetId::NIL,
        expected: None,
    });
    let mut blanks = schema();
    blanks.edges[0].properties = vec![
        PropertyDescriptor {
            blank: Some(nil.clone()),
            ..property(TARGET, "Target", None, Vec::new())
        },
        PropertyDescriptor {
            blank: Some(GraphValue::String(String::new())),
            ..property(LABEL, "Label", None, Vec::new())
        },
        PropertyDescriptor {
            blank: Some(GraphValue::List(GraphListValue {
                element_type: descriptor("test.editor.authored.type.field").unwrap(),
                values: Vec::new(),
            })),
            element: Some(GraphValue::F64(2.0)),
            ..property(STAGES, "Stages", None, Vec::new())
        },
    ];
    let (_temp, mut session) = created_from(blanks, None);
    let a = created_node(&mut session, STATE);
    let b = created_node(&mut session, STATE);
    let edge = connect(&mut session, &a, &b);
    let id = edge.to_string();
    let holds = |session: &EditorSession, property: &str| {
        document(session)
            .edges
            .iter()
            .find(|candidate| candidate.id == edge)
            .unwrap()
            .properties
            .contains_key(&key(property))
    };
    assert_eq!(missing(&session, edge), [TARGET, LABEL, STAGES]);

    let (typed, _) = session
        .graphs_mut()
        .set_graph_edge_property_by_text(&id, LABEL, "go");
    assert!(typed.is_success(), "{}", typed.message);
    assert_eq!(missing(&session, edge), [TARGET, STAGES]);
    let (emptied, _) = session
        .graphs_mut()
        .set_graph_edge_property_by_text(&id, LABEL, "");
    assert!(emptied.is_success(), "{}", emptied.message);
    assert!(!holds(&session, LABEL));

    let picked = acacia_core::AssetId::new().to_string();
    let (chosen, _) = session
        .graphs_mut()
        .set_graph_edge_property_by_text(&id, TARGET, &picked);
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(missing(&session, edge), [LABEL, STAGES]);
    let (cleared, _) = session
        .graphs_mut()
        .set_graph_edge_property_by_text(&id, TARGET, "");
    assert!(cleared.is_success(), "{}", cleared.message);
    assert!(!holds(&session, TARGET));
    let (named_nothing, _) =
        session
            .graphs_mut()
            .set_graph_edge_property(edge, key(TARGET), Some(nil));
    assert!(named_nothing.is_success(), "{}", named_nothing.message);
    assert_eq!(missing(&session, edge), [TARGET, LABEL, STAGES]);

    let (first, _) =
        session
            .graphs_mut()
            .edit_graph_edge_list(&id, STAGES, ComponentArrayOp::Insert);
    assert!(first.is_success(), "{}", first.message);
    let GraphValue::List(stages) = edge_value(&session, edge, STAGES) else {
        panic!("the stages stay a list");
    };
    assert_eq!(stages.values, [GraphValue::F64(2.0)]);
}
