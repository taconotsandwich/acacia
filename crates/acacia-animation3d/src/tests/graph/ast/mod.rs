use super::*;

#[test]
fn test_graph_ast_serialization_roundtrip() {
    let mut ast = GraphAst::new(AssetId::default());

    ast.nodes.push(AstNode {
        id: 1,
        node_type: "PlayClip".into(),
        position: [100.0, 200.0],
        properties: {
            let mut m = std::collections::HashMap::new();
            m.insert("speed".into(), "1.0".into());
            m
        },
        clip_ref: Some(AssetId::default()),
    });

    ast.nodes.push(AstNode {
        id: 2,
        node_type: "Output".into(),
        position: [300.0, 200.0],
        properties: std::collections::HashMap::new(),
        clip_ref: None,
    });

    ast.connections.push(AstConnection {
        from_node: 1,
        from_port: "pose".into(),
        to_node: 2,
        to_port: "input".into(),
    });

    ast.parameters.push(AstParameter {
        name: "speed".into(),
        param_type: AstParameterType::Float,
        default_value: AstParameterDefault::Float(1.0),
    });

    let toml_str = toml::to_string(&ast).expect("serialize to TOML");
    let deserialized: GraphAst = toml::from_str(&toml_str).expect("deserialize from TOML");

    assert_eq!(ast, deserialized);
}
