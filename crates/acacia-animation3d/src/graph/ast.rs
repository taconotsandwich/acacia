//! Graph AST: visual node representation for the editor.
//! This is the "source" format before compilation to `AnimationGraph`.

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

/// The complete authored animation graph AST.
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
#[path = "../tests/graph/ast/mod.rs"]
mod tests;
