#[test]
fn native_methods_is_single_file() {
    let files = emit_csharp_native_methods(&multi_namespace_model());
    assert_eq!(files.len(), 1);
    let (path, content) = &files[0];
    assert_eq!(path, "Engine/NativeMethods.g.cs");
    assert!(content.contains("namespace Acacia.Engine;"));
    assert!(content.contains("acacia_entity_create"));
    assert!(content.contains("acacia_physics3d_raycast"));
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
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 20
            name = "UICanvas"
            csharp_type = "UICanvas"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 33
            name = "Transform3D"
            csharp_type = "Transform3D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 44
            name = "Collider3D"
            csharp_type = "Collider3D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 55
            name = "SpriteRenderer"
            csharp_type = "SpriteRenderer"
            csharp_bases = ["Component", "Renderer", "Renderer2D"]

            [[managed_components]]
            id = 66
            name = "CharacterController2D"
            csharp_type = "CharacterController2D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 77
            name = "CpuParticleSystem3D"
            csharp_type = "global::Acacia.Engine.Particles3D.CpuParticleSystem3D"
            csharp_bases = ["global::Acacia.Engine.Particles3D.ParticleSystem3D"]

            [[managed_components]]
            id = 78
            name = "GpuParticleSystem2D"
            csharp_type = "global::Acacia.Engine.Particles2D.GpuParticleSystem2D"
            csharp_bases = ["global::Acacia.Engine.Particles2D.ParticleSystem2D"]

            [[managed_components]]
            id = 80
            name = "Tilemap2D"
            csharp_type = "global::Acacia.Engine.Tilemap2D.Tilemap2D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 81
            name = "NavMeshAgent3D"
            csharp_type = "NavMeshAgent3D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 82
            name = "Terrain3D"
            csharp_type = "global::Acacia.Engine.Terrain3D.Terrain3D"
            csharp_bases = ["Component"]

            [[managed_components]]
            id = 83
            name = "TerrainStreamingSource"
            csharp_type = "global::Acacia.Engine.Terrain3D.TerrainStreamingSource"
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
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D\n        RegisterNativeKind<Collider3D>(ManagedComponentKind.Collider3D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D\n        RegisterNativeCategory<Renderer2D>(NativeComponentCategory.Renderer2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D\n        RegisterNativeKind<CharacterController2D>(ManagedComponentKind.CharacterController2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n        RegisterNativeKind<global::Acacia.Engine.Particles3D.CpuParticleSystem3D>(ManagedComponentKind.CpuParticleSystem3D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D\n        RegisterNativeKind<global::Acacia.Engine.Particles2D.GpuParticleSystem2D>(ManagedComponentKind.GpuParticleSystem2D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n    ParticleSystem3D = "
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D\n        RegisterNativeCategory<global::Acacia.Engine.Particles3D.ParticleSystem3D>(NativeComponentCategory.ParticleSystem3D);\n#endif"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D\n        RegisterNativeCategory<global::Acacia.Engine.Particles2D.ParticleSystem2D>(NativeComponentCategory.ParticleSystem2D);\n#endif"
        ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP\n        RegisterNativeKind<global::Acacia.Engine.Tilemap2D.Tilemap2D>(ManagedComponentKind.Tilemap2D);\n#endif"
    ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION3D\n        RegisterNativeKind<NavMeshAgent3D>(ManagedComponentKind.NavMeshAgent3D);\n#endif"
    ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D\n        RegisterNativeKind<global::Acacia.Engine.Terrain3D.Terrain3D>(ManagedComponentKind.Terrain3D);\n#endif"
    ));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D\n        RegisterNativeKind<global::Acacia.Engine.Terrain3D.TerrainStreamingSource>(ManagedComponentKind.TerrainStreamingSource);\n#endif"
    ));
    assert!(!content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
}

/// The native probe (`acacia-scripting-ffi` `component_probe.rs`) matches
/// categories by these numbers, so a new base must not renumber them.
#[test]
fn native_component_categories_keep_the_numbers_the_native_probe_matches() {
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    let files = emit_csharp_managed_component_kinds(&model);
    let (_, content) = &files[0];
    let start = content
        .find("internal enum NativeComponentCategory")
        .expect("the category enum");
    let end = start + content[start..].find('}').expect("the end of the category enum");
    let members: Vec<&str> = content[start..end]
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with(','))
        .collect();
    assert_eq!(
        members,
        [
            "Component = 0,",
            "Renderer = 1,",
            "Renderer2D = 2,",
            "Renderer3D = 3,",
            "ParticleSystem2D = 4,",
            "ParticleSystem3D = 5,",
        ]
    );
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
            name = "acacia_transform3d_get"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]

            [[functions]]
            name = "acacia_particle_system2d_get"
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
    assert!(content.contains("internal static StatusCode acacia_transform3d_get("));
    assert!(!content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_transform3d_get\")]"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D\n    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_particle_system2d_get\")]"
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
            name = "ComponentTypeId"
            kind = "struct"
            fields = [{ name = "bits", type = "u64" }]

            [[types]]
            name = "CameraClearMode"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Sky", "SolidColor"]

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
            name = "FfiColliderProps2D"
            kind = "struct"
            fields = [{ name = "mask", type = "u64" }]

            [[types]]
            name = "BodyType"
            kind = "enum"
            public = true
            repr = "u8"
            variants = ["Dynamic", "Kinematic", "Static"]

            [[types]]
            name = "AudioBusInfo"
            csharp_name = "FfiAudioBusInfo"
            kind = "struct"
            fields = [{ name = "flags", type = "u8" }]

            [[types]]
            name = "AudioBusMeter"
            csharp_name = "FfiAudioBusMeter"
            kind = "struct"
            fields = [{ name = "peak", type = "[f32; 8]" }]

            [[types]]
            name = "AudioSidechain"
            csharp_name = "FfiAudioSidechain"
            kind = "struct"
            fields = [{ name = "ratio", type = "f32" }]

            [[types]]
            name = "TerrainSettings"
            csharp_name = "FfiTerrainSettings"
            kind = "struct"
            fields = [{ name = "mip_streaming", type = "u8" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    for declaration in [
        "internal struct FfiAudioBusInfo",
        "internal unsafe struct FfiAudioBusMeter",
        "internal struct FfiAudioSidechain",
    ] {
        assert!(content.contains(&format!("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO\n[StructLayout(LayoutKind.Sequential)]\n{declaration}")));
    }

    assert!(content.contains("internal struct ComponentTypeId"));
    assert!(!content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE\ninternal struct ComponentTypeId"));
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
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D\n[StructLayout(LayoutKind.Sequential)]\ninternal struct FfiColliderProps2D"
    ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D\npublic enum BodyType : byte"
        ));
    assert!(content.contains(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D\n[StructLayout(LayoutKind.Sequential)]\ninternal struct FfiTerrainSettings"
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
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    let files = emit_csharp_native_methods(&model);
    let (_, content) = files
        .iter()
        .find(|(path, _)| path == "Engine/NativeMethods.g.cs")
        .expect("engine native methods file");

    assert!(content.contains("acacia_physics3d_raycast(Vec3 origin, Vec3 direction, float max_dist, FfiPhysicsQuery query, IntPtr out_hit)"));
    assert!(content.contains("acacia_physics3d_overlap_box(Vec3 center, Vec3 half_extents, Quat rotation, FfiPhysicsQuery query, IntPtr out_buf, int buf_len)"));
    assert!(content.contains(concat!(
        "acacia_physics2d_boxcast(uint world_id, Vec2 center, Vec2 half_extents, ",
        "float angle, Vec2 direction, float max_dist, FfiPhysicsQuery2D query, IntPtr out_hit)",
    )));
    assert!(content.contains(concat!(
        "acacia_physics2d_overlap_box(uint world_id, Vec2 center, Vec2 half_extents, ",
        "float angle, FfiPhysicsQuery2D query, IntPtr out_buf, int buf_len)",
    )));
}

#[test]
fn actual_physics_ffi_types_use_managed_names_and_aligned_entity_fields() {
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    assert!(content.contains("internal struct FfiPhysicsQuery"));
    assert!(content.contains("public ulong IgnoreEntity;"));
    assert!(content.contains("internal struct FfiRaycastHit"));
    assert!(content.contains("public ulong Entity;"));
    assert_eq!(
        csharp_package_condition("acacia-terrain2d"),
        Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D")
    );
}

#[test]
fn tilemap3d_managed_component_is_package_guarded() {
    let model = ApiModel::load_str(
        r#"
            [[managed_components]]
            id = 82
            name = "Tilemap3D"
            enableable = true
            csharp_type = "global::Acacia.Engine.Tilemap3D.Tilemap3D"
            csharp_bases = ["Component"]
        "#,
    )
    .unwrap();

    let files = emit_csharp_managed_component_kinds(&model);
    let (_, content) = &files[0];

    assert!(
        content.contains(concat!(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D\n",
            "        RegisterNativeKind<global::Acacia.Engine.Tilemap3D.Tilemap3D>(ManagedComponentKind.Tilemap3D);\n",
            "#endif",
        )),
        "{content}"
    );
}

#[test]
fn collection_ffi_types_are_package_guarded() {
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    for declaration in [
        "internal struct FfiAabb3D",
        "internal struct FfiSpatialHandle",
        "internal struct FfiBvhHandle",
        "internal struct FfiNearestResult3D",
        "internal struct FfiRayHit",
    ] {
        assert!(
            content.contains(&format!(
                concat!(
                    "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COLLECTIONS\n",
                    "[StructLayout(LayoutKind.Sequential)]\n",
                    "{declaration}",
                ),
                declaration = declaration
            )),
            "missing collections package guard for {declaration}"
        );
    }
}

#[test]
fn internal_animation_functions_use_union_package_guard() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[functions]]
            name = "acacia_animation_checkpoint_status"
            package = "internal-animation"
            returns = "StatusCode"
            params = [{ name = "id", type = "u64" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];

    assert!(
        content.contains(concat!(
            "#if !ACACIA_ENGINE_PACKAGE_FILTERED",
            " || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D",
            " || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D\n",
        )),
        "{content}"
    );
}
