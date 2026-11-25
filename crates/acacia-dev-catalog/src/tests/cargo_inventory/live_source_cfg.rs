use super::*;

#[test]
fn live_source_cfg_inventory_pins_feature_and_platform_projection() {
    let roots =
        CargoInventory::workspace_source_cfg_roots(&acacia_dev_support::workspace_root().unwrap())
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
    assert_eq!(
        projected,
        [
            "acacia-acceptance:acacia_acceptance:+harness",
            "acacia-acceptance:tween_camera_allocations:all(+acacia-rendering2d,+acacia-rendering3d,+acacia-tweening)",
            "acacia-audio:asio_driver:+asio",
            "acacia-audio:asio_runtime:+asio",
            "acacia-audio:jack_driver:+jack",
            "acacia-audio:jack_failures:+jack",
            "acacia-audio:jack_runtime:+jack",
            "acacia-audio:pipewire_driver:+pipewire",
            "acacia-audio:pipewire_runtime:+pipewire",
            "acacia-audio:pulseaudio_driver:+pulseaudio",
            "acacia-audio:pulseaudio_runtime:+pulseaudio",
            "acacia-cli:backend_conformance:none",
            "acacia-cli:net_impairment:none",
            "acacia-editor-app:acacia_editor_app:+editor-package-acacia-editor",
            "acacia-editor-host:tween_preview_bindings:all(+editor-package-acacia-editor,+editor-package-acacia-tweening)",
            "acacia-editor-host:tween_viewport:all(+editor-package-acacia-editor,+editor-package-acacia-rendering3d,+editor-package-acacia-tweening,+test-support)",
            "acacia-light3d:integration:+shader-authoring",
            "acacia-net:managed_play_admission:+script-replication",
            "acacia-net:native_script_rpc:+native-script-replication",
            "acacia-play-child:integration:+play-backend",
            "acacia-process-supervisor:integration:none",
            "acacia-script-cs:dotnet_hosting:+dotnet",
            "acacia-script-cs:script_lifecycle:+dotnet",
            "acacia-shader-aot:acacia_shader_aot:+acacia-rendering",
            "acacia-tween:admission_storage:+dimension-3d",
            "acacia-tween:hierarchy_reprovisioning:+dimension-3d",
            "acacia-tween:material_targets:+material",
            "acacia-tween:performance:+dimension-3d",
            "acacia-tween:scale:+dimension-3d",
            "acacia-tween:ui_image_targets:all(+test-fixtures,+ui)",
            "acacia-tween:ui_targets:all(+test-fixtures,+ui)",
            "acacia-video-vulkan:acacia_video_vulkan:none",
        ]
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| {
                package == "acacia-cli" && target == "backend_conformance"
            })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-cli" && target == "net_impairment" })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
}
