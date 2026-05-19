//! Graph AST: visual node representation for the editor.
//! This is the "source" format before compilation to `CompiledAnimationGraph`.

use serde::{Deserialize, Serialize};

use acacia_core::AssetId;

/// Unique identifier for a node in the visual graph editor.
pub type NodeId = u64;

/// A connection between two nodes in the graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AstConnection {
    pub from_node: NodeId,
    pub from_port: String,
    pub to_node: NodeId,
    pub to_port: String,
}

/// A parameter definition in the graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AstParameter {
    pub name: String,
    pub param_type: AstParameterType,
    pub default_value: AstParameterDefault,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AstParameterType {
    Float,
    Bool,
    Int,
    Trigger,
    Vec3,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AstParameterDefault {
    Float(f32),
    Bool(bool),
    Int(i32),
    Trigger,
    Vec3([f32; 3]),
}

/// A visual node in the graph editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AstNode {
    pub id: NodeId,
    /// Node type: "PlayClip", "Blend", "StateMachine", etc.
    pub node_type: String,
    /// Editor canvas position.
    pub position: [f32; 2],
    /// Type-specific properties as string KV pairs.
    pub properties: std::collections::HashMap<String, String>,
    pub clip_ref: Option<AssetId>,
}

/// The complete graph AST as saved to .acag.toml files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphAst {
    pub nodes: Vec<AstNode>,
    pub connections: Vec<AstConnection>,
    pub parameters: Vec<AstParameter>,
    pub skeleton_id: AssetId,
}

impl GraphAst {
    pub fn new(skeleton_id: AssetId) -> Self {
        Self {
            nodes: Vec::new(),
            connections: Vec::new(),
            parameters: Vec::new(),
            skeleton_id,
        }
    }
}

#[cfg(test)]
mod tests {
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
}
