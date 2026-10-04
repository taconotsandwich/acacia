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
        "acacia-dev:backend_conformance:none",
        "acacia-dev:mutants:none",
        "acacia-dev:net_impairment:none",
        "acacia-dev:run_steps:none",
        "acacia-editor-runtime:video_presentation:all(+editor-package-acacia-rendering,+editor-package-acacia-video)",
        "acacia-input:provider_conformance_feature:+test-support",
        "acacia-light3d:shader_registry:+shader-authoring",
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
        "acacia-render2d:light2d_mrt:+lighting-2d",
        "acacia-script-cs:dotnet_hosting:+dotnet",
        "acacia-script-cs:nativeaot_hosting:+dotnet",
        "acacia-script-cs:script_lifecycle:+dotnet",
        "acacia-scripting-ffi:collections_ffi_smoke:+acacia-collections",
        "acacia-test-runner:managed_editor_project:+build",
        "acacia-test-runner:managed_player_project:+build",
        "acacia-test-runner:managed_project:+build",
        "acacia-test-runner:managed_web_project:+build",
        "acacia-test-runner:native_project:+build",
        "acacia-test-runner:player_project:+build",
        "acacia-tilemap:collision_integration:+physics-2d",
        "acacia-tilemap:headless_asset_server:all(+physics-2d,-render)",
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
}
