use super::*;

#[test]
fn authored_descriptor_decodes_typed_properties_samplers_and_passes() {
    let source = r#"
type = "acacia.material.materialshader"
schema = 1
shader = "11111111-1111-1111-1111-111111111111"

[[properties]]
kind = "color"
name = "base_color"
default = [1.0, 0.5, 0.25, 1.0]

[[properties]]
kind = "texture2d"
name = "albedo_texture"
sampler = "main_sampler"
color_space = "srgb"

[[samplers]]
name = "main_sampler"

[samplers.state]
wrap_u = "clamp"

[[passes]]
name = "surface"
phase = "opaque"
vertex_entry = "vs_surface"
fragment_entry = "fs_surface"
cull = "back"
"#;
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    let descriptor: MaterialShaderDescriptor = acacia_binary::from_value(value).unwrap();

    assert_eq!(descriptor.schema, MATERIAL_SHADER_SCHEMA);
    assert_eq!(descriptor.properties.len(), 2);
    assert!(matches!(
        &descriptor.properties[0],
        MaterialPropertyDescriptor::Color { name, default }
            if name == "base_color" && *default == [1.0, 0.5, 0.25, 1.0]
    ));
    assert!(matches!(
        &descriptor.properties[1],
        MaterialPropertyDescriptor::Texture2d {
            name,
            sampler,
            color_space: MaterialTextureColorSpace::Srgb,
            ..
        } if name == "albedo_texture" && sampler == "main_sampler"
    ));
    assert_eq!(
        descriptor.samplers[0].state.wrap_u,
        crate::SamplerWrap::Clamp
    );
    assert_eq!(descriptor.passes[0].phase, MaterialPassPhase::Opaque);
    assert_eq!(descriptor.passes[0].cull, MaterialCullMode::Back);
}
