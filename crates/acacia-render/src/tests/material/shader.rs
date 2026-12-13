use acacia_core::Color;
use acacia_value::Value;

use super::*;

#[test]
fn streaming_binding_signature_preserves_the_existing_wire_hash() {
    for count in [0, 1, 2, 33] {
        let properties: Vec<_> = (0..count)
            .map(|i| {
                MaterialProperty::uniform(
                    format!("surface_{}_roughness", "x".repeat(i)),
                    MaterialPropertyKind::Float,
                    i as u32 * 4,
                    Value::from_f32(0.),
                )
            })
            .collect();
        let mut bytes = Vec::from(b"Acacia.ProjectMaterial\0".as_slice());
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
schema = {schema}
shader = "11111111-1111-1111-1111-111111111111"

[[properties]]
kind = "color"
name = "base_color"
default = { color = { r = 1.0, g = 0.5, b = 0.25, a = 1.0 } }

[[properties]]
kind = "texture"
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
    let source = source.replace("{schema}", &MATERIAL_SHADER_SCHEMA.to_string());
    let value = toml::from_str::<acacia_binary::Value>(&source).unwrap();
    let descriptor: MaterialShaderDescriptor = acacia_binary::from_value(value).unwrap();

    assert_eq!(descriptor.schema, MATERIAL_SHADER_SCHEMA);
    assert_eq!(descriptor.properties.len(), 2);
    assert_eq!(descriptor.properties[0].name, "base_color");
    assert_eq!(descriptor.properties[0].kind, MaterialPropertyKind::Color);
    assert_eq!(
        descriptor.properties[0].resolved_default().unwrap(),
        Value::Color(Color::new(1.0, 0.5, 0.25, 1.0))
    );
    assert_eq!(descriptor.properties[1].name, "albedo_texture");
    assert_eq!(descriptor.properties[1].kind, MaterialPropertyKind::Texture);
    assert_eq!(
        descriptor.properties[1].resolved_default().unwrap(),
        Value::Asset(acacia_core::AssetId::NIL)
    );
    assert_eq!(descriptor.properties[1].sampler.as_deref(), Some("main_sampler"));
    assert_eq!(
        descriptor.properties[1].color_space,
        Some(acacia_core::TextureColorSpace::Srgb)
    );
    assert_eq!(descriptor.samplers[0].state.wrap_u, acacia_core::TextureWrapMode::Clamp);
    assert_eq!(descriptor.passes[0].phase, MaterialPassPhase::Opaque);
    assert_eq!(descriptor.passes[0].cull, MaterialCullMode::Back);
}

#[test]
fn a_vec4_uniform_packs_its_four_components_in_order() {
    let value = Value::Vec4(glam::Vec4::new(1.0, -2.0, 0.5, 8.0));
    let (words, count) = MaterialPropertyKind::Vec4.pack_uniform_words(&value).unwrap();

    assert_eq!(count, 4);
    assert_eq!(
        words,
        [
            1.0_f32.to_bits(),
            (-2.0_f32).to_bits(),
            0.5_f32.to_bits(),
            8.0_f32.to_bits()
        ]
    );
    assert_eq!(
        MaterialPropertyKind::Vec4.unpack_uniform_words(&words[..count]),
        Ok(value)
    );
}

#[test]
fn ui_pass_phase_defaults_depth_write_off() {
    let phase: MaterialPassPhase = serde_json::from_str("\"ui\"").unwrap();
    assert_eq!(phase, MaterialPassPhase::Ui);
    assert!(!phase.default_depth_write());
    assert!(MaterialPassPhase::Opaque.default_depth_write());
}

#[test]
fn texture_default_value_is_nil_and_other_kinds_use_shape_defaults() {
    assert_eq!(
        MaterialPropertyKind::Texture.default_value(),
        Value::Asset(acacia_core::AssetId::NIL)
    );
    for kind in [
        MaterialPropertyKind::Float,
        MaterialPropertyKind::Vec2,
        MaterialPropertyKind::Vec3,
        MaterialPropertyKind::Vec4,
        MaterialPropertyKind::Color,
        MaterialPropertyKind::Int,
        MaterialPropertyKind::UInt,
        MaterialPropertyKind::Bool,
    ] {
        assert_eq!(kind.default_value(), Value::default_for(kind.shape()));
    }
}
