use super::*;

#[test]
fn play_snapshot_overlay_preserves_geometry() {
    use acacia_editor::play::{PlayModeBackend, PlaySessionStart};
    use acacia_editor::session::overlay_live_transforms;
    use acacia_editor_runtime::RuntimePlayBackend;

    crate::initialize_editor_registry();
    // Run the real play runtime, snapshot its live world, then overlay those
    // live transforms onto the authored world. The authored render components
    // must remain in the base node file; the overlay must only patch live
    // transforms.
    // A project of its own that enables the package of the world's render
    // components, which play refuses in a game without it: this crate's
    // directory is the editor's own project, whose native plugins a build
    // without native-play refuses.
    let project = tempfile::tempdir().expect("project root");
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
    )
    .expect("write the project manifest");
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).expect("begin empty import store");
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().expect("commit empty editor manifest");
    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"]);
    backend
        .enter(PlaySessionStart::new(&cube_world(), project.path()))
        .expect("enter play");
    backend.step(5).expect("step play");
    let live = backend.snapshot().expect("snapshot play world");

    let mut base = cube_world();
    overlay_live_transforms(&mut base, &live);

    let box_node = base
        .nodes
        .iter()
        .find(|node| node.name == "Box".into())
        .expect("box node remains authored");
    assert!(
        box_node.components.contains_key("MeshFilter"),
        "overlay must preserve the authored mesh component"
    );
    assert!(
        box_node.components.contains_key("MeshRenderer"),
        "overlay must preserve the authored renderer component"
    );
}

#[test]
fn play_overlay_applies_live_transform() {
    use acacia_editor::session::overlay_live_transforms;

    // A live snapshot that moved the Box: overlaying its transform onto the
    // authoring world (which keeps authored components) must move only the node
    // transform in the base node file.
    let mut live = cube_world();
    if let Some(box_node) = live.nodes.iter_mut().find(|node| node.name == "Box".into()) {
        box_node.transform_3d.as_mut().unwrap().position = [1.5, 0.0, 0.0];
    }
    let mut base = cube_world();
    overlay_live_transforms(&mut base, &live);

    let box_node = base
        .nodes
        .iter()
        .find(|node| node.name == "Box".into())
        .expect("box node remains authored");
    assert_eq!(box_node.transform_3d.as_ref().unwrap().position, [1.5, 0.0, 0.0]);
    assert!(
        box_node.components.contains_key("MeshFilter"),
        "overlaying live transform must not drop authored render components"
    );
}

#[test]
fn execute_command_runs_builtins_on_preview_world() {
    crate::initialize_editor_registry();
    // GPU-independent: the console registry runs against the world regardless of
    // an adapter, so this exercises the command path even in headless CI.
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);

    // A builtin that produces output.
    match renderer.execute_command("help") {
        acacia_console::CommandResult::Ok(_) => {}
        other => panic!("`help` should succeed, got {other:?}"),
    }
    // A world-mutating builtin actually reaches the preview world.
    match renderer.execute_command("spawn-empty") {
        acacia_console::CommandResult::Ok(_) => {}
        other => panic!("`spawn-empty` should succeed, got {other:?}"),
    }
    // Unknown commands surface an error instead of panicking.
    assert!(matches!(
        renderer.execute_command("definitely-not-a-command"),
        acacia_console::CommandResult::Error(_)
    ));
}

#[test]
fn resize_changes_readback_dimensions() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport resize test: no GPU adapter available");
        return;
    }

    let _ = render_ready(&mut renderer);
    renderer.resize(200, 150);
    assert_eq!(renderer.width(), 200);
    assert_eq!(renderer.height(), 150);

    let bytes = render_ready(&mut renderer);
    assert_eq!(
        bytes.len(),
        (200 * 150 * 4) as usize,
        "readback length must follow the resized dimensions"
    );
    assert!(bytes.iter().any(|&b| b != 0), "resized frame must not be blank");
}
