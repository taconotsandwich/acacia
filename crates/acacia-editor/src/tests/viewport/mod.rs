use super::*;

const TEXTURE_ID: ViewportTextureId = ViewportTextureId::new(0x0000_0007_0000_002a);

fn cpu_surface(
    kind: ViewportSurfaceKind,
    readiness: ViewportReadiness,
    overlay_plane: ViewportOverlayPlane,
) -> ViewportPresentationSurface {
    ViewportPresentationSurface::cpu_readback(
        kind,
        TEXTURE_ID,
        321,
        180,
        2.0,
        readiness,
        overlay_plane,
    )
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
    assert_eq!(surface.source_texture_id.get(), 0x0000_0007_0000_002a);
    assert_eq!(surface.width, 321);
    assert_eq!(surface.height, 180);
    assert_eq!(surface.scale_factor, 2.0);
    assert_eq!(surface.pixel_format, ViewportPixelFormat::Rgba8);
    assert_eq!(surface.tight_bytes_per_row(), 321 * 4);
    assert_eq!(
        surface.row_stride,
        ViewportRowStride::PaddedReadbackDepaddedToTight
    );
    assert_eq!(
        surface.payload_route,
        ViewportPayloadRoute::CpuReadbackFrame
    );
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
    assert_eq!(texture_id.get(), 0x0000_0007_0000_002a);
}
