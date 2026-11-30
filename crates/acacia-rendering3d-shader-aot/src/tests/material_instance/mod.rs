use acacia_core::{AssetId, AssetRef};
use acacia_material::{
    MaterialInstanceDescriptor, MaterialProperty, MaterialPropertyValue, MaterialShader,
    MaterialTextureColorSpace,
};

use crate::compile_material_instance_descriptor;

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
            uniform_visibility: acacia_rhi::ShaderStages::VERTEX
                | acacia_rhi::ShaderStages::FRAGMENT,
            properties: vec![
                MaterialProperty::Color {
                    name: "tint".to_string(),
                    offset: 0,
                    default: [1.0; 4],
                },
                MaterialProperty::Float {
                    name: "rim_width".to_string(),
                    offset: 16,
                    default: 0.25,
                },
                MaterialProperty::Bool {
                    name: "enabled".to_string(),
                    offset: 20,
                    default: true,
                },
                MaterialProperty::Sint {
                    name: "mode".to_string(),
                    offset: 24,
                    default: -1,
                },
                MaterialProperty::Texture2d {
                    name: "albedo_texture".to_string(),
                    binding: 1,
                    sampler_binding: 2,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    color_space: MaterialTextureColorSpace::Srgb,
                    default: AssetRef::nil(),
                },
            ],
            samplers: Vec::new(),
            passes: Vec::new(),
        },
    )
}

fn descriptor(shader_id: AssetId) -> MaterialInstanceDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": 1,
        "shader": shader_id,
        "properties": {
            "tint": [1.0, 0.5, 0.25, 1.0],
            "rim_width": 2,
            "mode": -4,
            "albedo_texture": "44444444-4444-4444-4444-444444444444"
        }
    }))
    .unwrap()
}

#[test]
fn compiler_bakes_overrides_defaults_and_texture_bindings() {
    let (shader_id, shader) = shader();
    let compiled =
        compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &shader).unwrap();

    assert_eq!(compiled.shader.id(), shader_id);
    assert_eq!(compiled.shader_descriptor_digest, [3; 32]);
    assert_eq!(compiled.uniform_words.len(), 8);
    assert_eq!(compiled.uniform_words[0], 1.0f32.to_bits());
    assert_eq!(compiled.uniform_words[1], 0.5f32.to_bits());
    assert_eq!(compiled.uniform_words[2], 0.25f32.to_bits());
    assert_eq!(compiled.uniform_words[3], 1.0f32.to_bits());
    assert_eq!(compiled.uniform_words[4], 2.0f32.to_bits());
    assert_eq!(compiled.uniform_words[5], 1);
    assert_eq!(compiled.uniform_words[6], (-4_i32) as u32);
    assert_eq!(compiled.textures[0].name, "albedo_texture");
    assert_eq!(compiled.textures[0].binding, 1);
    assert_eq!(compiled.textures[0].sampler_binding, 2);
    assert_ne!(compiled.value_digest, [0; 32]);
}

#[test]
fn compiler_rejects_unknown_and_mistyped_overrides() {
    let (shader_id, shader) = shader();
    let mut unknown = descriptor(shader_id);
    unknown.properties.insert(
        "not_declared".to_string(),
        MaterialPropertyValue::Bool(true),
    );
    let error = compile_material_instance_descriptor(&unknown, shader_id, &shader).unwrap_err();
    assert!(error.contains("unknown property 'not_declared'"), "{error}");

    let mut wrong_type = descriptor(shader_id);
    wrong_type
        .properties
        .insert("enabled".to_string(), MaterialPropertyValue::Integer(1));
    let error = compile_material_instance_descriptor(&wrong_type, shader_id, &shader).unwrap_err();
    assert!(error.contains("requires a boolean"), "{error}");
}

#[test]
fn compiler_digest_tracks_values_and_shader_schema() {
    let (shader_id, shader) = shader();
    let base =
        compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &shader).unwrap();

    let mut changed_values = descriptor(shader_id);
    changed_values
        .properties
        .insert("rim_width".to_string(), MaterialPropertyValue::Float(3.0));
    let changed_values =
        compile_material_instance_descriptor(&changed_values, shader_id, &shader).unwrap();
    assert_ne!(base.value_digest, changed_values.value_digest);

    let mut changed_shader = shader.clone();
    changed_shader.descriptor_digest = [9; 32];
    let changed_shader =
        compile_material_instance_descriptor(&descriptor(shader_id), shader_id, &changed_shader)
            .unwrap();
    assert_ne!(base.value_digest, changed_shader.value_digest);
}

#[test]
fn compiler_accepts_integer_and_float_vector_elements() {
    let (shader_id, shader) = shader();
    let mut descriptor = descriptor(shader_id);
    descriptor.properties.insert(
        "tint".to_string(),
        MaterialPropertyValue::Vector(vec![
            acacia_material::MaterialNumber::Integer(1),
            acacia_material::MaterialNumber::Float(0.5),
            acacia_material::MaterialNumber::Integer(0),
            acacia_material::MaterialNumber::Float(1.0),
        ]),
    );

    let compiled = compile_material_instance_descriptor(&descriptor, shader_id, &shader).unwrap();
    assert_eq!(
        &compiled.uniform_words[..4],
        &[
            1.0f32.to_bits(),
            0.5f32.to_bits(),
            0.0f32.to_bits(),
            1.0f32.to_bits(),
        ]
    );
}
