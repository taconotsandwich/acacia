use super::*;

#[test]
fn typed_id_round_trip() {
    #[derive(Serialize, Deserialize)]
    struct Wrapper {
        id: NodeId,
    }

    let id = NodeId::new();
    assert_eq!(id.to_string().parse::<NodeId>().unwrap(), id);
    assert_eq!(
        toml::from_str::<Wrapper>(&format!("id = \"{id}\""))
            .unwrap()
            .id,
        id
    );
}

#[test]
fn element_exposes_underlying_uuid() {
    let id = PortId::new();
    assert_eq!(GraphElementId::Port(id).uuid(), id.uuid());
}
