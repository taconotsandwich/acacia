use super::*;

fn uniform(name: &str, kind: MaterialPropertyKind) -> MaterialProperty {
    MaterialProperty::uniform(name, kind, 0, kind.default_value())
}

fn shader(properties: Vec<MaterialProperty>) -> MaterialShader {
    MaterialShader {
        schema: crate::material::MATERIAL_SHADER_SCHEMA,
        shader: acacia_core::AssetRef::new(acacia_core::AssetId::new()),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [0; 32],
        uniform_size: 0,
        uniform_visibility: acacia_rhi::ShaderStages::empty(),
        properties,
        samplers: Vec::new(),
        render: crate::material::MaterialShaderRender::Passes { passes: Vec::new() },
    }
}

#[test]
fn shader_layout_signs_its_properties_under_the_project_domain() {
    let shader = shader(vec![
        uniform("tint", MaterialPropertyKind::Color),
        uniform("roughness", MaterialPropertyKind::Float),
    ]);
    let layout = MaterialBindingLayout::from_shader(&shader);
    assert_eq!(
        layout.signature(),
        xxhash_rust::xxh64::xxh64(b"Acacia.ProjectMaterial\0color:tint\0float:roughness\0", 0)
    );
    assert_eq!(layout.row_count(), 2);
    assert_eq!(
        layout.property(material_property_key("roughness")),
        Ok(MaterialPropertyKind::Float)
    );
    assert_eq!(layout.row(material_property_key("tint")), Ok(0));
    assert_eq!(layout.row(material_property_key("roughness")), Ok(1));
    let mut expected = vec![
        (material_property_key("tint"), MaterialPropertyKind::Color, 0),
        (material_property_key("roughness"), MaterialPropertyKind::Float, 1),
    ];
    expected.sort_by_key(|(key, _, _)| *key);
    assert_eq!(layout.properties().collect::<Vec<_>>(), expected);
}

#[test]
fn row_layout_hashes_its_own_domain_so_equal_rows_sign_apart() {
    let rows = [("base_color", MaterialPropertyKind::Color)];
    let builtin = MaterialBindingLayout::from_rows(b"Acacia.BuiltinMaterial.Pbr\0", &rows);
    let project = MaterialBindingLayout::from_rows(PROJECT_MATERIAL_BINDING_DOMAIN, &rows);
    assert_eq!(
        builtin.signature(),
        xxhash_rust::xxh64::xxh64(b"Acacia.BuiltinMaterial.Pbr\0color:base_color\0", 0)
    );
    assert_ne!(builtin.signature(), project.signature());
    assert_eq!(
        project,
        MaterialBindingLayout::from_shader(&shader(vec![uniform("base_color", MaterialPropertyKind::Color)]))
    );
}

#[test]
fn unknown_key_names_no_property() {
    let layout = MaterialBindingLayout::from_rows(PROJECT_MATERIAL_BINDING_DOMAIN, &[]);
    let key = material_property_key("missing");
    assert_eq!(layout.property(key), Err(MaterialLayoutError::UnknownProperty { key }));
    assert_eq!(layout.row(key), Err(MaterialLayoutError::UnknownProperty { key }));
    assert_eq!(layout.row_count(), 0);
}

#[test]
fn a_repeated_name_collides_and_leaves_the_other_keys_usable() {
    let layout = MaterialBindingLayout::from_rows(
        PROJECT_MATERIAL_BINDING_DOMAIN,
        &[
            ("tint", MaterialPropertyKind::Color),
            ("glow", MaterialPropertyKind::Float),
            ("tint", MaterialPropertyKind::Vec4),
        ],
    );
    let tint = material_property_key("tint");
    assert_eq!(
        layout.property(tint),
        Err(MaterialLayoutError::PropertyKeyCollision { key: tint })
    );
    assert_eq!(
        layout.row(tint),
        Err(MaterialLayoutError::PropertyKeyCollision { key: tint })
    );
    assert_eq!(
        layout.property(material_property_key("glow")),
        Ok(MaterialPropertyKind::Float)
    );
    assert_eq!(layout.row(material_property_key("glow")), Ok(1));
    assert_eq!(layout.row_count(), 3);
    assert_eq!(
        layout.properties().collect::<Vec<_>>(),
        [(material_property_key("glow"), MaterialPropertyKind::Float, 1)]
    );
}

#[test]
fn layout_errors_name_the_key() {
    assert_eq!(
        MaterialLayoutError::UnknownProperty { key: 0x2a }.to_string(),
        "material has no property with key 0x000000000000002a"
    );
    assert_eq!(
        MaterialLayoutError::PropertyKeyCollision { key: 0x2a }.to_string(),
        "two material property names hash to key 0x000000000000002a"
    );
}
