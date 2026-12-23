#[test]
fn a_node_answers_the_role_it_names_for_itself() {
    use acacia_node::{NodeComponent, NodeRole};

    let mut world = setup_node_world();
    let mut named = |role: Option<&str>| {
        let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
        if let Some(role) = role {
            let fields = [("role".to_owned(), acacia_binary::Value::String(role.to_owned()))];
            let component = NodeRole::decode_component(&acacia_binary::Value::Table(fields.into())).unwrap();
            world.add_component(node, component);
        }
        node
    };
    let cases = [(None, 0), (Some("any"), 0), (Some("client"), 1), (Some("server"), 2)];
    let nodes = cases.map(|(role, code)| (named(role), code));
    let below_a_server_node = named(None);
    world.set_parent(below_a_server_node, nodes[3].0);

    enter_world(&mut world, |_| {
        for (node, code) in nodes.into_iter().chain([(below_a_server_node, 0)]) {
            let mut role = 9;
            assert_eq!(acacia_node_get_role(node.into(), Out::from(&mut role)), StatusCode::Ok);
            assert_eq!(role, code);
        }
    })
    .expect("no world is bound");
}

#[test]
fn the_role_of_what_is_no_live_node_is_an_error() {
    let mut role = 9;
    assert_eq!(acacia_node_get_role(FfiEntity(1), Out::from(&mut role)), StatusCode::InternalError);

    let mut world = setup_node_world();
    let raw = world.spawn();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    let dead = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    world.despawn(dead);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_node_get_role(dead.into(), Out::from(&mut role)), StatusCode::EntityDead);
        assert_eq!(acacia_node_get_role(raw.into(), Out::from(&mut role)), StatusCode::InvalidArgument);
        assert_eq!(acacia_node_get_role(node.into(), Out::null()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
    assert_eq!(role, 9, "a failed read writes nothing");
}
