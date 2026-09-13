use super::super::live_control::validate_visible_host_route;
use super::*;
use acacia_editor_protocol::{
    routes::{api, HostRoute, LauncherRoute, RouteBinding},
    EditorHostErrorKind, EditorHostRequest,
};

fn resolve_control_route_json(line: &str) -> Result<ControlRoute, String> {
    let request =
        acacia_editor_protocol::decode_request(line).map_err(|error| error.to_string())?;
    resolve_control_route(&request)
}

#[test]
fn registry_resolves_live_host_override_and_missing_routes() {
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Viewport.RenderFrame","arguments":{"width":320,"height":180}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::ViewportRenderFrame {
            width: Some(320),
            height: Some(180)
        }))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.GameView.RenderFrame","arguments":{"width":640,"height":360}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::GameViewRenderFrame {
            width: Some(640),
            height: Some(360)
        }))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"pause"}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::GameViewPlay(
            PlayAction::Pause
        )))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Build.BuildScripts","arguments":{}}"#),
        Ok(ControlRoute::Live(LiveArguments::BuildScripts))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Scripting.ReloadScripts","arguments":{}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::ReloadScripts))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#),
        Ok(ControlRoute::Host(_))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Live.RenderFrame","arguments":{}}"#),
        Ok(ControlRoute::Missing)
    ));
}

#[test]
fn visible_project_window_routes_are_intercepted_by_typed_host_bindings() {
    for (api_name, expected) in [
        (
            api::LAUNCHER_LAUNCHER_OPEN_PROJECT,
            LauncherRoute::LauncherLauncherOpenProject,
        ),
        (
            api::LAUNCHER_LAUNCHER_CREATE_PROJECT,
            LauncherRoute::LauncherLauncherCreateProject,
        ),
    ] {
        let request = EditorHostRequest::new(api_name);
        let spec = match resolve_control_route(&request).unwrap() {
            ControlRoute::Host(spec) => spec,
            _ => panic!("{api_name} must resolve as a host route"),
        };
        assert_eq!(
            spec.binding,
            RouteBinding::Host(HostRoute::Launcher(expected))
        );
    }

    let live = include_str!("../../app/live_control.rs");
    assert!(live.contains("HostRoute::Launcher("));
    assert!(live.contains("dispatcher.actions.project_windows()"));
    assert!(live.contains(".dispatch_host_route("));
    assert!(!live.contains("VISIBLE_PROJECT_REPLACEMENT_ERROR"));
}

#[test]
fn visible_host_intercepts_preserve_canonical_request_validation() {
    let host = acacia_editor::host::EditorHost::new();
    let request = EditorHostRequest::new(api::EDITOR_APPLICATION_ENTER_PLAY_MODE)
        .with_argument("unknown", true.into());
    let spec = match resolve_control_route(&request).unwrap() {
        ControlRoute::Host(spec) => spec,
        _ => panic!("EnterPlayMode must resolve as a host route"),
    };

    let visible = validate_visible_host_route(&host, spec, &request)
        .expect_err("visible interception must validate before dispatch");
    let headless = host.dispatch_spec(&mut EditorSession::new(), spec, &request);

    assert_eq!(visible, headless);
    assert_eq!(
        visible.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::InvalidArguments)
    );
}

#[test]
fn visible_host_dispatch_runs_undo_and_preserves_refresh_hints() {
    let host = acacia_editor::host::EditorHost::new();
    let mut session = EditorSession::new();
    session.activate_tool("move");
    let request = EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO);
    let spec = match resolve_control_route(&request).unwrap() {
        ControlRoute::Host(spec) => spec,
        _ => panic!("Undo must resolve through the visible host adapter"),
    };

    let response = host.dispatch_spec(&mut session, spec, &request);

    assert!(response.is_success(), "{response:?}");
    assert_eq!(session.snapshot().active_tool.id(), "select");
    assert!(response.refresh_hints.iter().any(|hint| hint == "World"));
    assert!(response
        .refresh_hints
        .iter()
        .any(|hint| hint == "Inspector"));
}

#[test]
fn registry_validates_live_arguments_before_dispatch() {
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{}}"#),
        Ok(ControlRoute::Live(LiveArguments::GameViewPlay(
            PlayAction::State
        )))
    ));
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"exit"}}"#
    )
    .is_err());
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.GameView.SendText","arguments":{}}"#
    )
    .is_err());
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":[1]}}"#
    )
    .is_err());
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.Viewport.RenderFrame","arguments":{"bogus":1}}"#
    )
    .is_err());
}

#[test]
fn registry_validates_select_and_timeline_scrub_arguments() {
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Live.SelectAsset","arguments":{"path":"assets/timelines/Intro.acaciadata"}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::SelectAsset(path)))
            if path == "assets/timelines/Intro.acaciadata"
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Live.TimelineScrub","arguments":{"action":"begin","time":1.5}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::Begin { time }
        ))) if (time - 1.5).abs() < 1e-6
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Live.TimelineScrub","arguments":{"action":"update","time":2.0}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::Update { time }
        ))) if (time - 2.0).abs() < 1e-6
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Live.TimelineScrub","arguments":{"action":"end"}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::End
        )))
    ));
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.Live.TimelineScrub","arguments":{"action":"begin"}}"#
    )
    .is_err());
    assert!(resolve_control_route_json(
        r#"{"api":"Acacia.Editor.Live.TimelineScrub","arguments":{"action":"end","time":1.0}}"#
    )
    .is_err());
}

#[test]
fn live_control_decoder_rejects_incomplete_and_old_envelopes() {
    assert!(
        acacia_editor_protocol::decode_request(r#"{"api":"Acacia.Editor.GameView.Play"}"#).is_err()
    );
    assert!(acacia_editor_protocol::decode_request(
        r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{}}"#
    )
    .is_err());
}

#[test]
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_scrub_state_releases_ownership_exactly_once() {
    let mut state = acacia_editor_host::render_coordinator::TimelineScrubState::default();
    assert!(!state.is_active());
    assert!(!state.end());

    state.begin();
    assert!(state.is_active());
    assert!(state.end());
    assert!(!state.is_active());
    assert!(!state.end());
}

#[test]
fn encode_png_produces_a_valid_png_and_rejects_size_mismatch() {
    // 2x2 opaque red.
    let rgba = [255u8, 0, 0, 255].repeat(4);
    let png = encode_png(&rgba, 2, 2).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    // A buffer that does not match the claimed dimensions is rejected, not a panic.
    assert!(encode_png(&rgba, 4, 4).is_err());
}

#[test]
fn viewport_surface_metrics_track_physical_pixels() {
    assert_eq!(
        ViewportSurfaceMetrics::from_logical(320.0, 180.0, 2.0).map(|metrics| metrics.size()),
        Some((640, 360))
    );
    assert_eq!(ViewportSurfaceMetrics::from_logical(0.5, 180.0, 2.0), None);
    assert_eq!(
        ViewportSurfaceMetrics::from_logical(5000.0, 5000.0, 2.0).map(|metrics| metrics.size()),
        Some((4096, 4096))
    );
}

#[test]
fn panel_point_maps_to_buffer_pixels_on_hidpi() {
    // World viewport on a 2x display: the buffer tracks the panel size
    // (735x438 logical -> 1470x876 device), so the mapping is a pure
    // logical-to-device scale and the panel center hits the buffer center.
    let (x, y) = panel_point_to_buffer_px(735.0, 438.0, 2.0, 1470, 876, 367.5, 219.0);
    assert!((x - 735.0).abs() < 1.0e-3, "x was {x}");
    assert!((y - 438.0).abs() < 1.0e-3, "y was {y}");
}

#[test]
fn panel_point_maps_through_contain_letterboxing() {
    // Play view forced to a 1920x1080 buffer inside an 800x600-logical
    // panel on a 2x display (1600x1200 device): contain-fit scales the
    // buffer by 1600/1920 and centers it, leaving 150-device-pixel bars
    // above and below. The panel center must map to the buffer center and
    // the top edge of the image to buffer y = 0.
    let (cx, cy) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 400.0, 300.0);
    assert!((cx - 960.0).abs() < 1.0e-3, "cx was {cx}");
    assert!((cy - 540.0).abs() < 1.0e-3, "cy was {cy}");
    let (ex, ey) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 0.0, 75.0);
    assert!(ex.abs() < 1.0e-3, "ex was {ex}");
    assert!(ey.abs() < 1.0e-3, "ey was {ey}");
}

#[test]
fn game_view_profiles_cover_desktop_and_mobile_preview_shapes() {
    assert_eq!(
        game_view_profile_labels(),
        vec![
            "Free".to_string(),
            "16:9".to_string(),
            "4:3".to_string(),
            "960 x 448".to_string(),
            "Android Portrait".to_string(),
            "Android Landscape".to_string(),
            "iOS Portrait".to_string(),
            "iOS Landscape".to_string(),
        ]
    );
    assert_eq!(game_view_profile(0).unwrap().target.aspect(), 0.0);
    assert!((game_view_profile(1).unwrap().target.aspect() - 16.0 / 9.0).abs() < f32::EPSILON);
    assert!((game_view_profile(2).unwrap().target.aspect() - 4.0 / 3.0).abs() < f32::EPSILON);
    assert!((game_view_profile(3).unwrap().target.aspect() - 960.0 / 448.0).abs() < f32::EPSILON);
    assert!((game_view_profile(4).unwrap().target.aspect() - 9.0 / 20.0).abs() < f32::EPSILON);
    assert!((game_view_profile(5).unwrap().target.aspect() - 20.0 / 9.0).abs() < f32::EPSILON);
    assert!((game_view_profile(6).unwrap().target.aspect() - 9.0 / 19.5).abs() < f32::EPSILON);
    assert!((game_view_profile(7).unwrap().target.aspect() - 19.5 / 9.0).abs() < f32::EPSILON);
    assert!(game_view_profile(-1).is_none());
    assert!(game_view_profile(8).is_none());
}

/// The New Project dialog's template options are entirely data-driven: the
/// row model must mirror `acacia_project::scaffold::bundled_template_presets`
/// (the bundled `samples/*` metadata) in the same order, and the default
/// selection must be a real preset from that list, not a hardcoded index.
#[test]
fn template_preset_rows_mirror_the_bundled_presets_in_order() {
    let expected = acacia_project::scaffold::bundled_template_presets()
        .expect("the bundled sample templates must parse");
    let rows = template_preset_rows();
    assert_eq!(rows.row_count(), expected.len());
    for (row, preset) in rows.iter().zip(expected.iter()) {
        assert_eq!(row.id, preset.id);
        assert_eq!(row.label, preset.label);
    }
}

#[test]
fn default_new_project_template_id_matches_the_bundled_default() {
    let expected = acacia_project::scaffold::default_template_id()
        .expect("a bundled default template must exist");
    assert_eq!(default_new_project_template_id(), expected);
    // The default must also be one of the selectable rows, or the dialog would
    // seed a selection no button ever highlights.
    let rows = template_preset_rows();
    assert!(rows.iter().any(|row| row.id == expected));
}

#[test]
fn game_view_profiles_use_visible_render_surface() {
    let visible = Some(ViewportSurfaceMetrics {
        device_width: 1565,
        device_height: 880,
    });
    assert_eq!(
        game_view_render_metrics(visible, 0, 2.0).map(RenderBufferMetrics::size),
        Some((1565, 880))
    );
    assert_eq!(
        game_view_render_metrics(visible, 3, 2.0),
        Some(RenderBufferMetrics::new(960, 448, 1.0))
    );
    assert_eq!(game_view_render_metrics(None, 0, 2.0), None);
}

#[test]
fn game_view_metrics_fall_back_to_viewport_surface_for_authoring_preview() {
    let fallback = Some(ViewportSurfaceMetrics {
        device_width: 1280,
        device_height: 960,
    });
    assert_eq!(
        game_view_render_metrics_with_fallback(None, fallback, 1, 1.0)
            .map(RenderBufferMetrics::size),
        Some((1280, 720))
    );
    assert_eq!(
        game_view_render_metrics_with_fallback(None, fallback, 3, 1.0),
        Some(RenderBufferMetrics::new(960, 448, 1.0))
    );
    assert_eq!(
        game_view_render_metrics_with_fallback(None, None, 1, 1.0),
        None
    );
}
