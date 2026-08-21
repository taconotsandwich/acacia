//! A small shader node graph that compiles to a WGSL fragment shader.
//!
//! This is the data model + codegen behind a visual shader-graph editor: nodes
//! describe constant colors/scalars, interpolated UVs, and arithmetic, and the
//! graph compiles to a `@fragment` entry point returning the output color. The
//! visual canvas is a UI on top of this; the compile is the substance and is
//! what the editor route and any headless tooling drive.

use std::collections::HashMap;

/// Identifies a node within a [`ShaderGraph`].
pub type NodeId = u32;

/// A node in a shader graph. Every node evaluates to a `vec4<f32>`.
#[derive(Debug, Clone, PartialEq)]
pub enum ShaderNode {
    /// A constant RGBA color.
    Color([f32; 4]),
    /// A constant scalar, broadcast to all four channels on use.
    Scalar(f32),
    /// The interpolated surface UV as `vec4(u, v, 0, 1)`.
    Uv,
    /// Component-wise `a + b`.
    Add(NodeId, NodeId),
    /// Component-wise `a * b`.
    Multiply(NodeId, NodeId),
    /// Linear blend `mix(a, b, t)`; `t` is treated as a scalar (its first channel).
    Mix { a: NodeId, b: NodeId, t: NodeId },
}

/// Errors raised while compiling a [`ShaderGraph`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShaderGraphError {
    /// No output node was set.
    #[error("shader graph has no output node")]
    NoOutput,
    /// A node referenced an id that is not in the graph.
    #[error("shader graph references missing node {0}")]
    MissingNode(NodeId),
    /// The graph contains a cycle through this node.
    #[error("shader graph has a cycle through node {0}")]
    Cycle(NodeId),
}

/// A shader node graph: a set of nodes plus the node whose value is the output.
#[derive(Debug, Clone, Default)]
pub struct ShaderGraph {
    nodes: HashMap<NodeId, ShaderNode>,
    output: Option<NodeId>,
    next_id: NodeId,
}

impl ShaderGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a node, returning its fresh id.
    pub fn add(&mut self, node: ShaderNode) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id, node);
        id
    }

    /// Insert a node at a caller-chosen id (used when loading an authored graph).
    pub fn insert(&mut self, id: NodeId, node: ShaderNode) {
        self.next_id = self.next_id.max(id + 1);
        self.nodes.insert(id, node);
    }

    /// Set the node whose value the fragment shader returns.
    pub fn set_output(&mut self, id: NodeId) {
        self.output = Some(id);
    }

    /// Compile the graph to a self-contained WGSL fragment shader.
    pub fn compile_wgsl(&self) -> Result<String, ShaderGraphError> {
        let output = self.output.ok_or(ShaderGraphError::NoOutput)?;
        let mut body = String::new();
        let mut emitted = HashMap::new();
        let mut stack = Vec::new();
        let expr = self.emit(output, &mut body, &mut emitted, &mut stack)?;
        Ok(format!(
            "@fragment\nfn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {{\n{body}    return {expr};\n}}\n"
        ))
    }

    fn emit(
        &self,
        id: NodeId,
        body: &mut String,
        emitted: &mut HashMap<NodeId, String>,
        stack: &mut Vec<NodeId>,
    ) -> Result<String, ShaderGraphError> {
        if let Some(name) = emitted.get(&id) {
            return Ok(name.clone());
        }
        if stack.contains(&id) {
            return Err(ShaderGraphError::Cycle(id));
        }
        stack.push(id);
        let node = self
            .nodes
            .get(&id)
            .ok_or(ShaderGraphError::MissingNode(id))?
            .clone();
        let rhs = match node {
            ShaderNode::Color(c) => format!(
                "vec4<f32>({}, {}, {}, {})",
                wgsl_f32(c[0]),
                wgsl_f32(c[1]),
                wgsl_f32(c[2]),
                wgsl_f32(c[3])
            ),
            ShaderNode::Scalar(s) => {
                let v = wgsl_f32(s);
                format!("vec4<f32>({v}, {v}, {v}, {v})")
            }
            ShaderNode::Uv => "vec4<f32>(uv, 0.0, 1.0)".to_string(),
            ShaderNode::Add(a, b) => {
                let a = self.emit(a, body, emitted, stack)?;
                let b = self.emit(b, body, emitted, stack)?;
                format!("{a} + {b}")
            }
            ShaderNode::Multiply(a, b) => {
                let a = self.emit(a, body, emitted, stack)?;
                let b = self.emit(b, body, emitted, stack)?;
                format!("{a} * {b}")
            }
            ShaderNode::Mix { a, b, t } => {
                let a = self.emit(a, body, emitted, stack)?;
                let b = self.emit(b, body, emitted, stack)?;
                let t = self.emit(t, body, emitted, stack)?;
                format!("mix({a}, {b}, vec4<f32>({t}.x))")
            }
        };
        stack.pop();
        let var = format!("n{id}");
        body.push_str(&format!("    let {var} = {rhs};\n"));
        emitted.insert(id, var.clone());
        Ok(var)
    }
}

/// Format an `f32` as a WGSL float literal (always with a decimal point, so
/// `1.0` does not become the integer `1`).
fn wgsl_f32(value: f32) -> String {
    let text = format!("{value:?}");
    if text.contains('.') || text.contains('e') || text.contains("inf") || text.contains("NaN") {
        text
    } else {
        format!("{text}.0")
    }
}

#[cfg(test)]
#[path = "tests/graph/mod.rs"]
mod tests;
