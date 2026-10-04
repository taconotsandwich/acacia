use super::*;

#[test]
fn live_module_cfg_inventory_pins_every_gated_integration_test_module() {
    let inventory =
        CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
    let mut gates = inventory
        .packages
        .iter()
        .flat_map(|(package, metadata)| {
            metadata.targets.iter().flat_map(move |target| {
                target
                    .module_feature_gates
                    .iter()
                    .map(move |(module, predicate)| {
                        (
                            package.as_str(),
                            target.name.as_str(),
                            module.as_str(),
                            predicate.canonical(),
                        )
                    })
            })
        })
        .collect::<Vec<_>>();
    gates.sort();
    assert_eq!(
        gates,
        [
            ("acacia-cli", "integration", "project_test_process", "+test"),
            (
                "acacia-dylib",
                "phase_gate",
                "native_importer_provenance",
                "+native-importer",
            ),
            ("acacia-ecs", "integration", "transform_2d", "+dimension-2d"),
            ("acacia-fbx", "import", "mesh_feature", "+mesh"),
            ("acacia-fbx", "import", "no_mesh_feature", "-mesh"),
            ("acacia-http", "integration", "ffi", "+ffi"),
            (
                "acacia-import",
                "integration",
                "graph_pipeline",
                "all(+acacia-graph,+acacia-rendering,+import-worker-fixtures)",
            ),
            (
                "acacia-import",
                "integration",
                "integration",
                "+import-worker-fixtures",
            ),
            (
                "acacia-import",
                "integration",
                "model_dirty_tracking",
                "all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))",
            ),
            (
                "acacia-import",
                "integration",
                "model_parity",
                "all(+acacia-animation3d,+acacia-import-fbx,+acacia-import-gltf,+import-worker-fixtures)",
            ),
            (
                "acacia-import",
                "integration",
                "native_importer_workflow",
                "+import-worker-fixtures",
            ),
            (
                "acacia-import",
                "integration",
                "strict_contract",
                "+import-worker-fixtures",
            ),
            (
                "acacia-import",
                "integration",
                "support",
                "+import-worker-fixtures",
            ),
            (
                "acacia-import",
                "integration",
                "tiled_full_pipeline",
                "all(+acacia-rendering2d,+import-worker-fixtures)",
            ),
            (
                "acacia-import",
                "integration",
                "worker_process",
                "+import-worker-fixtures",
            ),
            (
                "acacia-input",
                "integration",
                "input_phase_gate",
                "+authoring",
            ),
            (
                "acacia-input",
                "integration",
                "provider_conformance_feature",
                "+test-support",
            ),
            (
                "acacia-light2d",
                "integration",
                "shader_compile",
                "+shader-authoring",
            ),
            ("acacia-loader", "integration", "dlc", "+authoring"),
            ("acacia-loader", "integration", "eviction_contract", "+std"),
            ("acacia-loader", "integration", "loader", "+authoring"),
            (
                "acacia-material",
                "integration",
                "lighting_ibl_variant",
                "+shader-authoring",
            ),
            (
                "acacia-model-import",
                "integration",
                "emit",
                "all(+animation,+mesh)",
            ),
            (
                "acacia-model-import",
                "integration",
                "static_emit",
                "all(+mesh,-animation)",
            ),
            ("acacia-navigation-core", "integration", "ffi", "+ffi"),
            ("acacia-navigation2d", "integration", "ffi", "+ffi"),
            ("acacia-net", "rpc", "with_authority", "+authority"),
            ("acacia-obj", "import", "mesh_feature", "+mesh"),
            (
                "acacia-post",
                "integration",
                "froxel_coverage_property",
                "+post3d",
            ),
            ("acacia-post", "integration", "post_3d_chain", "+post3d"),
            (
                "acacia-post",
                "integration",
                "shader_registry",
                "+shader-authoring",
            ),
            (
                "acacia-post",
                "integration",
                "ssao_kernel_property",
                "+post3d",
            ),
            (
                "acacia-post",
                "integration",
                "ssao_temporal_reproject",
                "+post3d",
            ),
            ("acacia-post", "integration", "ssr_ray_property", "+post3d"),
            (
                "acacia-post",
                "integration",
                "ssr_temporal_reproject",
                "+post3d",
            ),
            (
                "acacia-render",
                "integration",
                "shader_registry",
                "+shader-authoring",
            ),
            (
                "acacia-render3d",
                "integration",
                "shader_registry",
                "+shader-authoring",
            ),
            (
                "acacia-script-cs",
                "script_lifecycle",
                "ui_presentation",
                "+acacia-ui",
            ),
            (
                "acacia-shader",
                "integration",
                "graph_authoring",
                "+graph-authoring",
            ),
            (
                "acacia-shader",
                "integration",
                "shader_phase_gate",
                "all(+authoring,+compute)",
            ),
            (
                "acacia-terrain",
                "integration",
                "directory_loader",
                "+source",
            ),
            ("acacia-terrain", "integration", "end_to_end", "+authoring"),
            (
                "acacia-terrain",
                "integration",
                "end_to_end_asset_io",
                "+authoring",
            ),
            (
                "acacia-terrain",
                "integration",
                "ffi",
                "all(+authoring,+ffi)",
            ),
            (
                "acacia-terrain",
                "integration",
                "multi_terrain",
                "all(+physics-3d,+runtime-render)",
            ),
            (
                "acacia-terrain",
                "integration",
                "node_descriptor",
                "+authoring",
            ),
            (
                "acacia-terrain",
                "integration",
                "shader_parse",
                "+shader-authoring",
            ),
            (
                "acacia-terrain",
                "integration",
                "streaming_asset_io",
                "+authoring",
            ),
            (
                "acacia-terrain",
                "integration",
                "streaming_collider_integration",
                "+physics-3d",
            ),
            (
                "acacia-terrain",
                "integration",
                "terrain_despawn_cleanup",
                "all(+physics-3d,+runtime-render)",
            ),
            (
                "acacia-tween",
                "integration",
                "ffi",
                "all(+dimension-3d,+ffi)",
            ),
            (
                "acacia-tween",
                "integration",
                "profiler_tests",
                "all(+dimension-3d,+profiler)",
            ),
            (
                "acacia-tween",
                "integration",
                "property_tests",
                "+dimension-3d",
            ),
            (
                "acacia-tween",
                "integration",
                "snapshot_tests",
                "+dimension-3d",
            ),
            (
                "acacia-tween",
                "integration",
                "system_tests",
                "+dimension-3d",
            ),
            (
                "acacia-ui-paint",
                "integration",
                "shader_registry",
                "+shader-authoring",
            ),
        ]
        .map(|(package, target, module, canonical)| {
            (package, target, module, canonical.to_owned())
        })
    );
    let model_dirty = &inventory.packages["acacia-import"]
        .targets
        .iter()
        .find(|target| target.name == "integration")
        .expect("acacia-import integration target")
        .module_feature_gates["model_dirty_tracking"];
    assert_eq!(
        model_dirty.canonical(),
        "all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))"
    );
    for enabled in [
        BTreeSet::from([
            "acacia-import-obj".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
        BTreeSet::from([
            "acacia-animation3d".to_owned(),
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(model_dirty.matches(&enabled), "{enabled:?}");
    }
    for disabled in [
        BTreeSet::from(["acacia-import-obj".to_owned()]),
        BTreeSet::from([
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(!model_dirty.matches(&disabled), "{disabled:?}");
    }
}
