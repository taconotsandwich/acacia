use super::*;

#[test]
fn window_output_requires_the_explicit_window_package() {
    assert!(!runtime_config_with_packages(&["acacia-core", "acacia-render"]).has_window_output());
    assert!(runtime_config_with_packages(&["acacia-core", "acacia-window"]).has_window_output());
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

    // The working directory is always probed when provided.
    let cwd = data_dir_candidates(None, Some(Path::new("/work")));
    assert_eq!(cwd, vec![PathBuf::from("/work/data")]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn shared_coreclr_engine_bridge_prefers_owner_engine_identity() {
    let root = std::env::temp_dir().join(format!(
        "acacia-runtime-engine-bridge-{}",
        std::process::id()
    ));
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

#[cfg(all(feature = "acacia-render3d", feature = "acacia-ui"))]
#[test]
fn default_world_has_camera_and_renderable() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_ui::UiPlugin);
    ensure_visible_world(&mut app);

    assert!(app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::Camera3D>(entity)
            .is_some()
    }));
    assert!(app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::MeshRenderer>(entity)
            .is_some()
    }));
}
