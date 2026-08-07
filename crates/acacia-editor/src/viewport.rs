pub const RGBA8_BYTES_PER_PIXEL: u32 = 4;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewportTextureId(u64);

impl ViewportTextureId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportSurfaceKind {
    /// Authoring world rendered through the editor camera.
    EditorWorld,
    /// Runtime world rendered through the authored game-view camera stack.
    RuntimeGameView,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportPixelFormat {
    Rgba8,
}

impl ViewportPixelFormat {
    pub const fn bytes_per_pixel(self) -> u32 {
        match self {
            Self::Rgba8 => RGBA8_BYTES_PER_PIXEL,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportRowStride {
    /// Backend-padded readback rows are depadded before the frontend receives
    /// tightly packed presentation pixels.
    PaddedReadbackDepaddedToTight,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewportReadiness {
    pub readback_pending: bool,
    /// Number of readbacks the producer has accepted as completed frames. A
    /// pending readback does not increment this counter.
    pub completed_readbacks: u64,
}

impl ViewportReadiness {
    pub const fn has_completed_readback(self) -> bool {
        self.completed_readbacks > 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportFrameRetention {
    /// Keep presenting the last accepted frame if the device is lost or the
    /// device is unavailable.
    LastCompletedOnDeviceLossOrUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportOverlayPlane {
    /// Composite an independently produced overlay above the color image.
    Separate,
    /// Present the color image without an overlay plane.
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewportPayloadRoute {
    /// Present the tightly packed frame completed by the CPU readback path.
    CpuReadbackFrame,
    /// Reserved shared-texture route; the payload is the engine texture-store
    /// identity and carries no backend object.
    TextureId(ViewportTextureId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportPresentationSurface {
    pub kind: ViewportSurfaceKind,
    /// Raw identity of the source entry in the engine texture store.
    pub source_texture_id: ViewportTextureId,
    /// Color-plane width in device pixels.
    pub width: u32,
    /// Color-plane height in device pixels.
    pub height: u32,
    pub scale_factor: f64,
    pub pixel_format: ViewportPixelFormat,
    pub row_stride: ViewportRowStride,
    pub readiness: ViewportReadiness,
    pub frame_retention: ViewportFrameRetention,
    pub overlay_plane: ViewportOverlayPlane,
    pub payload_route: ViewportPayloadRoute,
}

impl ViewportPresentationSurface {
    pub const fn cpu_readback(
        kind: ViewportSurfaceKind,
        source_texture_id: ViewportTextureId,
        width: u32,
        height: u32,
        scale_factor: f64,
        readiness: ViewportReadiness,
        overlay_plane: ViewportOverlayPlane,
    ) -> Self {
        Self {
            kind,
            source_texture_id,
            width,
            height,
            scale_factor,
            pixel_format: ViewportPixelFormat::Rgba8,
            row_stride: ViewportRowStride::PaddedReadbackDepaddedToTight,
            readiness,
            frame_retention: ViewportFrameRetention::LastCompletedOnDeviceLossOrUnavailable,
            overlay_plane,
            payload_route: ViewportPayloadRoute::CpuReadbackFrame,
        }
    }

    pub const fn tight_bytes_per_row(self) -> u64 {
        self.width as u64 * self.pixel_format.bytes_per_pixel() as u64
    }
}

#[cfg(test)]
mod tests {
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
}
