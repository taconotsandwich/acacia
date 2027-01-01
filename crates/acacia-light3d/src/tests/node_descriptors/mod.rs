use super::*;

#[test]
fn light_descriptors_use_render3d_keys() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);

    for key in [
        "acacia.render3d.DirectionalLight3D",
        "acacia.render3d.PointLight3D",
        "acacia.render3d.SpotLight3D",
    ] {
        let key = desc::DescriptorKey::new(key).unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }
}

#[test]
fn all_five_3d_lights_declare_layer_mask_descriptor_field_with_all_default() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);
    register_rect_light_descriptor(&mut registry);
    register_disc_light_descriptor(&mut registry);

    for name in [
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "RectLight",
        "DiscLight",
    ] {
        let entry = registry.get_by_name(name).unwrap_or_else(|| panic!("missing {name}"));
        let field = entry
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "layer_mask")
            .unwrap_or_else(|| panic!("{name} descriptor missing layer_mask field"));
        assert_eq!(field.ty, desc::FieldType::U32, "{name}.layer_mask type");
        let default_fn = entry
            .default_fn
            .as_ref()
            .unwrap_or_else(|| panic!("{name} missing default_fn"));
        let default_value = default_fn().unwrap();
        assert_eq!(
            default_value
                .as_table()
                .unwrap()
                .get("layer_mask")
                .and_then(acacia_binary::Value::as_integer),
            Some(i64::from(u32::MAX)),
            "{name} default layer_mask"
        );
    }
}

#[test]
fn all_five_3d_lights_declare_color_temperature_volumetric_and_shadow_bias_descriptors() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);
    register_rect_light_descriptor(&mut registry);
    register_disc_light_descriptor(&mut registry);

    let directional = registry.get_by_name("DirectionalLight3D").unwrap();
    let angular = directional
        .component_descriptor
        .fields
        .iter()
        .find(|f| f.name == "angular_diameter")
        .unwrap();
    #[cfg(feature = "authoring")]
    assert_eq!(angular.display_name, "Angular Diameter (rad)");
    assert_eq!(angular.ty, desc::FieldType::F32);

    for name in [
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "RectLight",
        "DiscLight",
    ] {
        let entry = registry.get_by_name(name).unwrap();
        let fields = &entry.component_descriptor.fields;
        let find = |field_name: &str| {
            fields
                .iter()
                .find(|f| f.name == field_name)
                .unwrap_or_else(|| panic!("{name} descriptor missing {field_name} field"))
        };
        let has_volumetric = matches!(name, "DirectionalLight3D" | "PointLight3D" | "SpotLight3D");
        assert_eq!(find("use_color_temperature").ty, desc::FieldType::Bool);
        assert_eq!(find("color_temperature").ty, desc::FieldType::F32);
        if has_volumetric {
            assert_eq!(find("volumetric_intensity").ty, desc::FieldType::F32);
        } else {
            assert!(
                !fields.iter().any(|f| f.name == "volumetric_intensity"),
                "{name} must not declare volumetric_intensity"
            );
        }
        match &find("shadow_bias").ty {
            desc::FieldType::Table { fields: subfields } => {
                let names: Vec<&str> = subfields.iter().map(|f| f.name.as_str()).collect();
                assert_eq!(names, vec!["depth", "slope", "normal"]);
                assert!(subfields.iter().all(|f| f.ty == desc::FieldType::F32));
                #[cfg(feature = "authoring")]
                {
                    let expected = crate::ShadowBias::default();
                    let defaults: Vec<f32> = subfields
                        .iter()
                        .map(|f| f.default_value.as_ref().unwrap().0.as_f64().unwrap() as f32)
                        .collect();
                    assert_eq!(defaults, vec![expected.depth, expected.slope, expected.normal]);
                }
            }
            other => panic!("{name}.shadow_bias must be a Table, got {other:?}"),
        }

        let default_table = entry.default_fn.as_ref().unwrap()().unwrap();
        let table = default_table.as_table().unwrap();
        assert_eq!(
            table.get("use_color_temperature").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(table.get("color_temperature").and_then(|v| v.as_float()), Some(6500.0));
        if has_volumetric {
            assert_eq!(table.get("volumetric_intensity").and_then(|v| v.as_float()), Some(1.0));
        } else {
            assert!(
                table.get("volumetric_intensity").is_none(),
                "{name} default_fn must not contain volumetric_intensity"
            );
        }
        assert!(
            table.get("shadow_bias").is_none(),
            "{name} default_fn must omit shadow_bias when None"
        );
    }
}

#[test]
fn all_five_3d_lights_declare_bake_mode_descriptor_field_with_mixed_default() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);
    register_rect_light_descriptor(&mut registry);
    register_disc_light_descriptor(&mut registry);

    for name in [
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "RectLight",
        "DiscLight",
    ] {
        let entry = registry.get_by_name(name).unwrap_or_else(|| panic!("missing {name}"));
        let field = entry
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "bake_mode")
            .unwrap_or_else(|| panic!("{name} descriptor missing bake_mode field"));
        assert_eq!(
            field.ty,
            desc::enum_field_type!(vec!["Realtime".into(), "Mixed".into(), "Baked".into()]),
            "{name}.bake_mode type"
        );
        let default_value = entry.default_fn.as_ref().unwrap()().unwrap();
        assert_eq!(
            default_value
                .as_table()
                .unwrap()
                .get("bake_mode")
                .and_then(acacia_binary::Value::as_str),
            Some("Mixed"),
            "{name} default bake_mode"
        );
    }
}

#[test]
fn cookie_and_ies_profile_descriptor_fields_match_light_kinds() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);
    register_rect_light_descriptor(&mut registry);
    register_disc_light_descriptor(&mut registry);

    let texture_ty = desc::FieldType::AssetRef {
        asset_type: Some(desc::DescriptorRef::new(
            desc::DescriptorKey::new("acacia.image.texture").unwrap(),
        )),
    };

    for (name, has_cookie, has_cookie_size, has_ies) in [
        ("DirectionalLight3D", true, true, false),
        ("PointLight3D", true, false, true),
        ("SpotLight3D", true, false, true),
        ("RectLight", true, false, false),
        ("DiscLight", false, false, false),
    ] {
        let entry = registry.get_by_name(name).unwrap();
        let fields = &entry.component_descriptor.fields;
        let find = |field_name: &str| fields.iter().find(|f| f.name == field_name);

        if has_cookie {
            let cookie = find("cookie").unwrap_or_else(|| panic!("{name} missing cookie field"));
            match &cookie.ty {
                desc::FieldType::Table { fields: subfields } => {
                    let names: Vec<&str> = subfields.iter().map(|f| f.name.as_str()).collect();
                    assert_eq!(names, vec!["kind", "id"], "{name}.cookie subfields");
                    assert_eq!(
                        subfields[0].ty,
                        desc::enum_field_type!(vec!["Asset".into(), "RenderAsset".into()]),
                        "{name}.cookie.kind"
                    );
                    assert_eq!(
                        subfields[1].ty,
                        desc::FieldType::AssetRef { asset_type: None },
                        "{name}.cookie.id"
                    );
                }
                other => panic!("{name}.cookie must be a Table, got {other:?}"),
            }
        } else {
            assert!(find("cookie").is_none(), "{name} must not declare cookie");
        }
        assert_eq!(
            find("cookie_size").map(|f| &f.ty),
            has_cookie_size.then_some(&desc::FieldType::Vec2),
            "{name}.cookie_size"
        );
        assert_eq!(
            find("ies_profile").map(|f| &f.ty),
            has_ies.then_some(&texture_ty),
            "{name}.ies_profile"
        );
    }
}

#[test]
fn node_asset_reference_collector_discovers_asset_and_render_asset_cookies_and_ies() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let mut registry = NodeComponentRegistry::new();
    register_spot_light_descriptor(&mut registry);

    let asset_cookie =
        acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888));
    let render_cookie =
        acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(0xaaaa_bbbb_cccc_dddd_eeee_ffff_0000_1111));
    let ies_asset = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(0x9999_8888_7777_6666_5555_4444_3333_2222));

    let collect = |light: &crate::SpotLight3D| -> Vec<acacia_core::AssetId> {
        let value = acacia_binary::to_value(light).expect("serialize SpotLight3D");
        let mut node = acacia_node::NodeData::general(uuid::Uuid::from_u128(1), "Light");
        node.components.insert("SpotLight3D".to_owned(), value);
        let file = acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: uuid::Uuid::from_u128(2),
                name: "test".to_owned(),
                format_version: 0,
                settings: acacia_node::NodeSettings::default(),
            },
            nodes: vec![node],
        };
        let (canonical, issues) = acacia_node::canonicalize_node_components(&file, &registry);
        assert!(issues.is_empty(), "canonicalization issues: {issues:?}");
        acacia_node::collect_node_asset_references(&registry, &canonical)
            .expect("collect_node_asset_references should succeed")
            .into_iter()
            .map(|r| r.id)
            .collect()
    };

    let with_asset = crate::SpotLight3D {
        cookie: texture_ref_from_parts(TextureRefParts::Texture(asset_cookie)),
        ies_profile: texture_ref_from_parts(TextureRefParts::Texture(ies_asset)),
        ..Default::default()
    };
    let refs = collect(&with_asset);
    assert!(refs.contains(&asset_cookie), "missing Asset cookie: {refs:?}");
    assert!(refs.contains(&ies_asset), "missing IES profile: {refs:?}");

    let with_render_asset = crate::SpotLight3D {
        cookie: texture_ref_from_parts(TextureRefParts::RenderTexture(render_cookie)),
        ies_profile: acacia_core::TextureRef::nil(),
        ..Default::default()
    };
    assert_eq!(collect(&with_render_asset), vec![render_cookie]);

    let with_none_and_runtime = crate::SpotLight3D {
        cookie: texture_ref_from_parts(TextureRefParts::RuntimeTexture(7)),
        ies_profile: acacia_core::TextureRef::nil(),
        ..Default::default()
    };
    assert!(collect(&with_none_and_runtime).is_empty());
}
