use super::*;
mod callbacks;
mod module_files;
mod owned_types;
mod pointers;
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
            name = "SampleVec3"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
                { name = "z", type = "f32" },
            ]

            [[types]]
            name = "SampleId"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "bits", type = "u64" },
            ]
        "#,
    )
    .unwrap()
}

#[test]
fn contains_ffi_prefix() {
    let model = test_model();
    let output = emit_rust_ffi_types(&model);
    assert!(output.contains("FfiSampleVec3"));
    assert!(output.contains("FfiSampleId"));
}

#[test]
fn skips_primitives() {
    let model = test_model();
    let output = emit_rust_ffi_types(&model);
    assert!(!output.contains("Ffif32"));
}

#[test]
fn contains_offset_of() {
    let model = test_model();
    let output = emit_rust_ffi_types(&model);
    assert!(output.contains("core::mem::offset_of!(FfiSampleVec3, x) == 0"));
    assert!(output.contains("core::mem::offset_of!(FfiSampleVec3, y) == 4"));
    assert!(output.contains("core::mem::offset_of!(FfiSampleVec3, z) == 8"));
    assert!(output.contains("core::mem::offset_of!(FfiSampleId, bits) == 0"));
}

#[test]
fn skips_offsets_after_usize() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "usize"
            kind = "primitive"

            [[types]]
            name = "WithUsize"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "a", type = "f32" },
                { name = "ptr", type = "usize" },
                { name = "b", type = "f32" },
            ]
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_types(&model);
    assert!(!output.contains("size_of::<FfiWithUsize>"));
    assert!(output.contains("core::mem::offset_of!(FfiWithUsize, a) == 0"));
    assert!(!output.contains("offset_of!(FfiWithUsize, b)"));
}

#[test]
fn snapshot_rust_ffi_types() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "BodyType3D"
            kind = "enum"
            repr = "u8"
            generate_ffi = true
            variants = ["Dynamic", "Kinematic", "Static"]

            [[types]]
            name = "BVec3"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "x", type = "u8" },
                { name = "y", type = "u8" },
                { name = "z", type = "u8" },
            ]

            [[types]]
            name = "Rigidbody3D"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "gravity_scale", type = "f32" },
                { name = "linear_damping", type = "f32" },
                { name = "angular_damping", type = "f32" },
                { name = "mass_override", type = "f32" },
                { name = "freeze_rotation", type = "BVec3" },
                { name = "freeze_position", type = "BVec3" },
                { name = "body_type", type = "BodyType3D" },
                { name = "ccd_enabled", type = "u8" },
                { name = "has_mass_override", type = "u8" },
            ]
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_types(&model);
    insta::assert_snapshot!(output);
}

#[test]
fn entity_fields_cross_as_ffi_entity() {
    let model = ApiModel::load_str(
        r#"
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
            name = "Finished"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "emitter", type = "Entity" },
                { name = "dimension", type = "u8" },
            ]
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_types(&model);
    assert!(output.contains("pub emitter: FfiEntity,"), "{output}");
}

#[test]
fn generated_ffi_retention_is_package_gated() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "void"
            kind = "primitive"

            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[functions]]
            name = "acacia_entity_create"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_ui_canvas_add"
            package = "acacia-ui"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_window_width"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_texture_asset_width"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_rigidbody2d_get"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_particle_system3d_get"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_persistence_last_error"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_sprite_animator_play"
            returns = "StatusCode"
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains("fn acacia_entity_create();"));
    assert!(output.contains("#[cfg(feature = \"acacia-ui\")]\n        fn acacia_ui_canvas_add();"));
    assert!(output.contains("#[cfg(feature = \"acacia-window\")]\n        fn acacia_window_width();"));
    assert!(output.contains("#[cfg(feature = \"acacia-rendering\")]\n        fn acacia_texture_asset_width();"));
    assert!(output.contains("#[cfg(feature = \"acacia-physics2d\")]\n        fn acacia_rigidbody2d_get();"));
    assert!(output.contains("#[cfg(feature = \"acacia-particles3d\")]\n        fn acacia_particle_system3d_get();"));
    assert!(output.contains("#[cfg(feature = \"acacia-persistence\")]\n        fn acacia_persistence_last_error();"));
    assert!(output.contains("#[cfg(feature = \"acacia-animation2d\")]\n        fn acacia_sprite_animator_play();"));
    assert!(
        output.contains("#[cfg(feature = \"acacia-ui\")]\n    black_box(acacia_ui_canvas_add as *const () as usize);")
    );
    assert!(
        output
            .contains("#[cfg(feature = \"acacia-window\")]\n    black_box(acacia_window_width as *const () as usize);")
    );
    assert!(output.contains(
        "#[cfg(feature = \"acacia-particles3d\")]\n    black_box(acacia_particle_system3d_get as *const () as usize);"
    ));
    assert!(output.contains(
        "#[cfg(feature = \"acacia-animation2d\")]\n    black_box(acacia_sprite_animator_play as *const () as usize);"
    ));
}

#[test]
fn behavior_exports_infer_behavior_package() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "void"
            kind = "primitive"

            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[functions]]
            name = "acacia_behavior_cancel"
            returns = "StatusCode"
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains("#[cfg(feature = \"acacia-behavior\")]\n        fn acacia_behavior_cancel();"));
    assert_eq!(inferred_ffi_package("acacia_behavior_cancel"), Some("acacia-behavior"));
}

#[test]
fn spatial_audio_exports_require_the_matching_dimension() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "acacia_audio_source2d_add"
            package = "acacia-audio"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_audio_listener3d_get_volume"
            package = "acacia-audio"
            returns = "f32"
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains(
        "#[cfg(all(feature = \"acacia-audio\", feature = \"dimension-2d\"))]\n        fn acacia_audio_source2d_add();"
    ));
    assert!(output.contains(
        "#[cfg(all(feature = \"acacia-audio\", feature = \"dimension-3d\"))]\n        fn acacia_audio_listener3d_get_volume();"
    ));
}

#[test]
fn every_audio_export_is_removed_when_the_audio_package_is_disabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let output = emit_rust_ffi_retain(&model);
    let mut previous = "";
    for line in output.lines() {
        if line.trim_start().starts_with("fn acacia_audio_") {
            assert!(
                previous.contains("feature = \"acacia-audio\""),
                "unguarded export: {line}"
            );
        }
        previous = line;
    }
}

#[test]
fn skinned_mesh_morph_exports_require_animation3d() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "StatusCode"
            kind = "primitive"

            [[functions]]
            name = "acacia_skinned_mesh_renderer_set_blend_shape_weight"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_skinned_mesh_renderer_set_morph_binding_weight"
            returns = "StatusCode"

            [[functions]]
            name = "acacia_skinned_mesh_renderer_get_skin_matrix_count"
            returns = "StatusCode"
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains(
        "#[cfg(all(feature = \"acacia-rendering3d\", feature = \"acacia-animation3d\"))]\n        fn acacia_skinned_mesh_renderer_set_blend_shape_weight();"
    ));
    assert!(output.contains(
        "#[cfg(all(feature = \"acacia-rendering3d\", feature = \"acacia-animation3d\"))]\n        fn acacia_skinned_mesh_renderer_set_morph_binding_weight();"
    ));
    assert!(output.contains(
        "#[cfg(all(feature = \"acacia-rendering3d\", feature = \"acacia-animation3d\"))]\n    black_box(acacia_skinned_mesh_renderer_set_morph_binding_weight as *const () as usize);"
    ));
    assert!(output.contains(
        "#[cfg(feature = \"acacia-rendering3d\")]\n        fn acacia_skinned_mesh_renderer_get_skin_matrix_count();"
    ));
}

#[test]
fn transform_2d_exports_require_the_core_2d_feature() {
    let names = [
        "acacia_transform2d_get_world_position",
        "acacia_transform2d_get_world_position_batch",
        "acacia_transform2d_get_world_rotation",
        "acacia_transform2d_get_world_rotation_batch",
        "acacia_transform2d_get_world",
        "acacia_transform2d_get_world_batch",
        "acacia_transform2d_get_position",
        "acacia_transform2d_get_position_batch",
        "acacia_transform2d_get_rotation",
        "acacia_transform2d_get_rotation_batch",
        "acacia_transform2d_get",
        "acacia_transform2d_set_position",
        "acacia_transform2d_set_position_batch",
        "acacia_transform2d_set_rotation",
        "acacia_transform2d_set_rotation_batch",
        "acacia_transform2d_set",
        "acacia_transform2d_set_batch",
        "acacia_transform2d_teleport",
    ];
    let functions = names
        .iter()
        .map(|name| format!("[[functions]]\nname = \"{name}\"\nreturns = \"StatusCode\"\n"))
        .collect::<Vec<_>>()
        .join("\n");
    let model = ApiModel::load_str(&format!(
        "[[types]]\nname = \"StatusCode\"\nkind = \"primitive\"\n\n{functions}"
    ))
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    for name in names {
        assert!(is_transform_2d_export(name), "{name}");
        assert!(output.contains(&format!("#[cfg(feature = \"dimension-2d\")]\n        fn {name}();")));
        assert!(output.contains(&format!(
            "#[cfg(feature = \"dimension-2d\")]\n    black_box({name} as *const () as usize);"
        )));
    }
}

#[test]
fn transform_2d_gate_does_not_capture_other_2d_entity_exports() {
    for name in ["acacia_entity_get_position_2d_debug", "acacia_transform3d_get_position"] {
        assert!(!is_transform_2d_export(name), "{name}");
    }
}

#[test]
fn script_harness_exports_require_the_test_fixtures_feature() {
    let model = ApiModel::load_str(
        "[[types]]\nname = \"StatusCode\"\nkind = \"primitive\"\n\n\
         [[functions]]\nname = \"acacia_script_harness_update\"\nreturns = \"StatusCode\"\n\n\
         [[functions]]\nname = \"acacia_script_exchange\"\nreturns = \"StatusCode\"\n",
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains("#[cfg(feature = \"test-fixtures\")]\n        fn acacia_script_harness_update();"));
    assert!(output.contains(
        "#[cfg(feature = \"test-fixtures\")]\n    black_box(acacia_script_harness_update as *const () as usize);"
    ));
    assert!(output.contains("    unsafe extern \"C\" {\n        fn acacia_script_exchange();"));
}

#[test]
fn the_harness_component_export_also_requires_authoring() {
    let model = ApiModel::load_str(
        "[[types]]\nname = \"StatusCode\"\nkind = \"primitive\"\n\n\
         [[functions]]\nname = \"acacia_script_harness_add_component\"\nreturns = \"StatusCode\"\n",
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(output.contains(concat!(
        "#[cfg(all(feature = \"test-fixtures\", feature = \"authoring\"))]\n",
        "        fn acacia_script_harness_add_component();"
    )));
}

#[test]
fn three_dimensional_render_exports_infer_render3d_package() {
    for name in [
        "acacia_material_overrides_clear_all",
        "acacia_material_overrides_set_uniform",
        "acacia_project_material_get_texture",
        "acacia_project_material_get_uniform",
        "acacia_mesh_asset_vertex_count",
        "acacia_render_pipeline_apply_config",
        "acacia_renderer_get_feature_count",
    ] {
        assert_eq!(inferred_ffi_package(name), Some("acacia-rendering3d"));
    }
}

#[test]
fn compute_exports_infer_compute_package() {
    for name in [
        "acacia_compute_buffer_create",
        "acacia_compute_shader_dispatch",
        "acacia_readback_request",
    ] {
        assert_eq!(inferred_ffi_package(name), Some("acacia-compute"));
    }
}

#[test]
fn actual_physics_layout_assertions_use_aligned_ffi_layout() {
    let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
    let modules = emit_rust_ffi_modules(&model);
    let output = modules.get("ffi_types_physics3d.rs").unwrap();

    assert!(output.contains("core::mem::size_of::<FfiPhysicsQueryFfi>() == 16"));
    assert!(output.contains("core::mem::offset_of!(FfiPhysicsQueryFfi, ignore_entity) == 8"));
    assert!(output.contains("core::mem::size_of::<FfiRaycastHitFfi>() == 40"));
    assert!(output.contains("core::mem::offset_of!(FfiRaycastHitFfi, entity) == 32"));
}

#[test]
fn generated_ffi_structs_emit_inline_compile_time_layout_assertions() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "u32"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "AlignedPair"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "tag", type = "u8" },
                { name = "id", type = "u64" },
                { name = "tail", type = "u32" },
            ]
        "#,
    )
    .unwrap();
    let emitted = emit_rust_ffi_types(&model);
    assert!(
        emitted.contains("assert!(core::mem::size_of::<FfiAlignedPair>() == 24);"),
        "generated ffi_types output must carry inline size_of layout assertions, got:\n{emitted}"
    );
    assert!(
        emitted.contains("assert!(core::mem::offset_of!(FfiAlignedPair, id) == 8);"),
        "generated ffi_types output must carry inline offset_of! layout assertions, got:\n{emitted}"
    );
    assert!(
        emitted.contains("assert!(core::mem::offset_of!(FfiAlignedPair, tail) == 16);"),
        "generated ffi_types output must carry inline offset_of! layout assertions, got:\n{emitted}"
    );

    let dir = tempfile::tempdir().unwrap();
    let valid = dir.path().join("valid.rs");
    std::fs::write(&valid, format!("#![no_std]\n{emitted}")).unwrap();
    let ok = std::process::Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-Dwarnings"])
        .arg(&valid)
        .arg("-o")
        .arg(dir.path().join("libvalid.rlib"))
        .output()
        .unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));

    let drifted = dir.path().join("drifted.rs");
    let broken = emitted.replace("pub tag: u8,", "pub tag: [u64; 2],");
    std::fs::write(&drifted, format!("#![no_std]\n{broken}")).unwrap();
    let bad = std::process::Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib"])
        .arg(&drifted)
        .arg("-o")
        .arg(dir.path().join("libdrifted.rlib"))
        .output()
        .unwrap();
    assert!(
        !bad.status.success(),
        "drifted struct layout must fail compilation at the inline assertion"
    );
}

#[test]
fn vector_fields_take_the_script_vector_types() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "Vec2"
            kind = "struct"
            fields = [{ name = "x", type = "f32" }, { name = "y", type = "f32" }]

            [[types]]
            name = "Vec3"
            kind = "struct"
            fields = [{ name = "x", type = "f32" }, { name = "y", type = "f32" }, { name = "z", type = "f32" }]

            [[types]]
            name = "Hit"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "point", type = "Vec3" },
                { name = "uv", type = "Vec2" },
            ]
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_types(&model);
    assert!(
        output.contains("    pub point: Vector3,\n    pub uv: Vector2,\n"),
        "{output}"
    );
}

#[test]
fn no_ffi_types_when_disabled() {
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
                { name = "y", type = "f32" },
                { name = "z", type = "f32" },
            ]
        "#,
    )
    .unwrap();
    let output = emit_rust_ffi_types(&model);
    assert_eq!(output, "// Auto-generated by acacia-bindgen. Do not edit.\n");
}

#[test]
fn managed_component_enablement_lists_the_enableable_kinds() {
    let model = ApiModel::load_str(
        r#"
            [[managed_components]]
            id = 0
            name = "Light"
            enableable = true
            csharp_type = "Light"

            [[managed_components]]
            id = 1
            name = "Filter"
            csharp_type = "Filter"

            [[managed_components]]
            id = 2
            name = "Camera"
            enableable = true
            csharp_type = "Camera"
        "#,
    )
    .unwrap();

    assert_eq!(
        emit_rust_managed_component_enablement(&model),
        "// Auto-generated by acacia-bindgen. Do not edit.\n\n\
         /// Whether C# gives managed component `kind` an `Enabled` property.\n\
         pub const fn managed_component_enableable(kind: u32) -> bool {\n    \
         matches!(kind, 0 | 2)\n\
         }\n"
    );
}

#[test]
fn color_uses_acacia_core_color_in_assertions_and_types() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "Color"
            kind = "struct"
            namespace = "Acacia.Engine.Mathematics"
            fields = [
                { name = "r", type = "f32" },
                { name = "g", type = "f32" },
                { name = "b", type = "f32" },
                { name = "a", type = "f32" },
            ]

            [[types]]
            name = "TextData"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "color", type = "Color" },
            ]
        "#,
    )
    .unwrap();

    let types = emit_rust_ffi_types(&model);
    assert!(types.contains("pub color: acacia_core::Color,"));
    assert!(types.contains("core::mem::size_of::<FfiTextData>() == 16"));
    assert!(types.contains("core::mem::offset_of!(FfiTextData, color) == 0"));
    assert!(!types.contains("struct FfiColor"));
}

#[test]
fn ffi_retention_respects_targets_retain_wasm_and_entry_point() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u32"
            kind = "primitive"

            [[functions]]
            name = "acacia_error_get_last"
            returns = "u32"

            [[functions]]
            name = "acacia_net_get_last_error"
            entry_point = "acacia_error_get_last"
            package = "acacia-networking"
            returns = "u32"

            [[functions]]
            name = "acacia_http_server_stop"
            targets = "native"
            package = "acacia-http-server"
            returns = "u32"

            [[functions]]
            name = "acacia_script_fixed_arena_page_address"
            targets = "native"
            retain_wasm = true
            returns = "u32"

            [[functions]]
            name = "acacia_web_fixed_arena_read"
            targets = "browser"
            returns = "u32"
        "#,
    )
    .unwrap();

    let retain = emit_rust_ffi_retain(&model);
    assert_eq!(retain.matches("fn acacia_error_get_last();").count(), 1);
    assert!(!retain.contains("acacia_net_get_last_error"));
    assert!(retain.contains(concat!(
        "#[cfg(all(not(target_arch = \"wasm32\"), feature = \"acacia-http-server\"))]\n",
        "        fn acacia_http_server_stop();",
    )));
    assert!(retain.contains("        fn acacia_script_fixed_arena_page_address();"));
    assert!(!retain.contains("not(target_arch = \"wasm32\"))]\n        fn acacia_script_fixed_arena_page_address"));
    assert!(!retain.contains("acacia_web_fixed_arena_read"));
}

#[test]
fn inferred_ffi_package_matches_each_disjunction_prefix() {
    assert_eq!(
        inferred_ffi_package("acacia_animator3d_play"),
        Some("acacia-animation3d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_animation_blend"),
        Some("acacia-animation3d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_sprite_atlas_id"),
        Some("acacia-rendering2d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_sprite_renderer_set_sprite"),
        Some("acacia-rendering2d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_sorting_group_get_sort_layer"),
        Some("acacia-rendering2d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_sprite_mask_get_sprite"),
        Some("acacia-rendering2d")
    );
    assert_eq!(
        inferred_ffi_package("acacia_texture_atlas_create"),
        Some("acacia-rendering2d")
    );
}

#[test]
fn inferred_ffi_package_places_runtime_render_texture_exports_in_rendering() {
    assert_eq!(
        inferred_ffi_package("acacia_runtime_render_texture_create"),
        Some("acacia-rendering")
    );
}

#[test]
fn inferred_ffi_package_places_runtime_skin_exports_in_animation2d() {
    assert_eq!(
        inferred_ffi_package("acacia_runtime_skin2d_create"),
        Some("acacia-animation2d")
    );
}

#[test]
fn inferred_ffi_package_matches_collider_and_joint_exports() {
    assert_eq!(
        inferred_ffi_package("acacia_collider3d_set_shape"),
        Some("acacia-physics3d")
    );
    assert_eq!(inferred_ffi_package("acacia_joint3d_set"), Some("acacia-physics3d"));
    assert_eq!(
        inferred_ffi_package("acacia_collider2d_set_shape"),
        Some("acacia-physics2d")
    );
    assert_eq!(inferred_ffi_package("acacia_joint2d_set"), Some("acacia-physics2d"));
}

#[test]
fn ffi_rust_type_preserves_primitives_and_non_generated_structs() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "i32"
            kind = "primitive"

            [[types]]
            name = "u32"
            kind = "primitive"

            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "bool"
            kind = "primitive"

            [[types]]
            name = "Plain"
            kind = "struct"
            fields = [{ name = "raw", type = "i32" }]

            [[types]]
            name = "Gen"
            kind = "struct"
            generate_ffi = true
            fields = [{ name = "count", type = "u32" }]

            [[types]]
            name = "Holder"
            kind = "struct"
            generate_ffi = true
            fields = [
                { name = "signed", type = "i32" },
                { name = "scalar", type = "f32" },
                { name = "flag", type = "bool" },
                { name = "plain", type = "Plain" },
                { name = "gen", type = "Gen" },
                { name = "opaque", type = "*mut void" },
            ]
        "#,
    )
    .unwrap();

    let output = emit_rust_ffi_types(&model);
    assert!(output.contains("    pub signed: i32,\n"), "{output}");
    assert!(output.contains("    pub scalar: f32,\n"), "{output}");
    assert!(output.contains("    pub flag: u8,\n"), "{output}");
    assert!(output.contains("    pub plain: Plain,\n"), "{output}");
    assert!(output.contains("    pub gen: FfiGen,\n"), "{output}");
    assert!(output.contains("    pub opaque: *mut core::ffi::c_void,\n"), "{output}");
}

#[test]
fn internal_animation_exports_require_either_animation_package_feature() {
    let model = ApiModel::load_str(
        "[[types]]\nname = \"StatusCode\"\nkind = \"primitive\"\n\n\
         [[functions]]\nname = \"acacia_animation_checkpoint_status\"\n\
         package = \"internal-animation\"\nreturns = \"StatusCode\"\n",
    )
    .unwrap();
    let output = emit_rust_ffi_retain(&model);

    assert!(
        output.contains(concat!(
            "#[cfg(any(feature = \"acacia-animation2d\", feature = \"acacia-animation3d\"))]\n",
            "        fn acacia_animation_checkpoint_status();",
        )),
        "{output}"
    );
    assert!(
        output.contains(concat!(
            "#[cfg(any(feature = \"acacia-animation2d\", feature = \"acacia-animation3d\"))]\n",
            "    black_box(acacia_animation_checkpoint_status as *const () as usize);",
        )),
        "{output}"
    );
}
