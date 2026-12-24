use super::*;

#[test]
fn parse_type_def_primitive() {
    let toml_str = r#"
        [[types]]
        name = "f32"
        kind = "primitive"
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.types.len(), 1);
    assert_eq!(file.types[0].name, "f32");
    assert_eq!(file.types[0].kind, TypeKind::Primitive);
}

#[test]
fn parse_type_def_struct() {
    let toml_str = r#"
        [[types]]
        name = "Vec3"
        kind = "struct"
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
            { name = "z", type = "f32" },
        ]
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.types[0].fields.len(), 3);
    assert_eq!(file.types[0].fields[0].name, "x");
    assert_eq!(file.types[0].fields[0].ty, "f32");
}

#[test]
fn parse_type_def_enum() {
    let toml_str = r#"
        [[types]]
        name = "StatusCode"
        kind = "enum"
        variants = ["Ok", "EntityDead"]
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.types[0].kind, TypeKind::Enum);
    assert_eq!(file.types[0].variants, vec!["Ok", "EntityDead"]);
}

#[test]
fn parse_function() {
    let toml_str = r#"
        [[functions]]
        name = "acacia_entity_create"
        returns = "Entity"
        params = []
        doc = "Create a new entity."
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.functions.len(), 1);
    assert_eq!(file.functions[0].name, "acacia_entity_create");
    assert_eq!(file.functions[0].returns, "Entity");
    assert_eq!(file.functions[0].ffi_mode, FfiCallMode::Direct);
}

#[test]
fn parse_function_ffi_classification() {
    let toml_str = r#"
        [[functions]]
        name = "acacia_transform3d_get"
        returns = "StatusCode"
        ffi_group = "Transform"
        ffi_mode = "snapshot_read"
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.functions[0].ffi_group, "Transform");
    assert_eq!(file.functions[0].ffi_mode, FfiCallMode::SnapshotRead);
}

#[test]
fn parse_function_with_params() {
    let toml_str = r#"
        [[functions]]
        name = "acacia_entity_destroy"
        returns = "StatusCode"
        params = [
            { name = "entity", type = "Entity" },
        ]
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.functions[0].params.len(), 1);
    assert_eq!(file.functions[0].params[0].name, "entity");
    assert_eq!(file.functions[0].params[0].ty, "Entity");
}

#[test]
fn default_returns_is_void() {
    let toml_str = r#"
        [[functions]]
        name = "acacia_error_clear"
        params = []
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.functions[0].returns, "void");
}

#[test]
fn empty_file_parses() {
    let file: ApiFile = toml::from_str("").unwrap();
    assert!(file.types.is_empty());
    assert!(file.functions.is_empty());
}

#[test]
fn round_trip_serialize() {
    let file = ApiFile {
        namespace: None,
        ffi_group: String::new(),
        package: String::new(),
        targets: None,
        library: String::new(),
        types: vec![TypeDef {
            name: "Vec3".to_owned(),
            kind: TypeKind::Struct,
            returns: "void".into(),
            rust_owner: String::new(),
            rust_module: String::new(),
            fields: vec![FieldDesc {
                name: "x".to_owned(),
                ty: "f32".to_owned(),
            }],
            variants: vec![],
            repr: "i32".to_owned(),
            generate_ffi: false,
            layout_hash: false,
            public: false,
            doc: String::new(),
            namespace: String::new(),
            package: String::new(),
            csharp_name: String::new(),
            skip_csharp: false,
            web_borrows: vec![],
        }],
        functions: vec![],
        managed_components: vec![],
        material_slots: vec![],
        material_properties: vec![],
    };
    let serialized = toml::to_string(&file).unwrap();
    let deserialized: ApiFile = toml::from_str(&serialized).unwrap();
    assert_eq!(deserialized.types.len(), 1);
    assert_eq!(deserialized.types[0].name, "Vec3");
}

#[test]
fn parse_managed_component() {
    let toml_str = r#"
        [[managed_components]]
        id = 19
        name = "Rigidbody3D"
        csharp_type = "Rigidbody3D"
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    assert_eq!(file.managed_components.len(), 1);
    assert_eq!(file.managed_components[0].id, 19);
    assert_eq!(file.managed_components[0].name, "Rigidbody3D");
}

#[test]
fn parse_material_properties() {
    let toml_str = r#"
        [[material_properties]]
        material = "Pbr"
        properties = [
            { name = "base_color", kind = "color" },
            { name = "sheen_color", kind = "vec3", activates = true },
            { name = "metallic", kind = "float" },
            { name = "tiling", kind = "vec2" },
            { name = "normal_texture", kind = "texture", slot = 1 },
        ]
    "#;
    let file: ApiFile = toml::from_str(toml_str).unwrap();
    let [entry] = file.material_properties.as_slice() else {
        panic!("one entry: {:?}", file.material_properties);
    };
    assert_eq!(entry.material, "Pbr");
    let properties: Vec<_> = entry
        .properties
        .iter()
        .map(|property| (property.name.as_str(), property.kind, property.activates, property.slot))
        .collect();
    assert_eq!(
        properties,
        [
            ("base_color", MaterialPropertyKind::Color, false, None),
            ("sheen_color", MaterialPropertyKind::Vec3, true, None),
            ("metallic", MaterialPropertyKind::Float, false, None),
            ("tiling", MaterialPropertyKind::Vec2, false, None),
            ("normal_texture", MaterialPropertyKind::Texture, false, Some(1)),
        ]
    );
}

#[test]
fn material_properties_reject_unknown_attributes_and_kinds() {
    for property in [
        r#"{ name = "tint", kind = "vec4" }"#,
        r#"{ name = "metallic", kind = "float", channel = 1 }"#,
    ] {
        let toml_str = format!("[[material_properties]]\nmaterial = \"Pbr\"\nproperties = [{property}]\n");
        assert!(toml::from_str::<ApiFile>(&toml_str).is_err(), "{property}");
    }
}

#[test]
fn parse_asset_ref_valid() {
    assert_eq!(parse_asset_ref("AssetRef<Mesh>"), Some("Mesh"));
    assert_eq!(parse_asset_ref("AssetRef<Material>"), Some("Material"));
}

#[test]
fn parse_asset_ref_invalid() {
    assert_eq!(parse_asset_ref("f32"), None);
    assert_eq!(parse_asset_ref("AssetRef<>"), None);
    assert_eq!(parse_asset_ref("Vec3"), None);
}

#[test]
fn parse_fn_pointer_reads_parameter_and_return_types() {
    assert_eq!(
        parse_fn_pointer("fn(u64, i32) -> u8"),
        Some(FnPointer {
            params: vec!["u64", "i32"],
            returns: "u8",
        })
    );
    assert_eq!(
        parse_fn_pointer("fn(f32) -> f64"),
        Some(FnPointer {
            params: vec!["f32"],
            returns: "f64",
        })
    );
}

#[test]
fn parse_fn_pointer_rejects_other_types() {
    assert_eq!(parse_fn_pointer("*const u8"), None);
    assert_eq!(parse_fn_pointer("fn(u64)"), None);
    assert_eq!(parse_fn_pointer("u8"), None);
}
