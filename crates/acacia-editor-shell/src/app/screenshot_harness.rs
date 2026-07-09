use super::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::Color;
use std::rc::Rc;

struct SwPlatform {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for SwPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

fn s(v: &str) -> slint::SharedString {
    slint::SharedString::from(v)
}

fn write_package_test_project(project: &Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "screenshot-package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
        ),
    )
    .unwrap();
}

fn model<T: Clone + 'static>(items: Vec<T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from(items))
}

#[test]
#[ignore = "installs the global Slint platform; run explicitly to capture a screenshot"]
fn render_editor_screenshot() {
    const W: u32 = 1320;
    const H: u32 = 860;

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    // set_platform errors if a platform is already installed in this test
    // binary; ignore so the harness is order-independent.
    let _ = slint::platform::set_platform(Box::new(SwPlatform {
        window: window.clone(),
    }));

    let ui = MainWindow::new().expect("construct MainWindow");
    let bridge = ui.global::<EditorBridge>();
    bridge.set_project_name(s("chess"));
    bridge.set_active_tool(1);
    bridge.set_has_selection(true);
    bridge.set_selected_node_id(s("white-king"));
    bridge.set_selected_node_name(s("WhiteKing"));
    bridge.set_has_inspector_selection(true);
    bridge.set_inspector_target_id(s("white-king"));
    bridge.set_inspector_target_name(s("WhiteKing"));
    bridge.set_inspector_target_kind(s(""));
    bridge.set_inspector_target_source(s("World Node"));
    bridge.set_inspector_selection_count(1);
    bridge.set_inspector_target_type(s("node"));
    bridge.set_inspector_can_rename(true);
    bridge.set_inspector_target_enabled(true);
    bridge.set_inspector_locked(false);
    bridge.set_inspector_debug(false);
    bridge.set_can_save(true);
    bridge.set_can_undo(true);
    bridge.set_viewport_status(s("Editor camera  |  persp  |  1 selected"));

    // The dock layout is driven by the real DockState solver below (so the
    // shots show the genuine Unity-style factory layout). Capture the live
    // dock-area size it reports so the solved tree fills the panel region; the
    // initial estimate (window minus menu/toolbar/status chrome) is already
    // close.
    let dock_area = Rc::new(std::cell::Cell::new((W as f32, H as f32 - 94.0)));
    {
        let dock_area = dock_area.clone();
        bridge.on_dock_area_resized(move |w, h| dock_area.set((w, h)));
    }

    let hrow = |id: &str, name: &str, depth: i32, sel: bool, idx: i32, kids: bool| HierarchyRow {
        id: s(id),
        name: s(name),
        depth,
        selected: sel,
        index: idx,
        has_children: kids,
        expanded: kids,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: slint::SharedString::new(),
        icon_token: slint::SharedString::new(),
    };
    bridge.set_world_hierarchy_rows(model(vec![
        hrow("0", "Chessboard", 0, false, 0, true),
        hrow("1", "Board", 1, false, 1, false),
        hrow("2", "Pieces", 1, false, 2, true),
        hrow("3", "WhiteKing", 2, true, 3, false),
        hrow("4", "WhiteQueen", 2, false, 4, false),
    ]));

    let header = |group: &str, key: &str| InspectorRow {
        group: s(group),
        editor_kind: s("section-header"),
        field_key: s(key),
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let field = |group: &str, name: &str, value: &str, kind: &str, comp: &str| InspectorRow {
        group: s(group),
        name: s(name),
        value: s(value),
        editable: true,
        field_key: s(name),
        component: s(comp),
        editor_kind: s(kind),
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let vec_field =
        |group: &str, name: &str, value: &str, kind: &str, key: &str, channels: &[&str]| {
            let mut row = field(group, name, value, kind, "");
            row.field_key = s(key);
            row.value_x = s(channels.first().copied().unwrap_or(""));
            row.value_y = s(channels.get(1).copied().unwrap_or(""));
            row.value_z = s(channels.get(2).copied().unwrap_or(""));
            row.value_w = s(channels.get(3).copied().unwrap_or(""));
            row.field_key_x = s(key);
            row.field_key_y = s(key);
            row.field_key_z = s(key);
            row.field_key_w = s(key);
            row
        };
    // An expanded editable array field: one "array-header" row carrying the
    // element count plus one editable element row per entry (`field[i]`),
    // exercising the inspector's add / move / remove structure-op buttons.
    let array_header = |group: &str, name: &str, key: &str, comp: &str, count: usize| {
        let mut row = field(group, name, &count.to_string(), "array-header", comp);
        row.field_key = s(key);
        row
    };
    let array_vec3 = |group: &str, index: i32, key: &str, comp: &str, channels: &[&str]| {
        let value = channels.join(", ");
        let mut row = vec_field(
            group,
            &format!("[{index}]"),
            &value,
            "vec3",
            &format!("{key}[{index}]"),
            channels,
        );
        row.component = s(comp);
        row.array_index = index;
        row
    };
    bridge.set_inspector_rows(model(vec![
        header("Transform", "transform"),
        vec_field(
            "Transform",
            "Position",
            "0, 0.5, 0",
            "vec3",
            "position",
            &["0", "0.5", "0"],
        ),
        vec_field(
            "Transform",
            "Rotation",
            "0, 0, 0, 1",
            "quat",
            "rotation",
            &["0", "0", "0", "1"],
        ),
        vec_field(
            "Transform",
            "Scale",
            "1, 1, 1",
            "vec3",
            "scale",
            &["1", "1", "1"],
        ),
        header("MeshRenderer3D", "mesh"),
        field(
            "MeshRenderer3D",
            "Cast Shadows",
            "true",
            "bool",
            "MeshRenderer3D",
        ),
        {
            let mut row = vec_field(
                "MeshRenderer3D",
                "Tint",
                "1, 1, 1, 1",
                "rgba",
                "tint",
                &["1", "1", "1", "1"],
            );
            row.component = s("MeshRenderer3D");
            row.swatch_color = Color::from_argb_f32(1.0, 1.0, 1.0, 1.0);
            row
        },
        header("PatrolRoute", "patrol"),
        array_header("PatrolRoute", "Waypoints", "waypoints", "PatrolRoute", 3),
        array_vec3(
            "PatrolRoute",
            0,
            "waypoints",
            "PatrolRoute",
            &["0", "0", "0"],
        ),
        array_vec3(
            "PatrolRoute",
            1,
            "waypoints",
            "PatrolRoute",
            &["2", "0", "1"],
        ),
        array_vec3(
            "PatrolRoute",
            2,
            "waypoints",
            "PatrolRoute",
            &["4", "0", "3"],
        ),
    ]));

    window.set_size(slint::PhysicalSize::new(W, H));
    ui.show().expect("show MainWindow");

    // Write the shots into the worktree at <repo-root>/screenshots (resolved
    // from this crate's manifest dir), not /tmp, so they live in the tree.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../screenshots");
    std::fs::create_dir_all(dir).expect("create screenshots dir");
    let capture = |name: &str| {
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
            .save(format!("{dir}/{name}"))
            .expect("save screenshot png");
    };

    // Seed the lower-dock panels (Project / Console / Profiler) so the real
    // factory layout renders populated.
    bridge.set_folder_rows(model(vec![
        FolderRow {
            path: s(""),
            name: s("Assets"),
            depth: 0,
            asset_count: 4,
            selected: true,
        },
        FolderRow {
            path: s("models"),
            name: s("models"),
            depth: 1,
            asset_count: 2,
            selected: false,
        },
        FolderRow {
            path: s("materials"),
            name: s("materials"),
            depth: 1,
            asset_count: 2,
            selected: false,
        },
    ]));
    bridge.set_asset_child_folder_rows(model(vec![
        FolderRow {
            path: s("models"),
            name: s("models"),
            depth: 1,
            asset_count: 2,
            selected: false,
        },
        FolderRow {
            path: s("materials"),
            name: s("materials"),
            depth: 1,
            asset_count: 2,
            selected: false,
        },
    ]));
    // The synthetic fixtures are non-image assets, so each row shows its
    // per-kind glyph (via `asset_kind_icon`) rather than a thumbnail — the same
    // dispatch production rows use, so the capture exercises the real icons.
    let arow = |id: &str, name: &str, kind: &str, sel: bool| AssetRow {
        id: s(id),
        name: s(name),
        kind: s(kind),
        state: s("ready"),
        path: s(name),
        icon: s(crate::dock::sinks::asset_kind_icon(kind)),
        has_thumbnail: false,
        selected: sel,
        ..Default::default()
    };
    bridge.set_asset_rows(model(vec![
        arow("a", "King.glb", "model", true),
        arow("b", "Queen.glb", "model", false),
        arow("c", "Marble.acaciadata", "material", false),
        arow("d", "Wood.acaciadata", "material", false),
    ]));
    // Show the asset selection strip (name | labels | kind | state | path) so
    // its boxed controls are visible in the captured shot.
    bridge.set_has_asset_selection(true);
    bridge.set_selected_asset_name(s("King.glb"));
    bridge.set_selected_asset_labels(s("piece, white"));
    bridge.set_selected_asset_kind(s("model"));
    bridge.set_selected_asset_state(s("Imported"));
    bridge.set_selected_asset_path(s("assets/models/King.glb"));
    bridge.set_selected_log_index(2);
    bridge.set_selected_log_level(s("Error"));
    bridge.set_selected_log_summary(s("Script 'Mover.cs' failed to compile"));
    bridge.set_selected_log_detail(s("Script 'Mover.cs' failed to compile\nCS0103: The name 'speed' does not exist in the current context"));
    bridge.set_selected_log_source(s("scripts"));
    bridge.set_log_rows(model(vec![
            LogRow {
                index: 0,
                level: s("Info"),
                summary: s("Loaded world 'chess' (33 nodes)"),
                detail: s("Loaded world 'chess' (33 nodes)"),
                source: s("editor"),
                selected: false,
            },
            LogRow {
                index: 1,
                level: s("Warn"),
                summary: s("Material 'Wood' missing normal map"),
                detail: s("Material 'Wood' missing normal map"),
                source: s("import"),
                selected: false,
            },
            LogRow {
                index: 2,
                level: s("Error"),
                summary: s("Script 'Mover.cs' failed to compile"),
                detail: s("Script 'Mover.cs' failed to compile\nCS0103: The name 'speed' does not exist in the current context"),
                source: s("scripts"),
                selected: true,
            },
        ]));
    bridge.set_debugger_rows(model(vec![
        DebuggerRow {
            section: s("Scripts"),
            label: s("Reload state"),
            value: s("Idle"),
            detail: s("No script build or reload is active."),
            severity: s("Info"),
        },
        DebuggerRow {
            section: s("Errors"),
            label: s("scripts"),
            value: s("Script 'Mover.cs' failed to compile"),
            detail: s("Select the Log entry for full compiler diagnostics."),
            severity: s("Error"),
        },
    ]));
    bridge.set_profiler_status(s("Profiling  |  live  |  frame 4127"));
    bridge.set_frame_summary_rows(model(
        (0..64)
            .map(|i| FrameSummaryRow {
                frame: 4064 + i,
                height_frac: 0.30 + 0.55 * (((i * 7) % 13) as f32 / 13.0),
                over_budget: (i % 11) == 0,
                selected: i == 56,
            })
            .collect(),
    ));
    bridge.set_phase_rows(model(vec![
        PhaseRow {
            name: s("Update"),
            ms_text: s("4.21 ms"),
            frac: 0.62,
        },
        PhaseRow {
            name: s("Render"),
            ms_text: s("2.04 ms"),
            frac: 0.30,
        },
        PhaseRow {
            name: s("Present"),
            ms_text: s("0.55 ms"),
            frac: 0.08,
        },
    ]));
    bridge.set_system_rows(model(vec![
        SystemRow {
            name: s("PhysicsStep"),
            phase: s("Update"),
            ms_text: s("1.83 ms"),
            frac: 0.44,
        },
        SystemRow {
            name: s("TransformPropagate"),
            phase: s("Update"),
            ms_text: s("0.92 ms"),
            frac: 0.22,
        },
        SystemRow {
            name: s("ScriptUpdate"),
            phase: s("Update"),
            ms_text: s("0.71 ms"),
            frac: 0.17,
        },
        SystemRow {
            name: s("CameraCull"),
            phase: s("Render"),
            ms_text: s("0.40 ms"),
            frac: 0.10,
        },
    ]));
    bridge.set_span_rows(model(vec![
        SpanRow {
            name: s("frame"),
            depth: 0,
            ms_text: s("6.80 ms"),
        },
        SpanRow {
            name: s("simulate"),
            depth: 1,
            ms_text: s("4.21 ms"),
        },
        SpanRow {
            name: s("draw"),
            depth: 1,
            ms_text: s("2.04 ms"),
        },
    ]));
    bridge.set_gpu_pass_rows(model(vec![
        GpuPassRow {
            name: s("Shadow"),
            ms_text: s("0.61 ms"),
        },
        GpuPassRow {
            name: s("Opaque"),
            ms_text: s("0.93 ms"),
        },
        GpuPassRow {
            name: s("Post"),
            ms_text: s("0.34 ms"),
        },
    ]));

    // Warm-up draw so the dock area reports its real size via the resize
    // callback, then drive the genuine factory layout through the real dock
    // solver: Hierarchy | (World over Project/Console/Profiler) | Inspector —
    // the same Unity-style arrangement the editor opens with.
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

    // Default factory layout: Project at the bottom of the centre column.
    dock.push_models(&ui);
    let dock_leaves = bridge.get_dock_leaves();
    assert!(
        slint::Model::row_count(&dock_leaves) > 0,
        "screenshot harness should push dock leaves"
    );
    assert!(
        dock_w >= 1.0 && dock_h >= 1.0,
        "dock area should be nonzero"
    );
    let first_leaf = dock_leaves
        .row_data(0)
        .expect("first dock leaf should be present");
    assert!(
        first_leaf.w >= 1.0 && first_leaf.h >= 1.0,
        "first dock leaf should have a visible rectangle"
    );
    assert!(
        slint::Model::row_count(&first_leaf.tabs) > 0,
        "first dock leaf should contain tabs"
    );
    capture("editor-default-layout.png");

    // Same layout, lower-dock tab flipped to Console then Profiler in place.
    // Select by panel id, not tab ordinal: the bottom leaf gained tabs
    // (Debugger/Timeline/Animation/Build/Tasks) so a fixed ordinal no longer
    // lands on the intended panel.
    dock.select_panel(crate::dock::registry::LOG);
    dock.push_models(&ui);
    capture("editor-console.png");
    dock.select_panel(crate::dock::registry::PROFILER);
    dock.push_models(&ui);
    capture("editor-profiler.png");

    // Play mode: Project back at the bottom, Play -> blue Stop, tools dim. Flip
    // the center tab stack to the Game View and pause so the transport strip
    // shows the active Pause toggle and the now-enabled Step button.
    dock.select_tab(2, 0);
    dock.select_tab(1, 1);
    bridge.set_is_playing(true);
    bridge.set_is_paused(true);
    dock.push_models(&ui);
    capture("editor-play-mode.png");

    // Asset inspection: flip the inspector target to a material asset and seed
    // the editable "Material" section editor-core emits (color/text/vec2/
    // asset/bool rows, empty component, no section prefix on field-key). This
    // captures the asset path through the same dock/layout machinery so the
    // editable widgets can be eyeballed; the rows route their commits to
    // `edit-asset-field` because `inspector-target-type == "asset"`.
    bridge.set_is_playing(false);
    bridge.set_is_paused(false);
    dock.select_tab(1, 0);
    bridge.set_inspector_target_id(s("mat-marble"));
    bridge.set_inspector_target_name(s("Marble"));
    bridge.set_inspector_target_kind(s("material"));
    bridge.set_inspector_target_icon(s(crate::dock::sinks::asset_kind_icon("material")));
    bridge.set_inspector_target_source(s("Asset"));
    bridge.set_inspector_target_type(s("asset"));
    bridge.set_inspector_selection_count(1);
    bridge.set_inspector_can_rename(false);
    bridge.set_inspector_has_enabled_toggle(false);
    let mat_field = |name: &str, key: &str, value: &str, kind: &str| InspectorRow {
        group: s("Material"),
        name: s(name),
        value: s(value),
        editable: true,
        field_key: s(key),
        component: s(""),
        editor_kind: s(kind),
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let mat_color = |name: &str, key: &str, channels: [f32; 4]| {
        let value = format!(
            "{}, {}, {}, {}",
            channels[0], channels[1], channels[2], channels[3]
        );
        let mut row = mat_field(name, key, &value, "rgba");
        row.value_x = s(&channels[0].to_string());
        row.value_y = s(&channels[1].to_string());
        row.value_z = s(&channels[2].to_string());
        row.value_w = s(&channels[3].to_string());
        row.field_key_x = s(key);
        row.field_key_y = s(key);
        row.field_key_z = s(key);
        row.field_key_w = s(key);
        row.swatch_color = Color::from_argb_f32(channels[3], channels[0], channels[1], channels[2]);
        row
    };
    let mut tiling = mat_field("Tiling", "tiling", "1, 1", "vec2");
    tiling.value_x = s("1");
    tiling.value_y = s("1");
    bridge.set_inspector_rows(model(vec![
        header("Material", "material"),
        mat_color("Base Color", "base_color", [0.8, 0.2, 0.2, 1.0]),
        mat_field("Metallic", "metallic", "0.5", "text"),
        mat_field("Roughness", "roughness", "0.3", "text"),
        tiling,
        mat_field("Alpha Mode", "alpha_mode", "Opaque", "text"),
        mat_field("Albedo Texture", "albedo_texture", "Marble.png", "asset"),
        mat_field("Double Sided", "double_sided", "false", "bool"),
    ]));
    dock.push_models(&ui);
    capture("editor-material-inspector.png");

    // Project settings inspection: flip the inspector to the project-settings
    // target (empty id, "Project Settings" header) and seed one section per
    // category with the widget kinds settings rows use (vec3, text, bool,
    // enum). Field keys are category-qualified, component empty, editable, so
    // the rows route their commits to `edit-project-setting` because
    // `inspector-target-type == "project-settings"`.
    bridge.set_inspector_target_id(s(""));
    bridge.set_inspector_target_name(s("Project Settings"));
    bridge.set_inspector_target_kind(s(""));
    bridge.set_inspector_target_source(s("Project"));
    bridge.set_inspector_target_type(s("project-settings"));
    bridge.set_inspector_selection_count(0);
    bridge.set_inspector_can_rename(false);
    bridge.set_inspector_has_enabled_toggle(false);
    let set_field = |group: &str, name: &str, key: &str, value: &str, kind: &str| InspectorRow {
        group: s(group),
        name: s(name),
        value: s(value),
        editable: true,
        field_key: s(key),
        component: s(""),
        editor_kind: s(kind),
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let set_enum = |group: &str, name: &str, key: &str, value: &str, variants: &[&str]| {
        let mut row = set_field(group, name, key, value, "enum");
        row.variants = model(variants.iter().map(|v| s(v)).collect());
        row
    };
    let mut gravity = set_field(
        "Physics",
        "Gravity",
        "physics/gravity",
        "0, -9.81, 0",
        "vec3",
    );
    gravity.value_x = s("0");
    gravity.value_y = s("-9.81");
    gravity.value_z = s("0");
    bridge.set_inspector_rows(model(vec![
        header("Player", "player"),
        set_field(
            "Player",
            "Default Width",
            "player/default_width",
            "1600",
            "text",
        ),
        set_field(
            "Player",
            "Default Height",
            "player/default_height",
            "900",
            "text",
        ),
        set_enum(
            "Player",
            "Fullscreen Mode",
            "player/fullscreen_mode",
            "Windowed",
            &["Windowed", "Fullscreen", "Borderless"],
        ),
        header("Physics", "physics"),
        gravity,
        set_field(
            "Physics",
            "Fixed Timestep",
            "physics/fixed_timestep",
            "0.0167",
            "text",
        ),
        set_field(
            "Physics",
            "CCD Enabled",
            "physics/ccd_enabled",
            "true",
            "bool",
        ),
        header("Audio Mixer", "audio_mixer"),
        set_field(
            "Audio Mixer",
            "Master Volume",
            "audio_mixer/master_volume",
            "1.0",
            "text",
        ),
    ]));
    dock.push_models(&ui);
    capture("editor-project-settings-inspector.png");
}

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
    let bridge = ui.global::<EditorBridge>();
    bridge.set_project_name(s("chess"));
    let dock_area = Rc::new(std::cell::Cell::new((W as f32, H as f32 - 94.0)));
    {
        let dock_area = dock_area.clone();
        bridge.on_dock_area_resized(move |w, h| dock_area.set((w, h)));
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
    sync_build_targets_for_project(&bridge, project.path());

    assert_eq!(bridge.get_build_targets().row_count(), 3);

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
    assert!(dock.select_panel(crate::dock::registry::BUILD));
    dock.push_models(&ui);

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
