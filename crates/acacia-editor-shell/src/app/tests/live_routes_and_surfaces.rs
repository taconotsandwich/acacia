use super::*;

#[test]
fn parse_live_route_recognizes_viewport_and_game_view_routes() {
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.Viewport.RenderFrame","arguments":{"width":320,"height":180}}"#
        ),
        Some(LiveRoute::RenderFrame {
            surface: LiveSurface::Viewport,
            width: Some(320),
            height: Some(180)
        })
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.RenderFrame","arguments":{"width":640}}"#
        ),
        Some(LiveRoute::RenderFrame {
            surface: LiveSurface::GameView,
            width: Some(640),
            height: None
        })
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"enter"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Enter))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"pause"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Pause))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"resume"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Resume))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"step"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Step))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"stop"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Stop))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"exit"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play","arguments":{"action":"restart"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
    ));
    // `action` defaults to a read-only `state` query when omitted.
    assert!(matches!(
        parse_live_route(r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.Play"}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::State))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.SendText","arguments":{"text":"Hero"}}"#
        ),
        Some(LiveRoute::GameViewSendText(text)) if text == "Hero"
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":["Enter","Space"]}}"#
        ),
        Some(LiveRoute::GameViewSendInput(Ok(keys)))
            if keys == vec!["Enter".to_string(), "Space".to_string()]
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":"Enter"}}"#
        ),
        Some(LiveRoute::GameViewSendInput(Ok(keys))) if keys == vec!["Enter".to_string()]
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":[1]}}"#
        ),
        Some(LiveRoute::GameViewSendInput(Err(_)))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.Build.BuildScripts","command":true}"#
        ),
        Some(LiveRoute::BuildScripts)
    ));
    assert!(
        parse_live_route(r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.RenderFrame"}"#)
            .is_none()
    );
    assert!(parse_live_route(r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.Play"}"#).is_none());
    // Generic host routes without visible-shell state still fall through to dispatch.
    assert!(
        parse_live_route(r#"{"protocolVersion":1,"api":"Acacia.Editor.Headless.Snapshot"}"#)
            .is_none()
    );
    // Malformed input is not a live route either.
    assert!(parse_live_route("not json").is_none());
}

#[test]
fn parse_live_route_recognizes_select_and_scrub() {
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.SelectAsset","arguments":{"path":"assets/timelines/Intro.acaciadata"}}"#
        ),
        Some(LiveRoute::SelectAsset { path }) if path == "assets/timelines/Intro.acaciadata"
    ));
    assert!(parse_live_route(
        r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"t":2.0}}"#
    )
    .is_none());
    assert!(matches!(
        parse_live_route(
            r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"time":1.5}}"#
        ),
        Some(LiveRoute::ScrubTimeline { time }) if (time - 1.5).abs() < 1e-6
    ));
    // A bare scrub previews the start.
    assert!(matches!(
        parse_live_route(r#"{"protocolVersion":1,"api":"Acacia.Editor.Live.ScrubTimeline"}"#),
        Some(LiveRoute::ScrubTimeline { time }) if time == 0.0
    ));
}

#[test]
fn parse_live_route_rejects_missing_or_unsupported_protocol_versions() {
    assert!(parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play"}"#).is_none());
    let unsupported = format!(
        r#"{{"protocolVersion":{},"api":"Acacia.Editor.GameView.Play"}}"#,
        u64::MAX
    );
    assert!(parse_live_route(&unsupported).is_none());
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
