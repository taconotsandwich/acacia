pub const RGBA8_BYTES_PER_PIXEL: u32 = 4;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewportTextureId(u64);

impl ViewportTextureId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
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
#[path = "tests/viewport/mod.rs"]
mod tests;
