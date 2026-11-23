use super::*;
use acacia_shader::{ShaderGraphPropertyType, ShaderGraphTexture, ShaderGraphUniform};

fn reflection(default_texture: Option<AssetId>) -> Arc<ShaderGraphReflection> {
    let mut defaults = vec![0; 80];
    write_f32s(&mut defaults, 0, &[0.5]);
    write_f32s(&mut defaults, 8, &[1.0, 2.0]);
    write_f32s(&mut defaults, 16, &[3.0, 4.0, 5.0]);
    write_f32s(&mut defaults, 32, &[6.0, 7.0, 8.0, 9.0]);
    write_f32s(&mut defaults, 48, &[0.1, 0.2, 0.3, 1.0]);
    Arc::new(ShaderGraphReflection {
        master: ShaderGraphMaster::Unlit,
        uniform_size: 80,
        alpha_cutoff_offset: 64,
        uniform_defaults: defaults,
        uniforms: vec![
            uniform("Scalar", ShaderGraphPropertyType::Float, 0, 4),
            uniform("Pair", ShaderGraphPropertyType::Vec2, 8, 8),
            uniform("Triple", ShaderGraphPropertyType::Vec3, 16, 12),
            uniform("Vector", ShaderGraphPropertyType::Vec4, 32, 16),
            uniform("Tint", ShaderGraphPropertyType::Color, 48, 16),
        ],
        textures: vec![
            ShaderGraphTexture {
                name: "Albedo".to_owned(),
                property_type: ShaderGraphPropertyType::Texture2D,
                color_space: Default::default(),
                texture_binding: 1,
                sampler_binding: 2,
                default_asset: default_texture,
            },
            ShaderGraphTexture {
                name: "Detail".to_owned(),
                property_type: ShaderGraphPropertyType::Texture2D,
                color_space: Default::default(),
                texture_binding: 3,
                sampler_binding: 4,
                default_asset: None,
            },
        ],
    })
}

fn uniform(name: &str, property_type: ShaderGraphPropertyType, offset: u32, size: u32) -> ShaderGraphUniform {
    ShaderGraphUniform {
        name: name.to_owned(),
        property_type,
        offset,
        size,
    }
}

fn write_f32s(bytes: &mut [u8], offset: usize, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        let start = offset + index * std::mem::size_of::<f32>();
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn pending(properties: HashMap<String, Value>, textures: HashMap<String, AssetId>) -> ShaderGraphMaterial {
    ShaderGraphMaterial::pending(
        AssetId::new(),
        AlphaMode::Opaque,
        false,
        PendingShaderGraphMaterial { properties, textures },
    )
}

fn resolved() -> ShaderGraphMaterial {
    pending(HashMap::new(), HashMap::new())
        .resolve(reflection(None), HashMap::new())
        .unwrap()
}

#[test]
fn resolve_applies_reflected_defaults_before_explicit_overrides() {
    let reflection = reflection(None);
    let mut properties = HashMap::new();
    properties.insert("Scalar".to_owned(), Value::Float(2.5));

    let material = pending(properties, HashMap::new())
        .resolve(Arc::clone(&reflection), HashMap::new())
        .unwrap();

    let mut expected = reflection.uniform_defaults.clone();
    expected[..4].copy_from_slice(&2.5f32.to_le_bytes());
    assert_eq!(material.uniform_bytes(), expected);
}

#[test]
fn property_values_require_reflected_type_and_shape_without_mutation() {
    let mut material = resolved();
    let original = material.uniform_bytes().to_vec();
    let invalid = [
        ("Pair", Value::Float(1.0), "scalar for vector"),
        ("Scalar", Value::List(vec![Value::Float(1.0)]), "array for scalar"),
        ("Pair", Value::List(vec![Value::Float(1.0)]), "wrong arity"),
        (
            "Pair",
            Value::List(vec![Value::List(vec![Value::Float(1.0)]), Value::Float(2.0)]),
            "nested array",
        ),
        ("Scalar", Value::Float(f64::NAN), "non-finite f64"),
        ("Scalar", Value::Float(f64::MAX), "non-finite f32 conversion"),
        (
            "Pair",
            Value::List(vec![Value::Float(1.0), Value::Float(f64::INFINITY)]),
            "non-finite vector element",
        ),
        ("Albedo", Value::Float(1.0), "texture through property setter"),
        ("Unknown", Value::Float(1.0), "unknown property"),
    ];

    for (name, value, reason) in invalid {
        assert!(material.set_property_value(name, &value).is_err(), "{reason}");
        assert_eq!(material.uniform_bytes(), original, "{reason}");
    }

    material.set_property_value("Scalar", &Value::Int(3)).unwrap();
    assert_eq!(material.get_uniform_bytes("Scalar").unwrap(), &3.0f32.to_le_bytes());
}

#[test]
fn numeric_arrays_encode_exact_reflected_arities() {
    for (property_type, count) in [
        (ShaderGraphPropertyType::Vec2, 2_usize),
        (ShaderGraphPropertyType::Vec3, 3_usize),
        (ShaderGraphPropertyType::Vec4, 4_usize),
        (ShaderGraphPropertyType::Color, 4_usize),
    ] {
        let value = Value::List((0..count).map(|value| Value::Int(value as i64)).collect());
        assert_eq!(
            encode_property(&value, "Value", property_type).unwrap().len(),
            count * 4
        );
    }
}

#[test]
fn raw_uniform_writes_require_exact_size_without_mutation() {
    let mut material = resolved();
    let original = material.uniform_bytes().to_vec();

    assert!(material.set_uniform_bytes("Pair", &[0; 4]).is_err());
    assert_eq!(material.uniform_bytes(), original);
    assert!(material.set_uniform_bytes("Pair", &[0; 12]).is_err());
    assert_eq!(material.uniform_bytes(), original);

    let exact = [9.0f32.to_le_bytes(), 10.0f32.to_le_bytes()].concat();
    material.set_uniform_bytes("Pair", &exact).unwrap();
    assert_eq!(material.get_uniform_bytes("Pair").unwrap(), exact);
}

fn texture_handles(name: &str, id: AssetId) -> HashMap<String, Handle<Texture>> {
    let mut handles = HashMap::new();
    handles.insert(name.to_owned(), Handle::new(id));
    handles
}

#[test]
fn resolve_selects_reflected_default_texture() {
    let default = AssetId::new();
    let material = pending(HashMap::new(), HashMap::new())
        .resolve(reflection(Some(default)), texture_handles("Albedo", default))
        .unwrap();
    assert_eq!(material.texture_handle("Albedo").unwrap().id(), default);
}

#[test]
fn resolve_prefers_explicit_texture_over_reflected_default() {
    let default = AssetId::new();
    let explicit = AssetId::new();
    let mut authored = HashMap::new();
    authored.insert("Albedo".to_owned(), explicit);

    let material = pending(HashMap::new(), authored)
        .resolve(reflection(Some(default)), texture_handles("Albedo", explicit))
        .unwrap();
    assert_eq!(material.texture_handle("Albedo").unwrap().id(), explicit);
}

#[test]
fn resolve_rejects_missing_or_mismatched_effective_texture_handles() {
    let default = AssetId::new();
    assert!(
        pending(HashMap::new(), HashMap::new())
            .resolve(reflection(Some(default)), HashMap::new())
            .is_err()
    );
    assert!(
        pending(HashMap::new(), HashMap::new())
            .resolve(reflection(Some(default)), texture_handles("Albedo", AssetId::new()),)
            .is_err()
    );

    let explicit = AssetId::new();
    let mut authored = HashMap::new();
    authored.insert("Albedo".to_owned(), explicit);
    assert!(
        pending(HashMap::new(), authored.clone())
            .resolve(reflection(Some(default)), HashMap::new())
            .is_err()
    );
    assert!(
        pending(HashMap::new(), authored)
            .resolve(reflection(Some(default)), texture_handles("Albedo", default),)
            .is_err()
    );
}

#[test]
fn resolve_rejects_unknown_uniform_and_unconfigured_texture_handles() {
    for name in ["Unknown", "Scalar", "Detail"] {
        assert!(
            pending(HashMap::new(), HashMap::new())
                .resolve(reflection(None), texture_handles(name, AssetId::new()),)
                .is_err()
        );
    }

    for name in ["Unknown", "Scalar"] {
        let mut authored = HashMap::new();
        authored.insert(name.to_owned(), AssetId::new());
        assert!(
            pending(HashMap::new(), authored)
                .resolve(reflection(None), HashMap::new())
                .is_err()
        );
    }
}

#[test]
fn resolve_allows_omission_without_explicit_or_default_asset() {
    let material = pending(HashMap::new(), HashMap::new())
        .resolve(reflection(None), HashMap::new())
        .unwrap();
    assert!(material.texture_handle("Albedo").is_none());
    assert!(material.texture_handle("Detail").is_none());
}

#[test]
fn resolve_rejects_malformed_reflection_defaults() {
    let mut reflection = (*reflection(None)).clone();
    reflection.uniform_defaults.pop();
    assert!(
        pending(HashMap::new(), HashMap::new())
            .resolve(Arc::new(reflection), HashMap::new())
            .is_err()
    );
}
