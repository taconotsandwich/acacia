use super::*;

fn decode_reflection(output: &GraphCompileOutput) -> ShaderGraphReflection {
    let reflection = output
        .auxiliary_outputs
        .iter()
        .find(|auxiliary| auxiliary.type_name == "acacia.shader.shadergraphreflection")
        .expect("compiled graph contains reflection");
    ShaderGraphReflection::decode(&reflection.bytes).expect("reflection decodes")
}

#[test]
fn variable_defaults_are_baked_into_reflection_and_dependencies() {
    let mut uniform_sample = unlit_parameter_sample();
    let tint = [0.25, 0.5, 0.75, 1.0];
    set_variable_default(&mut uniform_sample.graph, uniform_sample.tint, GraphValue::Color(tint));

    let (uniform_output, diagnostics, dependencies) =
        compile_with_dependencies(&uniform_sample.graph).expect("uniform default compiles");
    assert!(diagnostics.is_empty());
    assert!(dependencies.is_empty());
    let uniform_reflection = decode_reflection(&uniform_output);
    let mut expected = tint
        .into_iter()
        .flat_map(|value| (value as f32).to_le_bytes())
        .collect::<Vec<_>>();
    expected.resize(32, 0);
    assert_eq!(uniform_reflection.alpha_cutoff_offset, 16);
    assert_eq!(uniform_reflection.uniform_defaults, expected);
    assert_eq!(
        uniform_reflection.uniform_defaults.len(),
        uniform_reflection.uniform_size as usize
    );

    let mut texture_sample = texture_sample_graph();
    let texture = AssetId::new();
    set_variable_default(
        &mut texture_sample.graph,
        texture_sample.texture_variable,
        GraphValue::Asset(GraphAssetValue {
            asset: texture,
            expected: None,
        }),
    );

    let (texture_output, diagnostics, dependencies) =
        compile_with_dependencies(&texture_sample.graph).expect("texture default compiles");
    assert!(diagnostics.is_empty());
    assert_eq!(dependencies, vec![texture]);
    let texture_reflection = decode_reflection(&texture_output);
    assert_eq!(texture_reflection.textures[0].default_asset, Some(texture));
}
