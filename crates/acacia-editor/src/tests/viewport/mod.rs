use super::*;

const TEXTURE_ID: ViewportTextureId = ViewportTextureId::new(0x0000_0007_0000_002a);

fn cpu_surface(
    kind: ViewportSurfaceKind,
    readiness: ViewportReadiness,
    overlay_plane: ViewportOverlayPlane,
) -> ViewportPresentationSurface {
    ViewportPresentationSurface::cpu_readback(kind, TEXTURE_ID, 321, 180, 2.0, readiness, overlay_plane)
}

#[test]
fn rgba8_format_is_exactly_four_bytes_per_pixel() {
    assert_eq!(RGBA8_BYTES_PER_PIXEL, 4);
    assert_eq!(ViewportPixelFormat::Rgba8.bytes_per_pixel(), 4);
}

#[test]
fn cpu_readback_surface_identifies_its_engine_texture_and_tight_rows() {
    let surface = cpu_surface(
        ViewportSurfaceKind::EditorWorld,
        ViewportReadiness {
            readback_pending: true,
            completed_readbacks: 3,
        },
        ViewportOverlayPlane::Separate,
    );

    assert_eq!(surface.source_texture_id, TEXTURE_ID);
    assert_eq!(surface.source_texture_id.value(), 0x0000_0007_0000_002a);
    assert_eq!(surface.width, 321);
    assert_eq!(surface.height, 180);
    assert_eq!(surface.scale_factor, 2.0);
    assert_eq!(surface.pixel_format, ViewportPixelFormat::Rgba8);
    assert_eq!(surface.tight_bytes_per_row(), 321 * 4);
    assert_eq!(surface.row_stride, ViewportRowStride::PaddedReadbackDepaddedToTight);
    assert_eq!(surface.payload_route, ViewportPayloadRoute::CpuReadbackFrame);
}

#[test]
fn pending_readback_does_not_claim_a_completed_frame() {
    let readiness = ViewportReadiness {
        readback_pending: true,
        completed_readbacks: 0,
    };

    assert!(readiness.readback_pending);
    assert!(!readiness.has_completed_readback());
}

#[test]
fn completed_readback_count_survives_when_no_readback_is_pending() {
    let readiness = ViewportReadiness {
        readback_pending: false,
        completed_readbacks: 9,
    };

    assert!(!readiness.readback_pending);
    assert!(readiness.has_completed_readback());
    assert_eq!(readiness.completed_readbacks, 9);
}

#[test]
fn editor_and_runtime_surfaces_express_distinct_overlay_planes() {
    let readiness = ViewportReadiness {
        readback_pending: false,
        completed_readbacks: 1,
    };
    let editor = cpu_surface(
        ViewportSurfaceKind::EditorWorld,
        readiness,
        ViewportOverlayPlane::Separate,
    );
    let runtime = cpu_surface(
        ViewportSurfaceKind::RuntimeGameView,
        readiness,
        ViewportOverlayPlane::None,
    );

    assert_eq!(editor.kind, ViewportSurfaceKind::EditorWorld);
    assert_eq!(editor.overlay_plane, ViewportOverlayPlane::Separate);
    assert_eq!(runtime.kind, ViewportSurfaceKind::RuntimeGameView);
    assert_eq!(runtime.overlay_plane, ViewportOverlayPlane::None);
    assert_eq!(
        editor.frame_retention,
        ViewportFrameRetention::LastCompletedOnDeviceLossOrUnavailable
    );
    assert_eq!(runtime.frame_retention, editor.frame_retention);
}

#[test]
fn reserved_texture_route_carries_the_texture_store_identity() {
    let route = ViewportPayloadRoute::TextureId(TEXTURE_ID);

    assert_eq!(route, ViewportPayloadRoute::TextureId(TEXTURE_ID));
    let ViewportPayloadRoute::TextureId(texture_id) = route else {
        panic!("texture-id route must carry its texture identity");
    };
    assert_eq!(texture_id.value(), 0x0000_0007_0000_002a);
}

#[test]
fn builtin_tool_ids_round_trip_and_declared_tools_are_listed() {
    use crate::state::{BuiltinTool, EditorState, ToolEntry, ToolIcon, ToolId};

    for tool in BuiltinTool::ALL {
        assert_eq!(BuiltinTool::from_id(tool.id()), Some(tool));
        assert_eq!(ToolId::from(tool).builtin(), Some(tool));
    }
    assert_eq!(BuiltinTool::from_id("acme.paint"), None);

    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("assets/icons")).unwrap();
    std::fs::write(project.path().join("assets/icons/paint.png"), b"png").unwrap();
    let mut state = EditorState::default();
    state.set_project("Game", project.path().to_string_lossy(), "");
    state.replace_declared_tools(vec![
        ToolEntry::declared("acme.paint", "Paint", "assets/icons/paint.png", 15),
        ToolEntry::declared("acme.erase", "Erase", "assets/icons/erase.png", 40),
        ToolEntry::declared("move", "Other Move", "assets/icons/paint.png", 5),
    ]);

    let snapshot = state.snapshot();
    let listed: Vec<&str> = snapshot.tools.entries().iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(
        listed,
        [
            "select",
            "move",
            "acme.paint",
            "rotate",
            "scale",
            "acme.erase",
            "universal",
            "rect",
        ],
        "declared tools join the built-ins by order; one reusing a built-in id is refused"
    );
    let paint = snapshot.tools.get("acme.paint").unwrap();
    assert_eq!(paint.display_name, "Paint");
    assert_eq!(paint.icon, ToolIcon::Asset("assets/icons/paint.png".into()));
    assert_eq!(
        snapshot.tools.get("acme.erase").unwrap().icon,
        ToolIcon::Default,
        "an icon the project does not have falls back to the default icon"
    );
    assert_eq!(
        snapshot.tools.get("move").unwrap().icon,
        ToolIcon::Builtin("move".into()),
        "built-in tools keep their built-in icon ids"
    );
    let warnings: Vec<&str> = snapshot
        .console_entries
        .iter()
        .map(|entry| entry.message.as_str())
        .collect();
    assert!(
        warnings
            .iter()
            .any(|message| message.contains("'move'") && message.contains("built-in tool")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|message| message.contains("assets/icons/erase.png")),
        "{warnings:?}"
    );

    state.activate_tool("acme.paint").unwrap();
    assert_eq!(state.snapshot().active_tool.as_str(), "acme.paint");
    assert_eq!(state.snapshot().active_tool.builtin(), None);
    assert!(state.activate_tool("acme.unknown").is_err());
    assert_eq!(state.snapshot().active_tool.as_str(), "acme.paint");

    state.replace_declared_tools(Vec::new());
    assert_eq!(
        state.snapshot().active_tool,
        ToolId::from(BuiltinTool::Select),
        "a reload that drops the active tool falls back to Select"
    );
    state.undo();
    state.redo();
    assert_eq!(
        state.snapshot().active_tool,
        ToolId::from(BuiltinTool::Select),
        "history never reactivates a tool the set no longer has"
    );
}

#[test]
fn universal_and_rect_are_builtin_tools_and_cannot_be_redeclared() {
    use crate::state::{BuiltinTool, EditorState, ToolEntry};

    let mut state = EditorState::default();
    state.replace_declared_tools(vec![
        ToolEntry::declared("universal", "Fake Universal", "assets/icons/u.png", 1),
        ToolEntry::declared("rect", "Fake Rect", "assets/icons/r.png", 2),
    ]);
    assert_eq!(BuiltinTool::ALL.len(), 6);
    assert_eq!(BuiltinTool::from_id("universal"), Some(BuiltinTool::Universal));
    assert_eq!(BuiltinTool::from_id("rect"), Some(BuiltinTool::Rect));
    state.activate_tool("universal").unwrap();
    assert_eq!(state.snapshot().active_tool.as_str(), "universal");
    assert_eq!(state.snapshot().active_tool.builtin(), Some(BuiltinTool::Universal));
    state.activate_tool("rect").unwrap();
    assert_eq!(state.snapshot().active_tool.as_str(), "rect");
    assert_eq!(state.snapshot().active_tool.builtin(), Some(BuiltinTool::Rect));
    let snapshot = state.snapshot();
    let warnings: Vec<&str> = snapshot
        .console_entries
        .iter()
        .map(|entry| entry.message.as_str())
        .collect();
    assert!(
        warnings
            .iter()
            .any(|msg| msg.contains("'universal'") && msg.contains("built-in tool")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|msg| msg.contains("'rect'") && msg.contains("built-in tool")),
        "{warnings:?}"
    );
}
