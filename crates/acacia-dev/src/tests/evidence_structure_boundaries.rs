const LEGACY_PACKAGE_WIDE_STEPS: &[&str] = &[
    "fast.dev-tests",
    "fast.ecs-tests",
    "fast.import-format-contracts",
    "fast.editor-tests",
    "fast.editor-play-tests",
    "fast.editor-runtime-tests",
    "fast.editor-mcp-tests",
    "fast.play-child-tests",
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
    "video.playback-core",
];

const LEGACY_PACKAGE_WIDE_DOC_SUITES: &[(&str, &str)] = &[
    ("fast.ecs-tests", "acacia_ecs"),
    ("fast.import-format-contracts", "acacia_import_cli"),
    ("fast.editor-tests", "acacia_editor"),
    ("fast.editor-play-tests", "acacia_editor_play"),
    ("fast.editor-runtime-tests", "acacia_editor_runtime"),
    ("fast.window-docs", "acacia_winit"),
    ("fast.play-child-tests", "acacia_play_child"),
    ("fast.script-rs-doc-tests", "acacia_script_rs"),
    ("fast.test-framework-native-sdk-docs", "acacia_test"),
    ("fast.test-framework-derive-docs", "acacia_test_derive"),
    ("fast.test-framework-host-docs", "acacia_test_host"),
    ("fast.test-framework-runner-docs", "acacia_test_runner"),
    ("physics.3d-api", "acacia_physics3d"),
    ("physics.2d-api", "acacia_physics2d"),
    ("physics.3d-rapier", "acacia_physics3d_rapier"),
    ("physics.2d-rapier", "acacia_physics2d_rapier"),
    ("isolation.node-featureless-tests", "acacia_node"),
    ("video.playback-core", "acacia_video"),
];

fn reviewed_package_wide_steps() -> std::collections::BTreeSet<&'static str> {
    LEGACY_PACKAGE_WIDE_STEPS.iter().copied().collect()
}

fn reviewed_package_wide_doc_suites() -> std::collections::BTreeSet<(&'static str, &'static str)> {
    LEGACY_PACKAGE_WIDE_DOC_SUITES.iter().copied().collect()
}
