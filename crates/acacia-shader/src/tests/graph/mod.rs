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
