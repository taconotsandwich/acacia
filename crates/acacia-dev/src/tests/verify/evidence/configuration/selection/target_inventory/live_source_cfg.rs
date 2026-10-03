use super::*;

#[test]
fn live_source_cfg_inventory_pins_feature_and_platform_projection() {
    let roots = CargoInventory::workspace_source_cfg_roots(&crate::workspace_root().unwrap())
        .expect("live source cfg roots");
    let projected = roots
        .iter()
        .map(|(package, target, predicate)| {
            format!(
                "{package}:{target}:{}",
                predicate
                    .as_ref()
                    .map_or_else(|| "none".to_owned(), |predicate| predicate.canonical())
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(projected, [
        "acacia-boot-linkcheck:desktop_probe:none",
        "acacia-boot-linkcheck:qemu_boot:none",
        "acacia-cli:project_test_process:+test",
        "acacia-dev:backend_conformance:none",
        "acacia-dev:mutants:none",
        "acacia-dev:net_impairment:none",
        "acacia-dev:run_steps:none",
        "acacia-editor-runtime:video_presentation:all(+editor-package-acacia-rendering,+editor-package-acacia-video)",
        "acacia-http:ffi:+ffi",
        "acacia-import:graph_pipeline:all(+acacia-graph,+acacia-rendering,+import-worker-fixtures)",
        "acacia-import:integration:+import-worker-fixtures",
        "acacia-import:model_dirty_tracking:all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))",
        "acacia-import:model_parity:all(+acacia-animation3d,+acacia-import-fbx,+acacia-import-gltf,+import-worker-fixtures)",
        "acacia-import:native_importer_workflow:+import-worker-fixtures",
        "acacia-import:strict_contract:+import-worker-fixtures",
        "acacia-import:tiled_full_pipeline:all(+acacia-rendering2d,+import-worker-fixtures)",
        "acacia-import:worker_process:+import-worker-fixtures",
        "acacia-input:provider_conformance_feature:+test-support",
        "acacia-light3d:shader_registry:+shader-authoring",
        "acacia-model-import:emit:all(+animation,+mesh)",
        "acacia-model-import:static_emit:all(+mesh,-animation)",
        "acacia-net:authority:+authority",
        "acacia-net:ffi:+ffi",
        "acacia-net:integration:all(+authority,+interest,+interpolation,+prediction,+replication,+rpc)",
        "acacia-net:interpolation:+interpolation",
        "acacia-net:managed_play_admission:+managed-replication",
        "acacia-net:prediction:+prediction",
        "acacia-net:replication:+replication",
        "acacia-net:replication_budget:+replication",
        "acacia-net:rpc:+rpc",
        "acacia-net:schedule_ordering:all(+authority,+interest,+interpolation,+replication,+rpc)",
        "acacia-net:w45_review:all(+authority,+interest,+replication)",
        "acacia-play-child:project_play:+play-backend",
        "acacia-process-supervisor:process_tree:none",
        "acacia-render:shader_registry:+shader-authoring",
        "acacia-render2d:light2d_mrt:+lighting-2d",
        "acacia-render3d:shader_registry:+shader-authoring",
        "acacia-script-cs:dotnet_hosting:+dotnet",
        "acacia-script-cs:nativeaot_hosting:+dotnet",
        "acacia-script-cs:script_lifecycle:+dotnet",
        "acacia-scripting-ffi:collections_ffi_smoke:+acacia-collections",
        "acacia-shader:graph_authoring:+graph-authoring",
        "acacia-shader:shader_phase_gate:+compute",
        "acacia-test-runner:managed_editor_project:+build",
        "acacia-test-runner:managed_player_project:+build",
        "acacia-test-runner:managed_project:+build",
        "acacia-test-runner:managed_web_project:+build",
        "acacia-test-runner:native_project:+build",
        "acacia-test-runner:player_project:+build",
        "acacia-tilemap:collision_integration:+physics-2d",
        "acacia-tilemap:headless_asset_server:all(+physics-2d,-render)",
        "acacia-tween:profiler_tests:+profiler",
    ]);
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| {
                package == "acacia-dev" && target == "backend_conformance"
            })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-dev" && target == "net_impairment" })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| package == "acacia-dev" && target == "mutants")
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    let video_presentation = roots
        .iter()
        .find(|(package, target, _)| {
            package == "acacia-editor-runtime" && target == "video_presentation"
        })
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("video presentation source predicate");
    assert_eq!(
        video_presentation.canonical(),
        "all(+editor-package-acacia-rendering,+editor-package-acacia-video)"
    );
    let model_dirty = roots
        .iter()
        .find(|(package, target, _)| package == "acacia-import" && target == "model_dirty_tracking")
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("model dirty source predicate");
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
