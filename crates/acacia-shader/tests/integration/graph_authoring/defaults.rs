use super::*;
use acacia_shader::ShaderGraphValue;

#[test]
fn variable_defaults_are_baked_into_reflection_and_dependencies() {
    let mut uniform_sample = unlit_parameter_sample();
    let tint = [0.25, 0.5, 0.75, 1.0];
    set_variable_default(&mut uniform_sample.graph, uniform_sample.tint, GraphValue::Color(tint));

    let (uniform_output, diagnostics, dependencies) =
        compile_with_dependencies(&uniform_sample.graph).expect("uniform default compiles");
    assert!(diagnostics.is_empty());
    assert!(dependencies.is_empty());
    let uniform_reflection = &uniform_output.reflection;
    assert_eq!(
        uniform_reflection.uniforms[0].default,
        ShaderGraphValue::Color(tint.map(|value| value as f32))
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
    let texture_reflection = &texture_output.reflection;
    assert_eq!(texture_reflection.textures[0].default_asset, Some(texture));
}
