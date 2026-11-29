//! Play installs what a packaged player of the same packages installs, package
//! by package and for each dimension combination, which spans every package.

use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::{two_root_world, write_test_manifest};
use acacia_node::NodeComponentRegistry;

/// Every package of the catalog, which the parity tests span, so a build that
/// runs them links them all.
static ALL_PACKAGES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    acacia_engine_packages::catalog()
        .iter()
        .map(|package| package.id)
        .collect()
});

fn descriptor_set(world: &acacia_ecs::World) -> std::collections::BTreeSet<String> {
    world
        .resource::<NodeComponentRegistry>()
        .descriptors()
        .map(|entry| entry.component_descriptor.key.to_string())
        .collect()
}

/// The packages a project that asks for `requested` runs with.
fn resolved_packages(
    project: &Path,
    requested: &[&str],
) -> acacia_engine_packages::ResolvedEnginePackages {
    write_test_manifest(project, requested, "");
    acacia_project::manifest::ProjectManifest::load(project)
        .unwrap()
        .resolve_engine_packages()
        .unwrap()
}

/// The node components the editor authors for `packages`.
fn authored_descriptors(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
) -> std::collections::BTreeSet<String> {
    acacia_editor_manifest::build_builtin_manifest_for_packages(packages)
        .unwrap()
        .components
        .into_iter()
        .map(|component| component.key.to_string())
        .collect()
}

/// A player of `packages`, composed as a packaged build composes it.
fn player(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    graphics: acacia_runtime::PlayerGraphics,
) -> App {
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
    .add_plugins(&mut player, graphics)
    .unwrap();
    player
}

#[test]
fn every_engine_package_installs_the_players_descriptors_in_play() {
    crate::initialize_editor_registry();
    let gpu = acacia_gpu::test_helpers::try_init_gpu().expect("an adapter for package parity");
    let shaders = acacia_editor_shaders::editor_shader_library();
    let graphics = || acacia_runtime::PlayerGraphics::Device {
        device: gpu.clone(),
        shaders: shaders.clone(),
    };
    for package in acacia_engine_packages::catalog() {
        let project = tempfile::tempdir().unwrap();
        let requested = match package.kind {
            acacia_engine_packages::EnginePackageKind::Required => Vec::new(),
            acacia_engine_packages::EnginePackageKind::Optional => vec![package.id],
        };
        let packages = resolved_packages(project.path(), &requested);
        let rendering = packages.contains("acacia-rendering");
        let authored = authored_descriptors(&packages);
        let mut player = player(&packages, graphics());
        let mut play = RuntimePlayBackend::new(&ALL_PACKAGES).with_user_paths(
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
                play.play_session()
                    .unwrap()
                    .world()
                    .get_resource::<acacia_gpu::GpuDevice>()
                    .is_none()
            );
        }
        let expected = descriptor_set(&player.world);
        let actual = descriptor_set(play.play_session().unwrap().world());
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

/// Each dimension combination a project can ask for, 2D only, 3D only or
/// both, installs none of the plugins of the dimension it leaves out. A plugin
/// shows in the components it registers, so the player of a combination
/// carries no component the editor authors only for a package it left out,
/// beyond those a player with no optional package carries, which follow the
/// dimensions this build compiles rather than any package. The
/// single-package parity above cannot see this, since Play composes the same
/// plugins.
#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-physics2d",
    feature = "acacia-physics3d"
))]
#[test]
fn each_dimension_combination_installs_only_its_own_packages() {
    let gpu = acacia_gpu::test_helpers::try_init_gpu().expect("an adapter for package parity");
    let shaders = acacia_editor_shaders::editor_shader_library();
    let graphics = || acacia_runtime::PlayerGraphics::Device {
        device: gpu.clone(),
        shaders: shaders.clone(),
    };
    let project = tempfile::tempdir().unwrap();
    let mut core = player(&resolved_packages(project.path(), &[]), graphics());
    let unpackaged = descriptor_set(&core.world);
    core.shutdown().unwrap();
    for (two, three) in [
        ("acacia-physics2d", "acacia-physics3d"),
        ("acacia-rendering2d", "acacia-rendering3d"),
    ] {
        for requested in [vec![two], vec![three], vec![two, three]] {
            let packages = resolved_packages(project.path(), &requested);
            let own = authored_descriptors(&packages);
            let mut player = player(&packages, graphics());
            let installed = descriptor_set(&player.world);
            player.shutdown().unwrap();
            for left_out in [two, three] {
                if packages.contains(left_out) {
                    continue;
                }
                let theirs = authored_descriptors(&resolved_packages(project.path(), &[left_out]));
                let stray = installed
                    .intersection(&theirs)
                    .filter(|key| !own.contains(*key) && !unpackaged.contains(*key))
                    .collect::<Vec<_>>();
                assert!(
                    stray.is_empty(),
                    "{requested:?} installed components of {left_out}: {stray:?}",
                );
            }
        }
    }
}

#[cfg(all(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
#[test]
fn selected_navigation_obstacles_survive_play_hydration_in_both_dimensions() {
    crate::initialize_editor_registry();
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
        let mut play = RuntimePlayBackend::new(&[
            "acacia-navigation",
            "acacia-navigation2d",
            "acacia-navigation3d",
        ]);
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
            .play_session()
            .unwrap()
            .world()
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
