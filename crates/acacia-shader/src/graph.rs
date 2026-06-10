//! A small shader node graph that compiles to a WGSL fragment shader.
//!
//! This is the data model + codegen behind a visual shader-graph editor: nodes
//! describe constant colors/scalars, interpolated UVs, and arithmetic, and the
//! graph compiles to a `@fragment` entry point returning the output color. The
//! visual canvas is a UI on top of this; the compile is the substance and is
//! what the editor route and any headless tooling drive.

use std::collections::HashMap;
use std::fmt;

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderGraphError {
    /// No output node was set.
    NoOutput,
    /// A node referenced an id that is not in the graph.
    MissingNode(NodeId),
    /// The graph contains a cycle through this node.
    Cycle(NodeId),
}

impl fmt::Display for ShaderGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShaderGraphError::NoOutput => write!(f, "shader graph has no output node"),
            ShaderGraphError::MissingNode(id) => {
                write!(f, "shader graph references missing node {id}")
            }
            ShaderGraphError::Cycle(id) => write!(f, "shader graph has a cycle through node {id}"),
        }
    }
}

impl std::error::Error for ShaderGraphError {}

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
mod tests {
    use super::*;

    #[test]
    fn compiles_a_multiply_of_color_and_uv() {
        let mut graph = ShaderGraph::new();
        let color = graph.add(ShaderNode::Color([1.0, 0.0, 0.0, 1.0]));
        let uv = graph.add(ShaderNode::Uv);
        let product = graph.add(ShaderNode::Multiply(color, uv));
        graph.set_output(product);

        let wgsl = graph.compile_wgsl().expect("compile");
        assert!(wgsl.contains("@fragment"));
        assert!(wgsl.contains("fn fs_main"));
        assert!(wgsl.contains("vec4<f32>(1.0, 0.0, 0.0, 1.0)"));
        assert!(wgsl.contains("vec4<f32>(uv, 0.0, 1.0)"));
        assert!(wgsl.contains(" * "));
        assert!(wgsl.contains(&format!("return n{product};")));
    }

    #[test]
    fn shared_inputs_are_emitted_once() {
        let mut graph = ShaderGraph::new();
        let c = graph.add(ShaderNode::Color([0.5, 0.5, 0.5, 1.0]));
        let sum = graph.add(ShaderNode::Add(c, c));
        graph.set_output(sum);
        let wgsl = graph.compile_wgsl().unwrap();
        // The shared color node appears as a single `let n0 = ...;` binding.
        assert_eq!(wgsl.matches("let n0 =").count(), 1);
    }

    #[test]
    fn mix_node_and_scalar_compile() {
        let mut graph = ShaderGraph::new();
        let a = graph.add(ShaderNode::Color([0.0; 4]));
        let b = graph.add(ShaderNode::Color([1.0; 4]));
        let t = graph.add(ShaderNode::Scalar(0.25));
        let m = graph.add(ShaderNode::Mix { a, b, t });
        graph.set_output(m);
        let wgsl = graph.compile_wgsl().unwrap();
        assert!(wgsl.contains("mix("));
        assert!(wgsl.contains("0.25"));
    }

    #[test]
    fn missing_output_cycle_and_missing_node_error() {
        let empty = ShaderGraph::new();
        assert_eq!(empty.compile_wgsl(), Err(ShaderGraphError::NoOutput));

        let mut missing = ShaderGraph::new();
        missing.set_output(7);
        assert_eq!(
            missing.compile_wgsl(),
            Err(ShaderGraphError::MissingNode(7))
        );

        // A node that references itself is a cycle.
        let mut cyclic = ShaderGraph::new();
        cyclic.insert(0, ShaderNode::Add(0, 0));
        cyclic.set_output(0);
        assert_eq!(cyclic.compile_wgsl(), Err(ShaderGraphError::Cycle(0)));
    }
}
