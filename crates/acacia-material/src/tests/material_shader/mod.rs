use super::*;

#[test]
fn streaming_binding_signature_preserves_the_existing_wire_hash() {
    for count in [0, 1, 2, 33] {
        let properties: Vec<_> = (0..count)
            .map(|i| MaterialProperty::Float {
                name: format!("surface_{}_roughness", "x".repeat(i)),
                offset: i as u32 * 4,
                default: 0.,
            })
            .collect();
        let mut bytes = Vec::from(PROJECT_MATERIAL_BINDING_DOMAIN);
        for property in &properties {
            bytes.extend_from_slice(property.kind_name().as_bytes());
            bytes.push(b':');
            bytes.extend_from_slice(property.name().as_bytes());
            bytes.push(0);
        }
        assert_eq!(
            material_binding_signature(&properties),
            xxhash_rust::xxh64::xxh64(&bytes, 0)
        );
    }
}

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
