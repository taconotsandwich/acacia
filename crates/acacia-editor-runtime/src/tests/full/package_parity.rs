#[cfg(any(
    all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-audio"
    ),
    all(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )
))]
use super::*;

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-audio"
))]
fn descriptor_set(app: &App) -> std::collections::BTreeSet<String> {
    app.world
        .resource::<NodeComponentRegistry>()
        .descriptors()
        .map(|entry| entry.component_descriptor.key.to_string())
        .collect()
}

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-editor"
))]
#[test]
fn every_engine_package_installs_the_players_descriptors_in_play() {
    let _audio = audio_output_turn();
    let gpu = acacia_gpu::test_helpers::try_init_gpu().expect("an adapter for package parity");
    let shaders = super::super::app_stack::shader_library();
    for package in acacia_engine_packages::catalog() {
        let project = tempfile::tempdir().unwrap();
        let requested = match package.kind {
            acacia_engine_packages::EnginePackageKind::Required => Vec::new(),
            acacia_engine_packages::EnginePackageKind::Optional => vec![package.id],
        };
        write_test_manifest(project.path(), &requested, "");
        let packages = acacia_project::manifest::ProjectManifest::load(project.path())
            .unwrap()
            .resolve_engine_packages()
            .unwrap();
        let rendering = packages.contains("acacia-rendering");
        let authored = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages)
            .unwrap()
            .components
            .into_iter()
            .map(|component| component.key.to_string())
            .collect::<std::collections::BTreeSet<_>>();
        let mut player = App::new();
        player.add_plugins(acacia_app::DefaultPlugins);
        acacia_runtime::PlayerComposition::new(
            packages.enabled().to_vec(),
            Default::default(),
            acacia_runtime::PlayerOutput::Offscreen(acacia_runtime::OffscreenScreen {
                width: 64,
                height: 64,
                scale_factor: 1.0,
                focused: true,
            }),
        )
        .add_plugins(
            &mut player,
            acacia_runtime::PlayerGraphics::Device {
                device: gpu.clone(),
                shaders: shaders.clone(),
            },
        )
        .unwrap();
        let mut play = RuntimePlayBackend::new().with_user_paths(
            acacia_paths::AcaciaPaths::from_root(project.path().join("user")),
        );
        play.enter(&two_root_world(), project.path()).unwrap();
        if !rendering {
            assert!(
                player
                    .world
                    .get_resource::<acacia_gpu::GpuDevice>()
                    .is_none()
            );
            assert!(
                play.session
                    .as_ref()
                    .unwrap()
                    .app
                    .world
                    .get_resource::<acacia_gpu::GpuDevice>()
                    .is_none()
            );
        }
        let expected = descriptor_set(&player);
        let actual = descriptor_set(&play.session.as_ref().unwrap().app);
        play.exit().unwrap();
        player.shutdown().unwrap();
        assert_eq!(actual, expected, "package {} differs in Play", package.id);
        assert!(
            authored.is_subset(&expected),
            "package {} omits authored runtime components: {:?}",
            package.id,
            authored.difference(&expected).collect::<Vec<_>>(),
        );
    }
}

#[cfg(all(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[test]
fn selected_navigation_obstacles_survive_play_hydration_in_both_dimensions() {
    for (package, name, dimension, half_extents) in [
        (
            "acacia-navigation2d",
            "NavMeshObstacle2D",
            "2d",
            &[0.75, 0.5][..],
        ),
        (
            "acacia-navigation3d",
            "NavMeshObstacle3D",
            "3d",
            &[0.75, 0.5, 0.75][..],
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), &[package], "");
        let mut world = two_root_world();
        world.nodes.truncate(1);
        let node = &mut world.nodes[0];
        node.dimension = Some(dimension.into());
        node.transform_3d = (dimension == "3d").then(Default::default);
        node.transform_2d = (dimension == "2d").then(Default::default);
        node.components.insert(name.into(), acacia_binary::Value::Table(
            toml::from_str(&format!(
                "carve = true\ncarve_move_threshold = 0.2\n[shape]\nshape = \"box\"\nhalf_extents = {half_extents:?}\n"
            )).unwrap(),
        ));
        let mut play = RuntimePlayBackend::new();
        let entered = play.enter(&world, project.path()).unwrap();
        assert!(
            !entered
                .logs
                .iter()
                .any(|log| log.message.contains("Skipped component")),
            "{name}: {:?}",
            entered.logs,
        );
        let registry = play
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<NodeComponentRegistry>();
        let descriptor = registry
            .get_by_name(name)
            .expect("selected navigation descriptor");
        let key = acacia_node::file::component_storage_key(descriptor.descriptor.id);
        let descriptor = descriptor.component_descriptor.clone();
        drop(registry);
        let snapshot = play.snapshot().unwrap();
        let payload = acacia_node::file::try_decode_component_payload(
            &key,
            &snapshot.nodes[0].components[key.as_str()],
        )
        .unwrap();
        let fields =
            acacia_node::file::decode_component_fields(&descriptor, &payload.fields).unwrap();
        assert!((fields["carve_move_threshold"].as_float().unwrap() - 0.2).abs() < 1e-6);
        play.step(2).unwrap();
        play.exit().unwrap();
    }
}
