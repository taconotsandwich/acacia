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
            "acacia-editor-runtime:integration:all(+editor-package-acacia-rendering,+editor-package-acacia-video)",
            "acacia-light3d:integration:+shader-authoring",
            "acacia-net:managed_play_admission:+script-replication",
            "acacia-net:native_script_rpc:+native-script-replication",
            "acacia-play-child:integration:+play-backend",
            "acacia-process-supervisor:integration:none",
            "acacia-script-cs:dotnet_hosting:+dotnet",
            "acacia-script-cs:script_lifecycle:+dotnet",
            "acacia-shader-aot:acacia_shader_aot:+acacia-rendering",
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
    let video_presentation = roots
        .iter()
        .find(|(package, target, _)| package == "acacia-editor-runtime" && target == "integration")
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("video presentation source predicate");
    assert_eq!(
        video_presentation.canonical(),
        "all(+editor-package-acacia-rendering,+editor-package-acacia-video)"
    );
}
