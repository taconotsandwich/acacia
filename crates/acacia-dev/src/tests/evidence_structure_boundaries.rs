const LEGACY_PACKAGE_WIDE_STEPS: &[&str] = &[
    "fast.dev-tests",
    "fast.import-format-contracts",
    "fast.editor-tests",
    "fast.editor-runtime-tests",
    "fast.editor-mcp-tests",
    "physics.3d-api",
    "physics.2d-api",
    "physics.3d-rapier",
    "physics.2d-rapier",
    "isolation.node-featureless-tests",
    "replay.protocol-unit",
    "replay.cli-session-log",
    "viewport.canvas-pointer-mapping",
    "ui-linux.preflight",
    "ui-mac.preflight",
    "ui-mac.native-editor-smoke",
    "release.editor-build-streaming",
];

const E9_PACKAGE_WIDE_STEPS: &[&str] = &[
    "breadth.e9.acacia-api-desc",
    "breadth.e9.acacia-api-manifest",
    "breadth.e9.acacia-binary",
    "breadth.e9.acacia-collections",
    "breadth.e9.acacia-core",
    "breadth.e9.acacia-derive",
    "breadth.e9.acacia-ecs",
    "breadth.e9.acacia-graph",
    "breadth.e9.acacia-paths",
    "breadth.e9.acacia-pkg",
    "breadth.e9.acacia-project",
    "breadth.e9.acacia-reflect",
    "breadth.e9.acacia-storage",
    "breadth.e9.acacia-validation",
];

const E10_PACKAGE_WIDE_STEPS: &[&str] = &[
    "breadth.e10.acacia-animation2d",
    "breadth.e10.acacia-animation3d",
    "breadth.e10.acacia-aseprite",
    "breadth.e10.acacia-asset",
    "breadth.e10.acacia-audio",
    "breadth.e10.acacia-behavior",
    "breadth.e10.acacia-cloth",
    "breadth.e10.acacia-fbx.base",
    "breadth.e10.acacia-fbx.full",
    "breadth.e10.acacia-gizmos",
    "breadth.e10.acacia-gltf.base",
    "breadth.e10.acacia-gltf.full",
    "breadth.e10.acacia-gpu",
    "breadth.e10.acacia-gpu-test-support",
    "breadth.e10.acacia-image",
    "breadth.e10.acacia-import",
    "breadth.e10.acacia-import-protocol",
    "breadth.e10.acacia-import-support.base",
    "breadth.e10.acacia-import-support.sprite-texture",
    "breadth.e10.acacia-import-test-support",
    "breadth.e10.acacia-light2d",
    "breadth.e10.acacia-light3d",
    "breadth.e10.acacia-line",
    "breadth.e10.acacia-material",
    "breadth.e10.acacia-mesh",
    "breadth.e10.acacia-model-import",
    "breadth.e10.acacia-navigation-core",
    "breadth.e10.acacia-navigation2d",
    "breadth.e10.acacia-navigation3d",
    "breadth.e10.acacia-obj",
    "breadth.e10.acacia-post",
    "breadth.e10.acacia-render",
    "breadth.e10.acacia-render2d",
    "breadth.e10.acacia-render3d",
    "breadth.e10.acacia-rhi",
    "breadth.e10.acacia-rhi-ash",
    "breadth.e10.acacia-rhi-metal",
    "breadth.e10.acacia-rhi-wgpu",
    "breadth.e10.acacia-shader",
    "breadth.e10.acacia-shader-aot",
    "breadth.e10.acacia-terrain-import",
    "breadth.e10.acacia-terrain.runtime",
    "breadth.e10.acacia-tilemap",
    "breadth.e10.acacia-tween",
    "breadth.e10.acacia-ufbx",
    "breadth.e10.acacia-vfx",
    "breadth.e10.acacia-video",
    "breadth.e10.acacia-wgsl-minify",
];

const E11_PACKAGE_WIDE_STEPS: &[&str] = &[
    "breadth.e11.acacia",
    "breadth.e11.acacia-app",
    "breadth.e11.acacia-console",
    "breadth.e11.acacia-dylib",
    "breadth.e11.acacia-http",
    "breadth.e11.acacia-input",
    "breadth.e11.acacia-input-core",
    "breadth.e11.acacia-loader",
    "breadth.e11.acacia-net",
    "breadth.e11.acacia-net-derive",
    "breadth.e11.acacia-node",
    "breadth.e11.acacia-profiler",
    "breadth.e11.acacia-run",
    "breadth.e11.acacia-runtime",
    "breadth.e11.acacia-script-cs",
    "breadth.e11.acacia-script-rs",
    "breadth.e11.acacia-script-rs-derive",
    "breadth.e11.acacia-scripting-build",
    "breadth.e11.acacia-scripting-core",
    "breadth.e11.acacia-scripting-ffi",
    "breadth.e11.acacia-ui",
    "breadth.e11.acacia-ui-controls",
    "breadth.e11.acacia-ui-core",
    "breadth.e11.acacia-ui-layout",
    "breadth.e11.acacia-ui-paint",
    "breadth.e11.acacia-ui-style",
    "breadth.e11.acacia-ui-text",
];

const E12_PACKAGE_WIDE_STEPS: &[&str] = &[
    "breadth.e12.acacia-acceptance",
    "breadth.e12.acacia-benchmark-support",
    "breadth.e12.acacia-bindgen",
    "breadth.e12.acacia-build",
    "breadth.e12.acacia-cli",
    "breadth.e12.acacia-dev-bundle",
    "breadth.e12.acacia-editor-cli",
    "breadth.e12.acacia-editor-host",
    "breadth.e12.acacia-editor-manifest",
    "breadth.e12.acacia-editor-play",
    "breadth.e12.acacia-editor-protocol",
    "breadth.e12.acacia-editor-test-support",
    "breadth.e12.acacia-editor-theme",
    "breadth.e12.acacia-engine-packages",
    "breadth.e12.acacia-graph-view",
    "breadth.e12.acacia-graph-view-build",
    "breadth.e12.acacia-graph-view-ui",
    "breadth.e12.acacia-launcher",
    "breadth.e12.acacia-process-supervisor",
    "breadth.e12.acacia-window",
    "breadth.e12.acacia-winit",
];

const LEGACY_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    ("fast.import-format-contracts", "acacia_import_cli"),
    ("fast.editor-tests", "acacia_editor"),
    ("fast.editor-runtime-tests", "acacia_editor_runtime"),
    ("physics.3d-api", "acacia_physics3d"),
    ("physics.2d-api", "acacia_physics2d"),
    ("physics.3d-rapier", "acacia_physics3d_rapier"),
    ("physics.2d-rapier", "acacia_physics2d_rapier"),
    ("isolation.node-featureless-tests", "acacia_node"),
];

const E9_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    ("breadth.e9.acacia-api-desc", "acacia_api_desc"),
    ("breadth.e9.acacia-api-manifest", "acacia_api_manifest"),
    ("breadth.e9.acacia-binary", "acacia_binary"),
    ("breadth.e9.acacia-collections", "acacia_collections"),
    ("breadth.e9.acacia-core", "acacia_core"),
    ("breadth.e9.acacia-derive", "acacia_derive"),
    ("breadth.e9.acacia-ecs", "acacia_ecs"),
    ("breadth.e9.acacia-graph", "acacia_graph"),
    ("breadth.e9.acacia-paths", "acacia_paths"),
    ("breadth.e9.acacia-pkg", "acacia_pkg"),
    ("breadth.e9.acacia-project", "acacia_project"),
    ("breadth.e9.acacia-reflect", "acacia_reflect"),
    ("breadth.e9.acacia-storage", "acacia_storage"),
    ("breadth.e9.acacia-validation", "acacia_validation"),
];

const E10_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    ("breadth.e10.acacia-animation2d", "acacia_animation2d"),
    ("breadth.e10.acacia-animation3d", "acacia_animation3d"),
    ("breadth.e10.acacia-aseprite", "acacia_aseprite"),
    ("breadth.e10.acacia-asset", "acacia_asset"),
    ("breadth.e10.acacia-audio", "acacia_audio"),
    ("breadth.e10.acacia-behavior", "acacia_behavior"),
    ("breadth.e10.acacia-cloth", "acacia_cloth"),
    ("breadth.e10.acacia-fbx.base", "acacia_fbx"),
    ("breadth.e10.acacia-fbx.full", "acacia_fbx"),
    ("breadth.e10.acacia-gizmos", "acacia_gizmos"),
    ("breadth.e10.acacia-gltf.base", "acacia_gltf"),
    ("breadth.e10.acacia-gltf.full", "acacia_gltf"),
    ("breadth.e10.acacia-gpu", "acacia_gpu"),
    (
        "breadth.e10.acacia-gpu-test-support",
        "acacia_gpu_test_support",
    ),
    ("breadth.e10.acacia-image", "acacia_image"),
    ("breadth.e10.acacia-import", "acacia_import"),
    (
        "breadth.e10.acacia-import-protocol",
        "acacia_import_protocol",
    ),
    (
        "breadth.e10.acacia-import-support.base",
        "acacia_import_support",
    ),
    (
        "breadth.e10.acacia-import-support.sprite-texture",
        "acacia_import_support",
    ),
    (
        "breadth.e10.acacia-import-test-support",
        "acacia_import_test_support",
    ),
    ("breadth.e10.acacia-light2d", "acacia_light2d"),
    ("breadth.e10.acacia-light3d", "acacia_light3d"),
    ("breadth.e10.acacia-line", "acacia_line"),
    ("breadth.e10.acacia-material", "acacia_material"),
    ("breadth.e10.acacia-mesh", "acacia_mesh"),
    (
        "breadth.e10.acacia-model-import",
        "acacia_model_import",
    ),
    (
        "breadth.e10.acacia-navigation-core",
        "acacia_navigation_core",
    ),
    (
        "breadth.e10.acacia-navigation2d",
        "acacia_navigation2d",
    ),
    (
        "breadth.e10.acacia-navigation3d",
        "acacia_navigation3d",
    ),
    ("breadth.e10.acacia-obj", "acacia_obj"),
    ("breadth.e10.acacia-post", "acacia_post"),
    ("breadth.e10.acacia-render", "acacia_render"),
    ("breadth.e10.acacia-render2d", "acacia_render2d"),
    ("breadth.e10.acacia-render3d", "acacia_render3d"),
    ("breadth.e10.acacia-rhi", "acacia_rhi"),
    ("breadth.e10.acacia-rhi-ash", "acacia_rhi_ash"),
    ("breadth.e10.acacia-rhi-metal", "acacia_rhi_metal"),
    ("breadth.e10.acacia-rhi-wgpu", "acacia_rhi_wgpu"),
    ("breadth.e10.acacia-shader", "acacia_shader"),
    ("breadth.e10.acacia-shader-aot", "acacia_shader_aot"),
    (
        "breadth.e10.acacia-terrain-import",
        "acacia_terrain_import",
    ),
    ("breadth.e10.acacia-terrain.runtime", "acacia_terrain"),
    ("breadth.e10.acacia-tilemap", "acacia_tilemap"),
    ("breadth.e10.acacia-tween", "acacia_tween"),
    ("breadth.e10.acacia-ufbx", "acacia_ufbx"),
    ("breadth.e10.acacia-vfx", "acacia_vfx"),
    ("breadth.e10.acacia-video", "acacia_video"),
];

const E11_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    ("breadth.e11.acacia", "acacia"),
    ("breadth.e11.acacia-app", "acacia_app"),
    ("breadth.e11.acacia-console", "acacia_console"),
    ("breadth.e11.acacia-dylib", "acacia_dylib"),
    ("breadth.e11.acacia-http", "acacia_http"),
    ("breadth.e11.acacia-input", "acacia_input"),
    ("breadth.e11.acacia-input-core", "acacia_input_core"),
    ("breadth.e11.acacia-loader", "acacia_loader"),
    ("breadth.e11.acacia-net", "acacia_net"),
    ("breadth.e11.acacia-net-derive", "acacia_net_derive"),
    ("breadth.e11.acacia-node", "acacia_node"),
    ("breadth.e11.acacia-profiler", "acacia_profiler"),
    ("breadth.e11.acacia-run", "acacia_run"),
    ("breadth.e11.acacia-runtime", "acacia_runtime"),
    ("breadth.e11.acacia-script-cs", "acacia_script_cs"),
    ("breadth.e11.acacia-script-rs", "acacia_script_rs"),
    (
        "breadth.e11.acacia-script-rs-derive",
        "acacia_script_rs_derive",
    ),
    (
        "breadth.e11.acacia-scripting-build",
        "acacia_scripting_build",
    ),
    (
        "breadth.e11.acacia-scripting-core",
        "acacia_scripting_core",
    ),
    (
        "breadth.e11.acacia-scripting-ffi",
        "acacia_scripting_ffi",
    ),
    ("breadth.e11.acacia-ui", "acacia_ui"),
    ("breadth.e11.acacia-ui-controls", "acacia_ui_controls"),
    ("breadth.e11.acacia-ui-core", "acacia_ui_core"),
    ("breadth.e11.acacia-ui-layout", "acacia_ui_layout"),
    ("breadth.e11.acacia-ui-paint", "acacia_ui_paint"),
    ("breadth.e11.acacia-ui-style", "acacia_ui_style"),
    ("breadth.e11.acacia-ui-text", "acacia_ui_text"),
];

const E12_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    (
        "breadth.e12.acacia-acceptance",
        "acacia_acceptance",
    ),
    (
        "breadth.e12.acacia-benchmark-support",
        "acacia_benchmark_support",
    ),
    ("breadth.e12.acacia-bindgen", "acacia_bindgen"),
    ("breadth.e12.acacia-build", "acacia_build"),
    ("breadth.e12.acacia-cli", "acacia_cli"),
    (
        "breadth.e12.acacia-dev-bundle",
        "acacia_dev_bundle",
    ),
    (
        "breadth.e12.acacia-editor-cli",
        "acacia_editor_cli",
    ),
    (
        "breadth.e12.acacia-editor-host",
        "acacia_editor_host",
    ),
    (
        "breadth.e12.acacia-editor-manifest",
        "acacia_editor_manifest",
    ),
    (
        "breadth.e12.acacia-editor-play",
        "acacia_editor_play",
    ),
    (
        "breadth.e12.acacia-editor-protocol",
        "acacia_editor_protocol",
    ),
    (
        "breadth.e12.acacia-editor-test-support",
        "acacia_editor_test_support",
    ),
    (
        "breadth.e12.acacia-editor-theme",
        "acacia_editor_theme",
    ),
    (
        "breadth.e12.acacia-engine-packages",
        "acacia_engine_packages",
    ),
    (
        "breadth.e12.acacia-graph-view",
        "acacia_graph_view",
    ),
    (
        "breadth.e12.acacia-graph-view-build",
        "acacia_graph_view_build",
    ),
    (
        "breadth.e12.acacia-graph-view-ui",
        "acacia_graph_view_ui",
    ),
    ("breadth.e12.acacia-launcher", "acacia_launcher"),
    (
        "breadth.e12.acacia-process-supervisor",
        "acacia_process_supervisor",
    ),
    ("breadth.e12.acacia-window", "acacia_window"),
    ("breadth.e12.acacia-winit", "acacia_winit"),
];

fn reviewed_package_wide_steps() -> std::collections::BTreeSet<&'static str> {
    [
        LEGACY_PACKAGE_WIDE_STEPS,
        E9_PACKAGE_WIDE_STEPS,
        E10_PACKAGE_WIDE_STEPS,
        E11_PACKAGE_WIDE_STEPS,
        E12_PACKAGE_WIDE_STEPS,
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect()
}

fn reviewed_package_wide_doc_suites(
) -> std::collections::BTreeSet<(&'static str, &'static str)> {
    [
        LEGACY_PACKAGE_WIDE_DOC_SUITES,
        E9_PACKAGE_WIDE_DOC_SUITES,
        E10_PACKAGE_WIDE_DOC_SUITES,
        E11_PACKAGE_WIDE_DOC_SUITES,
        E12_PACKAGE_WIDE_DOC_SUITES,
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect()
}
