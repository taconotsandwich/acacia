use super::*;

fn sample_reflection() -> (ShaderGraphReflection, AssetId) {
    let texture = AssetId::new();
    (
        ShaderGraphReflection {
            master: ShaderGraphMaster::Unlit,
            uniform_size: 32,
            alpha_cutoff_offset: 16,
            uniform_defaults: [0.25f32, 0.5, 0.75, 1.0, 0.0, 0.0, 0.0, 0.0]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect(),
            uniforms: vec![ShaderGraphUniform {
                name: "Tint".to_owned(),
                property_type: ShaderGraphPropertyType::Color,
                offset: 0,
                size: 16,
            }],
            textures: vec![ShaderGraphTexture {
                name: "Albedo".to_owned(),
                property_type: ShaderGraphPropertyType::Texture2D,
                color_space: Default::default(),
                texture_binding: 1,
                sampler_binding: 2,
                default_asset: Some(texture),
            }],
        },
        texture,
    )
}

#[test]
fn reflection_round_trips() {
    let (reflection, _) = sample_reflection();
    let encoded = reflection.encode().unwrap();
    assert_eq!(ShaderGraphReflection::decode(&encoded).unwrap(), reflection);
}

#[test]
fn reflection_round_trips_without_authored_defaults() {
    let (mut reflection, _) = sample_reflection();
    reflection.uniform_defaults.fill(0);
    reflection.textures[0].default_asset = None;

    let encoded = reflection.encode().unwrap();
    assert_eq!(ShaderGraphReflection::decode(&encoded).unwrap(), reflection);
}

#[test]
fn reflection_loader_records_default_texture_dependencies() {
    let (reflection, texture) = sample_reflection();
    let encoded = reflection.encode().unwrap();
    let mut context = LoadContext::new(AssetId::new());

    let loaded = ShaderGraphReflectionLoader.load(&encoded, &mut context).unwrap();

    assert_eq!(loaded, reflection);
    assert_eq!(context.dependencies, vec![texture]);
}

#[test]
fn reflection_loader_does_not_record_dependencies_from_rejected_bytes() {
    let (reflection, _) = sample_reflection();
    let mut encoded = reflection.encode().unwrap();
    encoded.push(0xff);
    let mut context = LoadContext::new(AssetId::new());

    ShaderGraphReflectionLoader.load(&encoded, &mut context).unwrap_err();

    assert!(context.dependencies.is_empty());
}

#[test]
fn reflection_rejects_mismatched_uniform_defaults_length() {
    let reflection = ShaderGraphReflection {
        master: ShaderGraphMaster::Unlit,
        uniform_size: 16,
        alpha_cutoff_offset: 0,
        uniform_defaults: vec![0; 16],
        uniforms: Vec::new(),
        textures: Vec::new(),
    };
    let mut encoded = reflection.encode().unwrap();
    encoded[15..19].copy_from_slice(&15u32.to_le_bytes());

    let error = ShaderGraphReflection::decode(&encoded).unwrap_err();
    assert!(error.to_string().contains("uniform defaults length"));
}

#[test]
fn reflection_encode_requires_exact_uniform_defaults_length() {
    let reflection = ShaderGraphReflection {
        master: ShaderGraphMaster::Unlit,
        uniform_size: 16,
        alpha_cutoff_offset: 0,
        uniform_defaults: vec![0; 15],
        uniforms: Vec::new(),
        textures: Vec::new(),
    };

    let error = reflection.encode().unwrap_err();
    assert!(error.to_string().contains("uniform defaults length"));
}

#[test]
fn default_texture_asset_marker_and_id_are_validated() {
    let mut invalid_marker = Reader::new(&[2]);
    assert!(
        read_default_asset(&mut invalid_marker)
            .unwrap_err()
            .to_string()
            .contains("marker")
    );

    let mut invalid_id_bytes = Writer::<ShaderGraphReflectionError>::default();
    invalid_id_bytes
        .optional_string(Some("not-an-asset-id"), "default texture asset")
        .unwrap();
    let invalid_id_bytes = invalid_id_bytes.into_vec();
    let mut invalid_id = Reader::new(&invalid_id_bytes);
    assert!(
        read_default_asset(&mut invalid_id)
            .unwrap_err()
            .to_string()
            .contains("invalid default texture asset")
    );

    let mut nil_bytes = Writer::<ShaderGraphReflectionError>::default();
    nil_bytes
        .optional_string(Some(&AssetId::NIL.to_string()), "default texture asset")
        .unwrap();
    let nil_bytes = nil_bytes.into_vec();
    let mut nil = Reader::new(&nil_bytes);
    assert!(
        read_default_asset(&mut nil)
            .unwrap_err()
            .to_string()
            .contains("cannot be nil")
    );
}

#[test]
fn reflection_encode_rejects_nil_default_texture_asset() {
    let (mut reflection, _) = sample_reflection();
    reflection.textures[0].default_asset = Some(AssetId::NIL);

    let error = reflection.encode().unwrap_err();
    assert!(error.to_string().contains("cannot be nil"));
}

#[test]
fn reflection_round_trips_both_texture_colour_spaces() {
    for color_space in [TextureColorSpace::Srgb, TextureColorSpace::Linear] {
        let (mut reflection, _) = sample_reflection();
        reflection.textures[0].color_space = color_space;
        let encoded = reflection.encode().unwrap();
        assert_eq!(ShaderGraphReflection::decode(&encoded).unwrap(), reflection);
    }
}

#[test]
fn reflection_rejects_unknown_texture_colour_space() {
    let (mut reflection, _) = sample_reflection();
    reflection.textures[0].default_asset = None;
    let mut encoded = reflection.encode().unwrap();
    let color_space = encoded.len() - 2;
    encoded[color_space] = 2;
    assert!(
        ShaderGraphReflection::decode(&encoded)
            .unwrap_err()
            .to_string()
            .contains("colour space")
    );
}

#[test]
fn reflection_rejects_the_previous_version() {
    let (reflection, _) = sample_reflection();
    let mut encoded = reflection.encode().unwrap();
    encoded[4..6].copy_from_slice(&2u16.to_le_bytes());
    assert!(
        ShaderGraphReflection::decode(&encoded)
            .unwrap_err()
            .to_string()
            .contains("unsupported shader graph reflection version")
    );
}
