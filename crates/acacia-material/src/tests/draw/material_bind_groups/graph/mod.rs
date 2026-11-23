use super::*;
use acacia_shader::ShaderGraphTexture;

fn reflection(texture_binding: u32) -> ShaderGraphReflection {
    ShaderGraphReflection {
        master: acacia_shader::ShaderGraphMaster::Unlit,
        uniform_size: 16,
        alpha_cutoff_offset: 0,
        uniform_defaults: vec![0; 16],
        uniforms: Vec::new(),
        textures: vec![ShaderGraphTexture {
            name: "albedo".to_owned(),
            property_type: ShaderGraphPropertyType::Texture2D,
            color_space: Default::default(),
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
        color_space: Default::default(),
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
    let collision = reflection(0);

    let error = validate_reflected_layout(&collision).unwrap_err();
    assert!(error.contains("binding 0"), "{error}");
}

#[test]
fn reflected_uniform_upload_tracks_current_alpha_mode_without_authored_properties() {
    let reflection = reflection(1);
    let mut material = ShaderGraphMaterial::pending(
        AssetId::new(),
        AlphaMode::Cutoff(0.25),
        false,
        crate::shader_graph::PendingShaderGraphMaterial {
            properties: Default::default(),
            textures: Default::default(),
        },
    )
    .resolve(std::sync::Arc::new(reflection.clone()), Default::default())
    .unwrap();

    let mut previous = None;
    for (mode, cutoff) in [
        (AlphaMode::Cutoff(0.25), 0.25f32),
        (AlphaMode::Cutoff(0.75), 0.75),
        (AlphaMode::Opaque, 0.0),
        (AlphaMode::Blend, 0.0),
    ] {
        material.alpha_mode = mode;
        let bytes = reflected_uniform_bytes(&material, &reflection).unwrap();
        assert_eq!(&bytes[..4], &cutoff.to_le_bytes());
        assert_eq!(&bytes[4..], &[0; 12]);
        if mode == AlphaMode::Cutoff(0.75) {
            assert_ne!(Some(&bytes), previous.as_ref());
        }
        previous = Some(bytes);
    }
    assert_eq!(material.uniform_bytes(), &[0; 16]);
}

mod color_space;
