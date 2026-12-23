use super::*;

#[test]
fn window_output_requires_the_explicit_window_package() {
    assert!(!runtime_config_with_packages(&["acacia-core", "acacia-rendering"]).has_window_output());
    assert!(runtime_config_with_packages(&["acacia-core", "acacia-window"]).has_window_output());
}

/// A project that names only 2D physics gets the 2D plugin and never the 3D
/// one, even in a player built with both.
#[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
#[test]
fn physics_2d_project_boots_without_the_3d_physics_plugin() {
    let config = runtime_config_with_packages(&["acacia-core", "acacia-physics2d"]);
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::plugins::add_platform_plugins_for_config(&mut app, &config, PlayerGraphics::default());
    if let Some(failure) = app.world.get_resource::<StartupError>() {
        panic!("2D physics project failed to start: {}", failure.summary());
    }
    app.run_once();
    app.update();

    assert!(app.world.get_resource::<acacia_physics2d::PhysicsWorlds2D>().is_some());
    assert!(
        app.world.get_resource::<acacia_physics3d::PhysicsWorld3D>().is_none(),
        "a 2D-only physics project installed PhysicsPlugin3D"
    );
    app.shutdown().expect("2D physics project shutdown");
}

#[test]
fn data_dir_candidates_cover_platform_layouts() {
    use std::path::{Path, PathBuf};

    // iOS: the bundle is flat — the executable and `data` both sit at the
    // `<App>.app` root, so assets are discovered beside the executable.
    let ios = data_dir_candidates(Some(Path::new("/var/containers/App.app/MyGame")), None);
    assert!(ios.contains(&PathBuf::from("/var/containers/App.app/data")));

    // macOS: `<App>.app/Contents/MacOS/<exe>` keeps assets in the sibling
    // Resources directory.
    let macos = data_dir_candidates(Some(Path::new("/Apps/Game.app/Contents/MacOS/Game")), None);
    assert!(macos.contains(&PathBuf::from("/Apps/Game.app/Contents/Resources/data")));

    let editor = data_dir_candidates(
        Some(Path::new("/opt/acacia/bin/acacia-editor-app")),
        Some(Path::new("/wrong-app")),
    );
    let launcher = data_dir_candidates(
        Some(Path::new("/opt/acacia/bin/acacia-launcher-app")),
        Some(Path::new("/wrong-app")),
    );
    assert_eq!(editor[0], Path::new("/opt/acacia/share/acacia-editor-app/data"));
    assert_eq!(launcher[0], Path::new("/opt/acacia/share/acacia-launcher-app/data"));

    // The working directory is always probed when provided.
    let cwd = data_dir_candidates(None, Some(Path::new("/work")));
    assert_eq!(cwd, vec![PathBuf::from("/work/data")]);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
#[test]
fn shared_coreclr_engine_bridge_prefers_owner_engine_identity() {
    let root = std::env::temp_dir().join(format!("acacia-runtime-engine-bridge-{}", std::process::id()));
    let owner_dir = root.join("owner");
    let requested_dir = root.join("requested");
    std::fs::create_dir_all(&owner_dir).expect("create owner dir");
    std::fs::create_dir_all(&requested_dir).expect("create requested dir");
    let owner_engine = owner_dir.join("Acacia.Engine.dll");
    let requested_engine = requested_dir.join("Acacia.Engine.dll");
    std::fs::write(&owner_engine, b"owner").expect("write owner engine");
    std::fs::write(&requested_engine, b"requested").expect("write requested engine");

    assert_eq!(
        resolve_engine_bridge_dll(Some(&owner_engine), &requested_engine).unwrap(),
        owner_engine
    );
    assert_eq!(
        resolve_engine_bridge_dll(None, &requested_engine).unwrap(),
        requested_engine
    );

    std::fs::remove_dir_all(root).expect("clean temp dir");
}

#[test]
fn data_discovery_prefers_an_override_only_when_it_exists() {
    let existing = tempfile::tempdir().expect("create override directory");
    assert_eq!(
        crate::asset_data::discover_data_dir(Some(existing.path())),
        Some(existing.path().to_path_buf())
    );
    let missing = existing.path().join("missing");
    assert_ne!(crate::asset_data::discover_data_dir(Some(&missing)), Some(missing));
}

/// The standard plugin pipeline installs core runtime services when no
/// rendering package is configured.
#[test]
fn standard_platform_plugins_install_core_services_without_rendering() {
    let config = runtime_config_with_packages(&["acacia-core"]);
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::plugins::add_platform_plugins_for_config(&mut app, &config, PlayerGraphics::default());
    if let Some(failure) = app.world.get_resource::<StartupError>() {
        panic!("core project failed to start: {}", failure.summary());
    }
    assert!(app.world.get_resource::<acacia_loader::AssetServer>().is_some());
    assert!(app.world.get_resource::<acacia_node::NodeComponentRegistry>().is_some());
    app.shutdown().expect("core project shutdown");
}

#[cfg(all(feature = "acacia-rendering", not(target_arch = "wasm32"), not(feature = "server")))]
#[test]
fn a_headless_player_loads_shaders_without_a_graphics_device() {
    let mut config = runtime_config_with_packages(&["acacia-core", "acacia-rendering"]);
    config.output = PlayerOutput::Headless;
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::plugins::add_platform_plugins_for_config(&mut app, &config, PlayerGraphics::default());
    if let Some(failure) = app.world.get_resource::<StartupError>() {
        panic!("headless player failed to start: {}", failure.summary());
    }
    app.run_once();
    app.update();

    assert!(app.world.get_resource::<acacia_gpu::GpuDevice>().is_none());
    assert!(
        app.world
            .resource::<acacia_shader::ShaderVariantCache>()
            .library()
            .is_empty()
    );
    app.shutdown().expect("headless player shutdown");
}
