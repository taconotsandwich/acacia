use super::*;
use crate::loader::ApiModel;

fn test_model() -> ApiModel {
    ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "Entity"
            kind = "struct"
            fields = [
                { name = "bits", type = "u64" },
            ]

            [[types]]
            name = "Vec3"
            kind = "struct"
            fields = [
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
                { name = "z", type = "f32" },
            ]

            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "EntityDead", "ComponentNotFound"]

            [[functions]]
            name = "acacia_entity_create"
            returns = "Entity"
            params = []
            doc = "Create entity."

            [[functions]]
            name = "acacia_entity_destroy"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_error_get_last"
            returns = "i32"
            params = [
                { name = "buf", type = "*mut u8" },
                { name = "buf_len", type = "i32" },
            ]
        "#,
    )
    .unwrap()
}

#[test]
fn snapshot_native_methods() {
    let files = emit_csharp_native_methods(&test_model());
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "Engine/NativeMethods.g.cs");
    insta::assert_snapshot!(files[0].1.clone());
}

#[test]
fn pointer_params_become_intptr() {
    let files = emit_csharp_native_methods(&test_model());
    let (_, content) = &files[0];
    assert!(content.contains("IntPtr buf"));
}

#[test]
fn i64_params_map_to_long() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "i64"
            kind = "primitive"

            [[functions]]
            name = "acacia_test_take_i64"
            params = [
                { name = "value", type = "i64" },
                { name = "out_value", type = "*mut i64" },
            ]
        "#,
    )
    .unwrap();
    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];
    assert!(content.contains("long value"));
    // Root-namespace functions never use out-param promotion; pointers
    // stay IntPtr like every other scalar out-param in Acacia.Engine.
    assert!(content.contains("IntPtr out_value"));
}

#[test]
fn library_import_lib_name() {
    let files = emit_csharp_native_methods(&test_model());
    let (_, content) = &files[0];
    assert!(content.contains("acacia_ffi"));
    assert!(content.contains("acacia_web_bridge"));
    assert!(content.contains("ACACIA_BROWSER"));
    assert!(content.contains("[LibraryImport(BindgenLibName, EntryPoint = \"acacia_entity_create\")]"));
    assert!(content.contains("private static partial Entity acacia_entity_create_native()"));
    assert!(content.contains("internal static Entity acacia_entity_create()"));
    assert!(
        content.contains("FfiCallProfiler.Record(\"Node\", FfiCallMode.Direct, \"acacia_entity_create\", __ffiStart)")
    );
    assert!(content.contains("typeof(CallConvCdecl)"));
    assert!(!content.contains("[DllImport("));
}

#[test]
fn reserved_keyword_params_escaped() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "Entity"
            kind = "struct"
            fields = [{ name = "bits", type = "u64" }]

            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok"]

            [[functions]]
            name = "acacia_transform3d_get"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
                { name = "out", type = "*mut u8" },
            ]
        "#,
    )
    .unwrap();
    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];
    assert!(content.contains("IntPtr @out"));
    assert!(!content.contains("IntPtr out"));
}

fn multi_namespace_model() -> ApiModel {
    ApiModel::load_str(
        r#"
            namespace = "Acacia.Engine.Physics"

            [[types]]
            name = "f32"
            kind = "primitive"
            namespace = "Acacia.Engine"

            [[types]]
            name = "u8"
            kind = "primitive"
            namespace = "Acacia.Engine"

            [[types]]
            name = "u64"
            kind = "primitive"
            namespace = "Acacia.Engine"

            [[types]]
            name = "i32"
            kind = "primitive"
            namespace = "Acacia.Engine"

            [[types]]
            name = "Entity"
            kind = "struct"
            namespace = "Acacia.Engine"
            fields = [{ name = "bits", type = "u64" }]

            [[types]]
            name = "Vec3"
            kind = "struct"
            namespace = "Acacia.Engine"
            fields = [
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
                { name = "z", type = "f32" },
            ]

            [[types]]
            name = "StatusCode"
            kind = "enum"
            namespace = "Acacia.Engine"
            variants = ["Ok", "EntityDead"]

            [[types]]
            name = "FfiRaycastHit"
            kind = "struct"
            doc = "Result of a raycast query."
            fields = [
                { name = "point", type = "Vec3" },
                { name = "normal", type = "Vec3" },
                { name = "distance", type = "f32" },
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_entity_create"
            returns = "Entity"
            params = []
            doc = "Create a new entity."
            namespace = "Acacia.Engine"

            [[functions]]
            name = "acacia_physics3d_raycast"
            returns = "StatusCode"
            params = [
                { name = "origin", type = "Vec3" },
                { name = "out_hit", type = "*mut FfiRaycastHit" },
            ]
            doc = "Cast a ray."
        "#,
    )
    .unwrap()
}

include!("package_tests.rs");

#[test]
fn component_descriptor_keys_cover_every_canonical_entry_within_width_limit() {
    let emitted = emit_csharp_component_descriptor_keys();
    assert!(emitted.contains("namespace Acacia.Shared"));
    assert!(emitted.contains("internal static string DefaultDescriptorKeyForComponent(string name)"));
    for &(component, key) in acacia_api_desc::DEFAULT_COMPONENT_DESCRIPTOR_KEYS {
        assert!(emitted.contains(component), "missing component {component}");
        assert!(emitted.contains(key), "missing key {key}");
    }
    assert!(
        emitted.lines().all(|line| line.chars().count() <= 120),
        "ComponentDescriptorKeys.g.cs exceeded 120 cols"
    );
}

#[test]
fn editor_component_types_cover_every_canonical_entry_within_width_limit() {
    let emitted = emit_csharp_editor_component_types();
    assert!(emitted.contains("namespace Acacia.Editor.Inspection;"));
    assert!(emitted.contains("public static class ComponentTypes"));
    for &(component, key) in acacia_api_desc::DEFAULT_COMPONENT_DESCRIPTOR_KEYS {
        assert!(
            emitted.contains(&format!("public const string {component}Key = \"{key}\";")),
            "missing key constant for {component}"
        );
        assert!(
            emitted.contains(&format!("public static ComponentTypeRef {component} =>")),
            "missing ComponentTypeRef handle for {component}"
        );
    }
    assert!(
        emitted.lines().all(|line| line.chars().count() <= 120),
        "ComponentTypes.g.cs exceeded 120 cols"
    );
    assert!(
        emitted.lines().count() <= 1024,
        "ComponentTypes.g.cs exceeded 1024 lines"
    );
}

#[test]
fn out_param_type_maps_primitive_mut_pointers() {
    assert_eq!(out_param_type("*mut f32", "out_value"), Some("float"));
    assert_eq!(out_param_type("*mut f32", "value"), None);
    assert_eq!(out_param_type("*mut u8", "out_buf"), None);
}
