use super::*;

#[test]
fn typed_id_round_trip() {
    #[derive(Serialize, Deserialize)]
    struct Wrapper {
        id: NodeId,
    }

    let id = NodeId::new();
    assert_eq!(id.to_string().parse::<NodeId>().unwrap(), id);
    assert_eq!(toml::from_str::<Wrapper>(&format!("id = \"{id}\"")).unwrap().id, id);
}

#[test]
fn element_exposes_underlying_uuid() {
    let id = PortId::new();
    assert_eq!(GraphElementId::Port(id).value(), id.value());
}

#[test]
fn element_id_display_formats_kind_and_uuid() {
    let node = NodeId::new();
    let port = PortId::new();
    let edge = EdgeId::new();
    let variable = VariableId::new();
    let group = GroupId::new();
    let note = NoteId::new();
    assert_eq!(GraphElementId::Node(node).to_string(), format!("node {node}"));
    assert_eq!(GraphElementId::Port(port).to_string(), format!("port {port}"));
    assert_eq!(GraphElementId::Edge(edge).to_string(), format!("edge {edge}"));
    assert_eq!(
        GraphElementId::Variable(variable).to_string(),
        format!("variable {variable}")
    );
    assert_eq!(GraphElementId::Group(group).to_string(), format!("group {group}"));
    assert_eq!(GraphElementId::Note(note).to_string(), format!("note {note}"));
}

#[test]
fn an_id_made_from_its_bits_is_the_same_id() {
    let id = EdgeId::new();
    assert_eq!(EdgeId::from_u128(id.value().as_u128()), id);
}
