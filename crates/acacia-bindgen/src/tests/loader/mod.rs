use super::*;
use std::fs;

#[test]
fn invalid_borrowed_memory_descriptors_and_recursive_trees_are_rejected() {
    for (pointer_type, length, borrow) in [
        ("*mut u8", "u32", "{ pointer = 'data', length = 'length' }"),
        ("*const u8", "f32", "{ pointer = 'data', length = 'length' }"),
        ("*const Value", "u32", "{ pointer = 'data' }"),
        ("*const u8", "u32", "{ pointer = 'absent' }"),
    ] {
        let source = format!(
            r#"
            [[types]]
            name = "u8"
            kind = "primitive"
            [[types]]
            name = "u32"
            kind = "primitive"
            [[types]]
            name = "f32"
            kind = "primitive"
            [[types]]
            name = "Value"
            kind = "struct"
            web_borrows = [{borrow}]
            fields = [{{ name = "data", type = "{pointer_type}" }}, {{ name = "length", type = "{length}" }}]
        "#
        );
        assert!(matches!(
            ApiModel::load_str(&source),
            Err(LoadError::InvalidWebBorrow { .. })
        ));
    }
}

#[test]
fn load_str_basic() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[functions]]
        name = "get_value"
        returns = "f32"
        params = []
    "#,
    )
    .unwrap();
    assert_eq!(model.types.len(), 1);
    assert_eq!(model.functions.len(), 1);
}

#[test]
fn load_str_with_pointer_types() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "Vec3"
        kind = "struct"
        fields = [
            { name = "x", type = "f32" },
        ]

        [[functions]]
        name = "get_pos"
        returns = "f32"
        params = [
            { name = "out", type = "*mut Vec3" },
        ]
    "#,
    )
    .unwrap();
    assert_eq!(model.functions[0].params[0].ty, "*mut Vec3");
}

#[test]
fn duplicate_function_error() {
    let result = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[functions]]
        name = "foo"
        returns = "f32"
        params = []

        [[functions]]
        name = "foo"
        returns = "f32"
        params = []
    "#,
    );
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        LoadError::DuplicateFunction { name, first, second }
            if name == "foo" && first == "<string>" && second == "<string>"
    ));
}

#[test]
fn duplicate_type_error() {
    let result = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "f32"
        kind = "primitive"
    "#,
    );
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateType { name, .. } if name == "f32"
    ));
}

#[test]
fn duplicate_managed_component_id_error() {
    let result = ApiModel::load_str(
        r#"
        [[managed_components]]
        id = 1
        name = "A"
        csharp_type = "A"

        [[managed_components]]
        id = 1
        name = "B"
        csharp_type = "B"
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateManagedComponentId { id: 1, .. }
    ));
}

#[test]
fn duplicate_managed_component_name_error() {
    let result = ApiModel::load_str(
        r#"
        [[managed_components]]
        id = 1
        name = "A"
        csharp_type = "A"

        [[managed_components]]
        id = 2
        name = "A"
        csharp_type = "B"
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateManagedComponentName { name, .. } if name == "A"
    ));
}

#[test]
fn duplicate_material_properties_error() {
    let result = ApiModel::load_str(
        r#"
        [[material_properties]]
        material = "Lit"
        properties = [{ name = "shininess", kind = "float" }]

        [[material_properties]]
        material = "Lit"
        properties = [{ name = "base_color", kind = "color" }]
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateMaterialProperties { material, .. } if material == "Lit"
    ));
}

#[test]
fn duplicate_material_property_error() {
    let result = ApiModel::load_str(
        r#"
        [[material_properties]]
        material = "Lit"
        properties = [
            { name = "shininess", kind = "float" },
            { name = "base_color", kind = "color" },
            { name = "shininess", kind = "float" },
        ]

        [[material_properties]]
        material = "Unlit"
        properties = [{ name = "shininess", kind = "float" }]
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateMaterialProperty { material, name } if material == "Lit" && name == "shininess"
    ));
}

#[test]
fn material_texture_property_fills_one_slot_of_its_own() {
    let result = ApiModel::load_str(
        r#"
        [[material_properties]]
        material = "Pbr"
        properties = [
            { name = "albedo_texture", kind = "texture", slot = 0 },
            { name = "normal_texture", kind = "texture", slot = 0 },
        ]
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateMaterialTextureSlot { material, name, slot: 0 }
            if material == "Pbr" && name == "normal_texture"
    ));
}

#[test]
fn material_property_slot_goes_with_the_texture_kind() {
    for property in [
        r#"{ name = "albedo_texture", kind = "texture" }"#,
        r#"{ name = "metallic", kind = "float", slot = 2 }"#,
    ] {
        let source = format!("[[material_properties]]\nmaterial = \"Pbr\"\nproperties = [{property}]\n");
        let error = ApiModel::load_str(&source).unwrap_err();
        assert!(
            matches!(&error, LoadError::MaterialTextureSlotMismatch { material, .. } if material == "Pbr"),
            "{property}: {error}"
        );
    }
}

#[test]
fn material_properties_load_in_declaration_order() {
    let model = ApiModel::load_str(
        r#"
        [[material_properties]]
        material = "Unlit"
        properties = [{ name = "uv_rotation", kind = "float" }]

        [[material_properties]]
        material = "Lit"
        properties = [{ name = "shininess", kind = "float" }]
    "#,
    )
    .unwrap();
    let materials: Vec<_> = model
        .material_properties
        .iter()
        .map(|entry| entry.material.as_str())
        .collect();
    assert_eq!(materials, ["Unlit", "Lit"]);
}

#[test]
fn managed_components_sharing_a_csharp_base_agree_on_enableable() {
    let result = ApiModel::load_str(
        r#"
        [[managed_components]]
        id = 1
        name = "BoxCollider"
        enableable = true
        csharp_type = "BoxCollider"
        csharp_bases = ["Collider"]

        [[managed_components]]
        id = 2
        name = "MeshCollider"
        csharp_type = "MeshCollider"
        csharp_bases = ["Collider"]
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::ManagedComponentBaseEnablement { base, enableable, not_enableable }
            if base == "Collider" && enableable == "BoxCollider" && not_enableable == "MeshCollider"
    ));
}

#[test]
fn undefined_return_type_error() {
    let result = ApiModel::load_str(
        r#"
        [[functions]]
        name = "foo"
        returns = "NonExistent"
        params = []
    "#,
    );
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(t) if t == "NonExistent"));
}

#[test]
fn undefined_param_type_error() {
    let result = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[functions]]
        name = "foo"
        returns = "f32"
        params = [
            { name = "x", type = "Missing" },
        ]
    "#,
    );
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(_)));
}

#[test]
fn undefined_field_type_error() {
    let result = ApiModel::load_str(
        r#"
        [[types]]
        name = "Foo"
        kind = "struct"
        fields = [
            { name = "x", type = "Missing" },
        ]
    "#,
    );
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(_)));
}

#[test]
fn void_return_is_valid() {
    let model = ApiModel::load_str(
        r#"
        [[functions]]
        name = "do_nothing"
        params = []
    "#,
    )
    .unwrap();
    assert_eq!(model.functions[0].returns, "void");
}

#[test]
fn load_dir_reads_all_tomls() {
    let dir = std::env::temp_dir().join("acacia_bindgen_test_load_dir");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    fs::write(
        dir.join("types.toml"),
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"
    "#,
    )
    .unwrap();

    fs::write(
        dir.join("funcs.toml"),
        r#"
        [[functions]]
        name = "get_val"
        returns = "f32"
        params = []
    "#,
    )
    .unwrap();

    let model = ApiModel::load_dir(&dir).unwrap();
    assert_eq!(model.types.len(), 1);
    assert_eq!(model.functions.len(), 1);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn load_actual_registered_sources() {
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    assert!(!model.types.is_empty());
    assert!(!model.functions.is_empty());
}

#[test]
fn load_dir_ignores_non_toml() {
    let dir = std::env::temp_dir().join("acacia_bindgen_test_ignore");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    fs::write(dir.join("readme.md"), "not toml").unwrap();
    fs::write(
        dir.join("types.toml"),
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"
    "#,
    )
    .unwrap();

    let model = ApiModel::load_dir(&dir).unwrap();
    assert_eq!(model.types.len(), 1);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn namespace_stamping_from_file() {
    let model = ApiModel::load_str(
        r#"
        namespace = "Acacia.Engine.Physics"

        [[types]]
        name = "f32"
        kind = "primitive"

        [[functions]]
        name = "do_physics"
        returns = "f32"
        params = []
    "#,
    )
    .unwrap();
    assert_eq!(model.types[0].namespace, "Acacia.Engine.Physics");
    assert_eq!(model.functions[0].namespace, "Acacia.Engine.Physics");
}

#[test]
fn item_namespace_overrides_file() {
    let model = ApiModel::load_str(
        r#"
        namespace = "Acacia.Engine.Physics"

        [[types]]
        name = "f32"
        kind = "primitive"
        namespace = "Acacia.Engine"

        [[functions]]
        name = "do_physics"
        returns = "f32"
        params = []
    "#,
    )
    .unwrap();
    assert_eq!(model.types[0].namespace, "Acacia.Engine");
    assert_eq!(model.functions[0].namespace, "Acacia.Engine.Physics");
}

#[test]
fn no_namespace_defaults_to_empty() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"
    "#,
    )
    .unwrap();
    assert_eq!(model.types[0].namespace, "");
}

#[test]
fn ffi_group_stamps_functions_from_file() {
    let model = ApiModel::load_str(
        r#"
        ffi_group = "Transform"

        [[functions]]
        name = "acacia_transform3d_get"
        returns = "void"
    "#,
    )
    .unwrap();
    assert_eq!(model.functions[0].ffi_group, "Transform");
}

#[test]
fn resolve_namespace_empty_to_default() {
    assert_eq!(resolve_namespace(""), DEFAULT_NAMESPACE);
    assert_eq!(resolve_namespace("Acacia.Engine.Physics"), "Acacia.Engine.Physics");
}

#[test]
fn subfolder_mapping() {
    assert_eq!(namespace_to_subfolder("Acacia.Engine"), "Engine");
    assert_eq!(namespace_to_subfolder(""), "Engine");
    assert_eq!(namespace_to_subfolder("Acacia.Engine.Physics"), "Engine/Physics");
    assert_eq!(namespace_to_subfolder("Acacia.Engine.Rendering"), "Engine/Rendering");
    assert_eq!(namespace_to_subfolder("Acacia.Engine.Audio"), "Engine/Audio");
    assert_eq!(namespace_to_subfolder("Acacia.Engine.Input"), "Engine/Input");
}

fn load_callback_param(ty: &str) -> Result<ApiModel, LoadError> {
    ApiModel::load_str(&format!(
        r#"
        [[types]]
        name = "u8"
        kind = "primitive"

        [[types]]
        name = "u64"
        kind = "primitive"

        [[types]]
        name = "i32"
        kind = "primitive"

        [[types]]
        name = "Point"
        kind = "struct"
        fields = [{{ name = "x", type = "i32" }}]

        [[functions]]
        name = "acacia_listen"
        returns = "u64"
        params = [{{ name = "callback", type = "{ty}" }}]
    "#
    ))
}

#[test]
fn a_function_pointer_of_primitive_types_loads() {
    let model = load_callback_param("fn(u64, i32) -> u8").unwrap();
    assert_eq!(model.functions[0].params[0].ty, "fn(u64, i32) -> u8");
}

#[test]
fn a_function_pointer_of_other_types_is_rejected() {
    for ty in [
        "fn(u64, Point) -> u8",
        "fn(u64, *const u8) -> u8",
        "fn(u64, i32) -> Point",
        "fn(u64, i32) -> void",
        "fn(u64, Missing) -> u8",
    ] {
        let error = load_callback_param(ty).unwrap_err();
        assert!(
            matches!(&error, LoadError::InvalidFnPointer { ty: found, .. } if found == ty),
            "{ty}: {error}"
        );
    }
}

#[test]
fn a_function_pointer_is_only_a_parameter_type() {
    let returned = ApiModel::load_str(
        r#"
        [[types]]
        name = "u8"
        kind = "primitive"

        [[functions]]
        name = "acacia_listener"
        returns = "fn(u8) -> u8"
    "#,
    );
    assert!(matches!(returned, Err(LoadError::UndefinedType(ty)) if ty == "fn(u8) -> u8"));
    let field = ApiModel::load_str(
        r#"
        [[types]]
        name = "u8"
        kind = "primitive"

        [[types]]
        name = "Listener"
        kind = "struct"
        fields = [{ name = "callback", type = "fn(u8) -> u8" }]
    "#,
    );
    assert!(matches!(field, Err(LoadError::UndefinedType(ty)) if ty == "fn(u8) -> u8"));
}

#[test]
fn host_address_out_param_on_browser_target_is_rejected() {
    for targets in ["all", "browser"] {
        let error = ApiModel::load_str(&format!(
            r#"
            [[types]]
            name = "u64"
            kind = "primitive"

            [[functions]]
            name = "acacia_test_address"
            targets = "{targets}"
            params = [{{ name = "out_address", type = "*mut u64" }}]
            "#
        ))
        .unwrap_err();
        assert!(
            matches!(error, LoadError::HostAddressOnBrowserTarget { .. }),
            "expected HostAddressOnBrowserTarget for targets={targets}, got {error}"
        );
    }

    let native = ApiModel::load_str(
        r#"
        [[types]]
        name = "u64"
        kind = "primitive"

        [[functions]]
        name = "acacia_test_address"
        targets = "native"
        params = [{ name = "out_address", type = "*mut u64" }]
        "#,
    )
    .unwrap();
    assert_eq!(native.functions[0].targets, FfiTargets::Native);
}

#[test]
fn unknown_library_is_rejected() {
    let error = ApiModel::load_str(
        r#"
        [[functions]]
        name = "acacia_test_bad_lib"
        library = "bogus_lib"
        "#,
    )
    .unwrap_err();
    assert!(matches!(error, LoadError::InvalidLibrary { .. }));
}

#[test]
fn web_elements_per_count_accepts_counted_pointers_and_rejects_invalid_uses() {
    let valid = ApiModel::load_str(
        r#"
        [[types]]
        name = "i32"
        kind = "primitive"

        [[functions]]
        name = "acacia_test_packed"
        params = [
            { name = "cells", type = "*const i32", web_elements_per_count = 3 },
            { name = "count", type = "i32" },
        ]
        "#,
    )
    .unwrap();
    assert_eq!(valid.functions[0].params[0].web_elements_per_count, Some(3));

    for (label, params) in [
        (
            "zero",
            r#"[{ name = "p", type = "*const i32", web_elements_per_count = 0 }, { name = "count", type = "i32" }]"#,
        ),
        (
            "one",
            r#"[{ name = "p", type = "*const i32", web_elements_per_count = 1 }, { name = "count", type = "i32" }]"#,
        ),
        (
            "non-pointer",
            r#"[{ name = "p", type = "i32", web_elements_per_count = 2 }, { name = "count", type = "i32" }]"#,
        ),
        (
            "no length parameter",
            r#"[{ name = "p", type = "*const i32", web_elements_per_count = 2 }]"#,
        ),
        (
            "with web_single_value",
            r#"[
                { name = "p", type = "*const i32", web_single_value = true, web_elements_per_count = 2 },
                { name = "count", type = "i32" }
            ]"#,
        ),
        (
            "with web_fixed_elements",
            r#"[
                { name = "p", type = "*const i32", web_fixed_elements = 4, web_elements_per_count = 2 },
                { name = "count", type = "i32" }
            ]"#,
        ),
        (
            "with web_length_multiplier",
            r#"[
                { name = "p", type = "*const i32", web_length_multiplier = "stride", web_elements_per_count = 2 },
                { name = "count", type = "i32" },
                { name = "stride", type = "i32" }
            ]"#,
        ),
        (
            "with web_buffer_release",
            r#"[
                { name = "p", type = "*mut i32", web_buffer_release = "acacia_free", web_elements_per_count = 2 },
                { name = "count", type = "i32" }
            ]"#,
        ),
    ] {
        let source = format!(
            r#"
            [[types]]
            name = "i32"
            kind = "primitive"

            [[functions]]
            name = "acacia_test_bad_packed"
            params = {params}
            "#
        );
        let err = ApiModel::load_str(&source).expect_err(label);
        assert!(
            matches!(
                err,
                LoadError::InvalidWebElementsPerCount { .. } | LoadError::InvalidWebFixedElements { .. }
            ),
            "{label}: unexpected error {err}"
        );
    }
}
