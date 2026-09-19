use super::*;

/// Renders the docked Build panel through the software renderer and writes a
/// PNG, so the package-filtered platform dropdown can be eyeballed without a
/// display. Also asserts the bridge round-trip: only enabled platform packages
/// surface as targets.
/// Ignored like its sibling; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_build_panel_screenshot
#[test]
#[ignore = "installs the global Slint platform; run explicitly to capture a screenshot"]
fn render_build_panel_screenshot() {
    const W: u32 = 1320;
    const H: u32 = 860;

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let _ = slint::platform::set_platform(Box::new(SwPlatform {
        window: window.clone(),
    }));

    let ui = MainWindow::new().expect("construct MainWindow");
    crate::app::controls_logic::wire_controls_logic(
        crate::app::action_surface::ActionSurface::main(&ui),
    );
    let bridge = ui.global::<EditorBridge>();
    let build = ui.global::<BuildContract>();
    let actions = ui.global::<crate::EditorActions>();
    bridge.set_project_name(s("chess"));
    let dock_area = Rc::new(std::cell::Cell::new((W as f32, H as f32 - 94.0)));
    {
        let dock_area = dock_area.clone();
        actions.on_dock_area_resized(move |w, h| dock_area.set((w, h)));
    }

    let project = tempfile::tempdir().unwrap();
    write_package_test_project(
        project.path(),
        &[
            "acacia-platform-macos",
            "acacia-platform-android",
            "acacia-platform-ios-sim",
        ],
    );

    // Seed the dropdown exactly as the shell does at startup, then select the
    // docked Build panel so the capture shows the live ComboField.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", project.path().display().to_string(), "Loaded");
    crate::dock::sinks::sync_hints(
        &ui,
        &EditorSession::from_state(state).snapshot(),
        &[acacia_editor::session::EditorRefreshHint::Project],
        &crate::thumbnails::create_thumbnail_cache(),
    );

    assert_eq!(build.get_build_targets().row_count(), 3);

    window.set_size(slint::PhysicalSize::new(W, H));
    ui.show().expect("show MainWindow");
    window.window().request_redraw();
    {
        let mut warm = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
        let stride = warm.width() as usize;
        window.draw_if_needed(|renderer| {
            renderer.render(warm.make_mut_slice(), stride);
        });
    }
    let (dock_w, dock_h) = dock_area.get();
    let mut dock = DockState::new();
    dock.set_area(dock_w, dock_h);
    assert!(dock.select_panel(acacia_editor::panels::BUILD));
    crate::dock::bind::push_models(&mut dock, &ui);

    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../screenshots");
    std::fs::create_dir_all(dir).expect("create screenshots dir");
    window.window().request_redraw();
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
    let stride = buffer.width() as usize;
    let drawn = window.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), stride);
    });
    assert!(drawn, "software renderer did not draw a frame");
    let pixels = buffer.make_mut_slice();
    let mut raw = Vec::with_capacity(pixels.len() * 3);
    for p in pixels.iter() {
        raw.push(p.r);
        raw.push(p.g);
        raw.push(p.b);
    }
    image::RgbImage::from_raw(W, H, raw)
        .expect("pixel buffer -> image")
        .save(format!("{dir}/build-dialog.png"))
        .expect("save screenshot png");
}
