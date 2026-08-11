use super::*;
use acacia_shader::ShaderGraphTexture;

fn reflection(texture_binding: u32) -> ShaderGraphReflection {
    ShaderGraphReflection {
        master: acacia_shader::ShaderGraphMaster::Unlit,
        uniform_size: 0,
        uniform_defaults: Vec::new(),
        uniforms: Vec::new(),
        textures: vec![ShaderGraphTexture {
            name: "albedo".to_owned(),
            property_type: ShaderGraphPropertyType::Texture2D,
            texture_binding,
            sampler_binding: texture_binding + 1,
            default_asset: None,
        }],
    }
}

#[test]
fn reflected_layout_identity_tracks_bindings_not_property_names() {
    let first = ReflectedLayoutSignature::from_reflection(&reflection(1));
    let mut renamed = reflection(1);
    renamed.textures[0].name = "base_color".to_owned();
    let renamed = ReflectedLayoutSignature::from_reflection(&renamed);
    let moved = ReflectedLayoutSignature::from_reflection(&reflection(3));

    assert_eq!(first, renamed);
    assert_ne!(first, moved);

    let mut ordered = reflection(1);
    ordered.textures.push(ShaderGraphTexture {
        name: "normal".to_owned(),
        property_type: ShaderGraphPropertyType::Texture2D,
        texture_binding: 3,
        sampler_binding: 4,
        default_asset: None,
    });
    let ordered_signature = ReflectedLayoutSignature::from_reflection(&ordered);
    ordered.textures.reverse();
    assert_eq!(ordered_signature, ReflectedLayoutSignature::from_reflection(&ordered));
}

#[test]
fn reflected_layout_rejects_binding_collisions_before_gpu_creation() {
    let mut collision = reflection(0);
    collision.uniform_size = 16;
    collision.uniform_defaults = vec![0; 16];
    collision.uniforms.push(acacia_shader::ShaderGraphUniform {
        name: "tint".to_owned(),
        property_type: ShaderGraphPropertyType::Color,
        offset: 0,
        size: 16,
    });

    let error = validate_reflected_layout(&collision).unwrap_err();
    assert!(error.contains("binding 0"), "{error}");
}
