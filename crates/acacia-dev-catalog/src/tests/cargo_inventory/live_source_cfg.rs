use super::*;

#[test]
fn live_source_cfg_inventory_pins_feature_and_platform_projection() {
    let roots = CargoInventory::workspace_source_cfg_roots(&acacia_dev_support::workspace_root().unwrap())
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
            "acacia-audio:asio_driver:+asio",
            "acacia-audio:asio_runtime:+asio",
            "acacia-audio:jack_driver:+jack",
            "acacia-audio:jack_failures:+jack",
            "acacia-audio:jack_runtime:+jack",
            "acacia-audio:pipewire_driver:+pipewire",
            "acacia-audio:pipewire_runtime:+pipewire",
            "acacia-audio:pulseaudio_driver:+pulseaudio",
            "acacia-audio:pulseaudio_runtime:+pulseaudio",
            "acacia-audio-ffi:audio_processors:none",
            "acacia-audio-ffi:managed-audio:none",
            "acacia-audio-ffi:managed_audio_processors:none",
            "acacia-behavior-animation:integration:any(+animation2d,+animation3d)",
            "acacia-behavior-ffi:script_lifecycle:none",
            "acacia-cli:backend_conformance:none",
            "acacia-cli:net_impairment:none",
            "acacia-editor-app:acacia_editor_app:+editor-package-acacia-editor",
            "acacia-light3d:integration:+shader-authoring",
            "acacia-net:native_script_rpc:+native-script-replication",
            "acacia-net-ffi:clr_replication:none",
            "acacia-net-ffi:managed_play_admission:none",
            "acacia-physics3d-ffi:rigidbody_lookup:none",
            "acacia-play-child:integration:+play-backend",
            "acacia-process-supervisor:integration:none",
            "acacia-script-cs:dotnet_hosting:+dotnet",
            "acacia-script-cs:managed_exports:+test-harness",
            "acacia-script-cs:script_lifecycle:none",
            "acacia-terrain3d-ffi:terrain_scripting:none",
            "acacia-tween:admission_storage:+dimension-3d",
            "acacia-tween:camera_allocations:any(+camera-2d,+camera-3d)",
            "acacia-tween:hierarchy_reprovisioning:+dimension-3d",
            "acacia-tween:material_targets:+material",
            "acacia-tween:performance:+dimension-3d",
            "acacia-tween:scale:+dimension-3d",
            "acacia-tween:ui_image_targets:all(+test-fixtures,+ui)",
            "acacia-tween:ui_targets:all(+test-fixtures,+ui)",
            "acacia-ui-ffi:ui_presentation:none",
            "acacia-video:integration:any(+authoring,+ui)",
            "acacia-video-vulkan:acacia_video_vulkan:none",
        ]
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-cli" && target == "backend_conformance" })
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
