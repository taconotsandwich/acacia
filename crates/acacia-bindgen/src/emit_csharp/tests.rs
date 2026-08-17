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
            name = "acacia_get_last_error"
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
    assert!(
        content.contains("[LibraryImport(BindgenLibName, EntryPoint = \"acacia_entity_create\")]")
    );
    assert!(content.contains("private static partial Entity acacia_entity_create_native()"));
    assert!(content.contains("internal static Entity acacia_entity_create()"));
    assert!(content.contains(
            "FfiCallProfiler.Record(\"Node\", FfiCallMode.Direct, \"acacia_entity_create\", __ffiStart)"
        ));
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
            name = "acacia_entity_get_transform_3d"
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
            name = "acacia_physics_raycast"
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

#[test]
fn native_methods_is_single_file() {
    let files = emit_csharp_native_methods(&multi_namespace_model());
    assert_eq!(files.len(), 1);
    let (path, content) = &files[0];
    assert_eq!(path, "Engine/NativeMethods.g.cs");
    assert!(content.contains("namespace Acacia.Engine;"));
    assert!(content.contains("acacia_entity_create"));
    assert!(content.contains("acacia_physics_raycast"));
}

#[test]
fn native_methods_has_cross_namespace_usings() {
    let files = emit_csharp_native_methods(&multi_namespace_model());
    let (_, content) = &files[0];
    // FfiRaycastHit is behind a pointer (*mut) so becomes IntPtr -- no cross-namespace
    // using is needed. Verify the file still compiles with only the default using.
    assert!(content.contains("using System.Runtime.CompilerServices;"));
    assert!(content.contains("using System.Runtime.InteropServices;"));
}

#[test]
fn managed_component_kinds_are_package_guarded() {
    let model = ApiModel::load_str(
        r#"
            [[managed_components]]
            id = 11
            name = "Cloth"
            csharp_type = "Cloth"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 20
            name = "UICanvas"
            csharp_type = "UICanvas"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 33
            name = "Transform3D"
            csharp_type = "Transform3D"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 44
            name = "BoxCollider3D"
            csharp_type = "BoxCollider3D"
            rust_probe = "false"
            csharp_bases = ["Component", "Collider3D"]

            [[managed_components]]
            id = 55
            name = "SpriteRenderer"
            csharp_type = "SpriteRenderer"
            rust_probe = "false"
            csharp_bases = ["Component", "Renderer", "Renderer2D"]

            [[managed_components]]
            id = 66
            name = "Layers2D"
            csharp_type = "Layers2D"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 77
            name = "ParticleSystem3D"
            csharp_type = "ParticleSystem3D"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 78
            name = "ParticleSystem2D"
            csharp_type = "ParticleSystem2D"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 79
            name = "ParticleSystemRenderer3D"
            csharp_type = "ParticleSystemRenderer3D"
            rust_probe = "false"
            csharp_bases = ["Component", "Renderer3D"]
            [[managed_components]]
            id = 80
            name = "Tilemap2D"
            csharp_type = "global::Acacia.Engine.Tilemap2D.Tilemap2D"
            rust_probe = "false"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 81
            name = "NavMeshAgent3D"
            csharp_type = "NavMeshAgent3D"
            rust_probe = "false"
            csharp_bases = ["Component"]
        "#,
    )
    .unwrap();

    let files = emit_csharp_managed_component_kinds(&model);
    let (_, content) = &files[0];

    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CLOTH\n        RegisterNativeKind<Cloth>(ManagedComponentKind.Cloth);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI\n        RegisterNativeKind<UICanvas>(ManagedComponentKind.UICanvas);\n#endif"
        ));
    assert!(content.contains("RegisterNativeKind<Transform3D>(ManagedComponentKind.Transform3D);"));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D\n        RegisterNativeCategory<Collider3D>(NativeComponentCategory.Collider3D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D\n        RegisterNativeCategory<Renderer2D>(NativeComponentCategory.Renderer2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D\n        RegisterNativeKind<Layers2D>(ManagedComponentKind.Layers2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n        RegisterNativeKind<ParticleSystem3D>(ManagedComponentKind.ParticleSystem3D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D\n        RegisterNativeKind<ParticleSystem2D>(ManagedComponentKind.ParticleSystem2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n        RegisterNativeKind<ParticleSystemRenderer3D>(ManagedComponentKind.ParticleSystemRenderer3D);\n#endif"
        ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP\n        RegisterNativeKind<global::Acacia.Engine.Tilemap2D.Tilemap2D>(ManagedComponentKind.Tilemap2D);\n#endif"
    ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION3D\n        RegisterNativeKind<NavMeshAgent3D>(ManagedComponentKind.NavMeshAgent3D);\n#endif"
    ));
    assert!(!content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
}

#[test]
fn native_methods_are_package_guarded() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[types]]
            name = "Entity"
            kind = "primitive"

            [[functions]]
            name = "acacia_entity_create"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_camera3d_get"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_ui_canvas_add"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_window_width"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_entity_get_transform_3d"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_particle_emitter_2d_get"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_particle_emitter_get"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]
        "#,
    )
    .unwrap();

    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];

    assert!(content.contains("internal static StatusCode acacia_entity_create("));
    assert!(!content.contains(
        "ACACIA_ENGINE_PACKAGE_ACACIA_CORE\n    internal static StatusCode acacia_entity_create"
    ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_camera3d_get\")]"
        ));
    assert!(content.contains("internal static StatusCode acacia_camera3d_get("));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_ui_canvas_add\")]"
        ));
    assert!(content.contains("internal static StatusCode acacia_ui_canvas_add("));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_window_width\")]"
        ));
    assert!(content.contains("internal static StatusCode acacia_entity_get_transform_3d("));
    assert!(!content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_entity_get_transform_3d\")]"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_particle_emitter_2d_get\")]"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_particle_emitter_get\")]"
        ));
}

#[test]
fn behavior_bindings_use_library_import_package_guards() {
    let model = ApiModel::load_str(
        r#"
            ffi_group = "Behavior"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[types]]
            name = "BehaviorYield"
            kind = "struct"
            generate_ffi = true
            csharp_name = "FfiBehaviorYield"
            fields = [{ name = "kind", type = "u8" }]

            [[functions]]
            name = "acacia_behavior_cancel"
            returns = "StatusCode"
        "#,
    )
    .unwrap();

    let methods = emit_csharp_native_methods(&model);
    let (_, method_content) = &methods[0];
    assert!(method_content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_behavior_cancel\")]"
        ));
    assert!(
        method_content.contains("[UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]")
    );
    assert!(!method_content.contains("[DllImport("));
    assert!(method_content.contains(
        "FfiCallProfiler.Record(\"Behavior\", FfiCallMode.Direct, \"acacia_behavior_cancel\""
    ));

    let types = emit_csharp_ffi_types(&model);
    let (_, type_content) = &types[0];
    assert!(type_content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR\n[StructLayout(LayoutKind.Sequential)]\ninternal struct FfiBehaviorYield"
        ));
}

#[test]
fn ffi_types_are_package_guarded() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "Entity"
            kind = "struct"
            fields = [{ name = "bits", type = "u64" }]

            [[types]]
            name = "CameraClearMode"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Skybox", "SolidColor"]

            [[types]]
            name = "ProjectionType"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Perspective", "Orthographic"]

            [[types]]
            name = "FfiCamera3D"
            kind = "struct"
            fields = [
                { name = "fov", type = "f32" },
                { name = "projection_type", type = "ProjectionType" },
                { name = "clear_mode", type = "CameraClearMode" },
            ]

            [[types]]
            name = "FfiLayers2D"
            kind = "struct"
            fields = [{ name = "mask", type = "u64" }]

            [[types]]
            name = "BodyType2D"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Dynamic", "Kinematic", "Static"]

            [[types]]
            name = "BodyType3D"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Dynamic", "Kinematic", "Static"]
        "#,
    )
    .unwrap();

    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    assert!(content.contains("internal struct Entity"));
    assert!(!content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE\ninternal struct Entity"));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING\npublic enum CameraClearMode : byte"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D\npublic enum ProjectionType : byte"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D\n[StructLayout(LayoutKind.Sequential)]\ninternal struct FfiCamera3D"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D\n[StructLayout(LayoutKind.Sequential)]\ninternal struct FfiLayers2D"
    ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D\npublic enum BodyType2D : byte"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D\npublic enum BodyType3D : byte"
        ));
}

#[test]
fn doc_comments_on_functions() {
    let files = emit_csharp_native_methods(&multi_namespace_model());
    let (_, content) = &files[0];
    assert!(content.contains("/// <summary>Create a new entity.</summary>"));
    assert!(content.contains("/// <summary>Cast a ray.</summary>"));
}

#[test]
fn missing_namespace_uses_engine_namespace() {
    let files = emit_csharp_native_methods(&test_model());
    let (_, content) = &files[0];
    assert!(content.contains("namespace Acacia.Engine;"));
}

#[test]
fn actual_physics_native_methods_use_query_structs() {
    let model = ApiModel::load_workspace(&crate::api_sources::workspace_root()).unwrap();
    let files = emit_csharp_native_methods(&model);
    let (_, content) = files
        .iter()
        .find(|(path, _)| path == "Engine/NativeMethods.g.cs")
        .expect("engine native methods file");

    assert!(content.contains("acacia_physics_raycast(Vec3 origin, Vec3 direction, float max_dist, FfiPhysicsQuery query, IntPtr out_hit)"));
    assert!(content.contains("acacia_physics_overlap_box(Vec3 center, Vec3 half_extents, Quat rotation, FfiPhysicsQuery query, IntPtr out_buf, int buf_len)"));
}

#[test]
fn actual_physics_ffi_types_use_managed_names_and_aligned_entity_fields() {
    let model = ApiModel::load_workspace(&crate::api_sources::workspace_root()).unwrap();
    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    assert!(content.contains("internal struct FfiPhysicsQuery"));
    assert!(content.contains("public ulong IgnoreEntity;"));
    assert!(content.contains("internal struct FfiRaycastHit"));
    assert!(content.contains("public ulong Entity;"));
}
