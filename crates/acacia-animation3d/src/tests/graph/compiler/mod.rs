use super::*;
use crate::graph::ast::*;

fn make_node(id: u64, node_type: &str) -> AstNode {
    AstNode {
        id,
        node_type: node_type.into(),
        position: [0.0, 0.0],
        properties: std::collections::HashMap::new(),
        clip_ref: None,
    }
}

fn make_node_with_props(id: u64, node_type: &str, props: Vec<(&str, &str)>) -> AstNode {
    let mut properties = std::collections::HashMap::new();
    for (k, v) in props {
        properties.insert(k.to_string(), v.to_string());
    }
    AstNode {
        id,
        node_type: node_type.into(),
        position: [0.0, 0.0],
        properties,
        clip_ref: None,
    }
}

#[test]
fn test_compile_empty_graph() {
    let ast = GraphAst::new(AssetId::default());
    let result = compile(&ast);
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), CompileError::EmptyGraph));
}

#[test]
fn test_compile_no_output() {
    let ast = GraphAst {
        nodes: vec![make_node(1, "PlayClip")],
        connections: Vec::new(),
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };
    let result = compile(&ast);
    assert!(matches!(result.unwrap_err(), CompileError::NoOutput));
}

#[test]
fn test_compile_rejects_unsupported_playback_token() {
    let ast = GraphAst {
        nodes: vec![make_node(1, "SampleClip"), make_node(2, "Output")],
        connections: vec![AstConnection {
            from_node: 1,
            from_port: "pose".into(),
            to_node: 2,
            to_port: "input".into(),
        }],
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };

    assert!(matches!(
        compile(&ast).unwrap_err(),
        CompileError::UnknownNodeType(node_type) if node_type == "SampleClip"
    ));
}

#[test]
fn test_authored_tokens_require_canonical_spelling() {
    let canonical_transition_node = make_node_with_props(
        1,
        "StateMachine",
        vec![("transitions", "any>0|clip_ended|0.1|0|true")],
    );
    let canonical_transitions =
        parse_state_machine_transitions(&canonical_transition_node, &ParameterLayout::default())
            .unwrap();

    assert_eq!(parse_compare_op("==").unwrap(), CompareOp::Equal);
    assert!(matches!(
        parse_transition_condition(
            &make_node(1, "StateMachine"),
            &ParameterLayout::default(),
            "clip_ended"
        ),
        Ok(TransitionCondition::ClipEnded)
    ));
    for value in ["PrePull", "Pinned", "Free"] {
        assert!(parse_fbik_root_behavior(value).is_ok());
    }
    for value in ["CCD", "FABRIK"] {
        assert!(parse_chain_ik_solver(value).is_ok());
    }
    assert!(matches!(
        canonical_transitions[0].source,
        TransitionSource::Any
    ));

    assert!(parse_compare_op("=").is_err());
    assert!(parse_transition_condition(
        &make_node(1, "StateMachine"),
        &ParameterLayout::default(),
        "ClipEnded"
    )
    .is_err());
    for value in ["pre_pull", "pinned", "free"] {
        assert!(parse_fbik_root_behavior(value).is_err());
    }
    for value in ["ccd", "fabrik"] {
        assert!(parse_chain_ik_solver(value).is_err());
    }
    let unsupported_transition_node = make_node_with_props(
        1,
        "StateMachine",
        vec![("transitions", "Any>0|clip_ended|0.1|0|true")],
    );
    assert!(parse_state_machine_transitions(
        &unsupported_transition_node,
        &ParameterLayout::default()
    )
    .is_err());
}

#[test]
fn test_compile_simple_playback() {
    // PlayClip → Output
    let ast = GraphAst {
        nodes: vec![make_node(1, "PlayClip"), make_node(2, "Output")],
        connections: vec![AstConnection {
            from_node: 1,
            from_port: "pose".into(),
            to_node: 2,
            to_port: "input".into(),
        }],
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };

    let result = compile(&ast).expect("should compile");
    assert_eq!(result.nodes.len(), 2);
    assert!(matches!(result.nodes[0], GraphNode::SampleClip { .. }));
    assert!(matches!(result.nodes[1], GraphNode::Output { .. }));
    assert_eq!(result.state_size, 4); // one f32 cursor
    assert_eq!(result.max_concurrent_poses, 1); // one slot for SampleClip
}

#[test]
fn test_compile_blend() {
    // PlayClip(1) → Blend(3).a
    // PlayClip(2) → Blend(3).b
    // Blend(3)    → Output(4).input
    let ast = GraphAst {
        nodes: vec![
            make_node(1, "PlayClip"),
            make_node(2, "PlayClip"),
            make_node_with_props(3, "Blend", vec![("alpha_param", "blend")]),
            make_node(4, "Output"),
        ],
        connections: vec![
            AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 3,
                to_port: "a".into(),
            },
            AstConnection {
                from_node: 2,
                from_port: "pose".into(),
                to_node: 3,
                to_port: "b".into(),
            },
            AstConnection {
                from_node: 3,
                from_port: "out".into(),
                to_node: 4,
                to_port: "input".into(),
            },
        ],
        parameters: vec![AstParameter {
            name: "blend".into(),
            param_type: AstParameterType::Float,
            default_value: AstParameterDefault::Float(0.5),
        }],
        skeleton_id: AssetId::default(),
    };

    let result = compile(&ast).expect("should compile");
    assert_eq!(result.nodes.len(), 4);
    assert!(matches!(result.nodes[2], GraphNode::Blend { .. }));
    assert!(matches!(result.nodes[3], GraphNode::Output { .. }));
    assert_eq!(result.parameter_layout.float_count(), 1);
}

#[test]
fn test_compile_cycle_detected() {
    let ast = GraphAst {
        nodes: vec![
            make_node(1, "PlayClip"),
            make_node_with_props(2, "Blend", vec![("alpha_param", "x")]),
            make_node(3, "Output"),
        ],
        connections: vec![
            AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 2,
                to_port: "a".into(),
            },
            AstConnection {
                from_node: 2,
                from_port: "out".into(),
                to_node: 1,
                to_port: "input".into(),
            },
        ],
        parameters: vec![AstParameter {
            name: "x".into(),
            param_type: AstParameterType::Float,
            default_value: AstParameterDefault::Float(0.0),
        }],
        skeleton_id: AssetId::default(),
    };
    let result = compile(&ast);
    assert!(matches!(result.unwrap_err(), CompileError::CycleDetected));
}

#[test]
fn test_compile_unknown_node_type() {
    let ast = GraphAst {
        nodes: vec![make_node(1, "FooBar"), make_node(2, "Output")],
        connections: vec![AstConnection {
            from_node: 1,
            from_port: "pose".into(),
            to_node: 2,
            to_port: "input".into(),
        }],
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };
    let result = compile(&ast);
    assert!(matches!(
        result.unwrap_err(),
        CompileError::UnknownNodeType(_)
    ));
}

#[test]
fn test_compile_parameter_layout() {
    let ast = GraphAst {
        nodes: vec![make_node(1, "PlayClip"), make_node(2, "Output")],
        connections: vec![AstConnection {
            from_node: 1,
            from_port: "pose".into(),
            to_node: 2,
            to_port: "input".into(),
        }],
        parameters: vec![
            AstParameter {
                name: "speed".into(),
                param_type: AstParameterType::Float,
                default_value: AstParameterDefault::Float(1.0),
            },
            AstParameter {
                name: "grounded".into(),
                param_type: AstParameterType::Bool,
                default_value: AstParameterDefault::Bool(false),
            },
            AstParameter {
                name: "combo".into(),
                param_type: AstParameterType::Int,
                default_value: AstParameterDefault::Int(0),
            },
            AstParameter {
                name: "jump".into(),
                param_type: AstParameterType::Trigger,
                default_value: AstParameterDefault::Trigger,
            },
            AstParameter {
                name: "aim".into(),
                param_type: AstParameterType::Vec3,
                default_value: AstParameterDefault::Vec3([0.0, 0.0, 1.0]),
            },
        ],
        skeleton_id: AssetId::default(),
    };

    let result = compile(&ast).expect("should compile");
    assert_eq!(result.parameter_layout.float_count(), 1);
    assert_eq!(result.parameter_layout.bool_count(), 1);
    assert_eq!(result.parameter_layout.int_count(), 1);
    assert_eq!(result.parameter_layout.trigger_count(), 1);
    assert_eq!(result.parameter_layout.vec3_count(), 1);
}
