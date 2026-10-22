use super::*;
use std::fs;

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
        rust_probe = "true"

        [[managed_components]]
        id = 1
        name = "B"
        csharp_type = "B"
        rust_probe = "true"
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
        rust_probe = "true"

        [[managed_components]]
        id = 2
        name = "A"
        csharp_type = "B"
        rust_probe = "true"
    "#,
    );
    assert!(matches!(
        result.unwrap_err(),
        LoadError::DuplicateManagedComponentName { name, .. } if name == "A"
    ));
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
        rust_probe = "true"

        [[managed_components]]
        id = 2
        name = "MeshCollider"
        csharp_type = "MeshCollider"
        csharp_bases = ["Collider"]
        rust_probe = "true"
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
    let model = ApiModel::load_workspace(&crate::api_sources::workspace_root()).unwrap();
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
        name = "acacia_entity_get_transform_3d"
        returns = "void"
    "#,
    )
    .unwrap();
    assert_eq!(model.functions[0].ffi_group, "Transform");
}

#[test]
fn resolve_namespace_empty_to_default() {
    assert_eq!(resolve_namespace(""), DEFAULT_NAMESPACE);
    assert_eq!(
        resolve_namespace("Acacia.Engine.Physics"),
        "Acacia.Engine.Physics"
    );
}

#[test]
fn subfolder_mapping() {
    assert_eq!(namespace_to_subfolder("Acacia.Engine"), "Engine");
    assert_eq!(namespace_to_subfolder(""), "Engine");
    assert_eq!(
        namespace_to_subfolder("Acacia.Engine.Physics"),
        "Engine/Physics"
    );
    assert_eq!(
        namespace_to_subfolder("Acacia.Engine.Rendering"),
        "Engine/Rendering"
    );
    assert_eq!(
        namespace_to_subfolder("Acacia.Engine.Audio"),
        "Engine/Audio"
    );
    assert_eq!(
        namespace_to_subfolder("Acacia.Engine.Input"),
        "Engine/Input"
    );
}
