use acacia_core::{AssetId, AssetRef, Color, TextureColorSpace};
use acacia_render::material::{
    MaterialInstanceDescriptor, MaterialProperty, MaterialPropertyKind, MaterialShader, MaterialTextureBinding,
};
use acacia_value::Value;

use crate::{MaterialInstanceCompileError, compile_material_instance_descriptor};

fn shader() -> (AssetId, MaterialShader) {
    let id = AssetId::new();
    (
        id,
        MaterialShader {
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 32,
            uniform_visibility: acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
            properties: vec![
                MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 0, Value::Color(Color::WHITE)),
                MaterialProperty::uniform("rim_width", MaterialPropertyKind::Float, 16, Value::from_f32(0.25)),
                MaterialProperty::uniform("enabled", MaterialPropertyKind::Bool, 20, Value::Bool(true)),
                MaterialProperty::uniform("mode", MaterialPropertyKind::Int, 24, Value::Int(-1)),
                MaterialProperty::texture_binding(
                    "albedo_texture",
                    AssetId::NIL,
                    MaterialTextureBinding {
                        binding: 1,
                        sampler_binding: 2,
                        visibility: acacia_rhi::ShaderStages::FRAGMENT,
                        color_space: TextureColorSpace::Srgb,
                    },
                ),
            ],
            samplers: Vec::new(),
            passes: Vec::new(),
        },
    )
}

fn descriptor(shader_id: AssetId) -> MaterialInstanceDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_INSTANCE_SCHEMA,
        "shader": shader_id,
        "properties": {
            "tint": {"color": {"r": 1.0, "g": 0.5, "b": 0.25, "a": 1.0}},
            "rim_width": {"float": 2.0},
            "mode": {"int": -4},
            "albedo_texture": {"asset": "44444444-4444-4444-4444-444444444444"}
        }
    }))
    .unwrap()
}

#[test]
fn compiler_bakes_overrides_defaults_and_texture_bindings() {
    let (shader_id, shader) = shader();
    let compiled = compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &shader).unwrap();

    let words = acacia_render::engine::material_instance_uniform_words(&compiled);
    let textures = acacia_render::engine::material_instance_textures(&compiled);
    assert_eq!(
        acacia_render::engine::material_instance_shader(&compiled).id(),
        shader_id
    );
    assert_eq!(
        acacia_render::engine::material_instance_shader_descriptor_digest(&compiled),
        [3; 32]
    );
    assert_eq!(words.len(), 8);
    assert_eq!(words[0], 1.0f32.to_bits());
    assert_eq!(words[1], 0.5f32.to_bits());
    assert_eq!(words[2], 0.25f32.to_bits());
    assert_eq!(words[3], 1.0f32.to_bits());
    assert_eq!(words[4], 2.0f32.to_bits());
    assert_eq!(words[5], 1);
    assert_eq!(words[6], (-4_i32) as u32);
    assert_eq!(textures[0].name, "albedo_texture");
    assert_eq!(textures[0].binding, 1);
    assert_eq!(textures[0].sampler_binding, 2);
    assert_ne!(
        acacia_render::engine::material_instance_value_digest(&compiled),
        [0; 32]
    );
}

#[test]
fn compiler_rejects_unknown_and_mistyped_overrides() {
    let (shader_id, shader) = shader();
    let mut unknown = descriptor(shader_id);
    unknown.properties.insert("not_declared".to_string(), Value::Bool(true));
    let error = compile_material_instance_descriptor(&unknown, shader_id, &shader).unwrap_err();
    assert!(
        matches!(&error, MaterialInstanceCompileError::UnknownProperty { name } if name == "not_declared"),
        "{error:?}"
    );

    let mut wrong_type = descriptor(shader_id);
    wrong_type.properties.insert("enabled".to_string(), Value::Int(1));
    let error = compile_material_instance_descriptor(&wrong_type, shader_id, &shader).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialInstanceCompileError::InvalidPropertyValue { property, detail }
                if property == "enabled" && detail.contains("expected bool")
        ),
        "{error:?}"
    );
}

#[test]
fn compiler_digest_tracks_values_and_shader_schema() {
    let (shader_id, shader) = shader();
    let base = compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &shader).unwrap();

    let mut changed_values = descriptor(shader_id);
    changed_values
        .properties
        .insert("rim_width".to_string(), Value::from_f32(3.0));
    let changed_values = compile_material_instance_descriptor(&changed_values, shader_id, &shader).unwrap();
    assert_ne!(
        acacia_render::engine::material_instance_value_digest(&base),
        acacia_render::engine::material_instance_value_digest(&changed_values)
    );

    let mut changed_shader = shader.clone();
    changed_shader.descriptor_digest = [9; 32];
    let changed_shader =
        compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &changed_shader).unwrap();
    assert_ne!(
        acacia_render::engine::material_instance_value_digest(&base),
        acacia_render::engine::material_instance_value_digest(&changed_shader)
    );
}

#[test]
fn compiler_accepts_canonical_color_and_rejects_out_of_range_integers() {
    let (shader_id, shader) = shader();
    let mut descriptor = descriptor(shader_id);
    descriptor
        .properties
        .insert("tint".to_string(), Value::Color(Color::new(1.0, 0.5, 0.0, 1.0)));

    let compiled = compile_material_instance_descriptor(&descriptor, shader_id, &shader).unwrap();
    assert_eq!(
        &acacia_render::engine::material_instance_uniform_words(&compiled)[..4],
        &[1.0f32.to_bits(), 0.5f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits()]
    );

    descriptor
        .properties
        .insert("mode".to_string(), Value::Int(i64::from(i32::MAX) + 1));
    let error = compile_material_instance_descriptor(&descriptor, shader_id, &shader).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialInstanceCompileError::InvalidPropertyValue { property, detail }
                if property == "mode" && detail.contains("out of i32 range")
        ),
        "{error:?}"
    );
}
