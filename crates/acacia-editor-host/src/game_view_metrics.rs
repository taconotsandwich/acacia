use acacia_editor::{play::PlayViewport, presentation::GameViewSize};

const MAX_VIEWPORT_DEVICE_SIZE: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportSurfaceMetrics {
    pub device_width: u32,
    pub device_height: u32,
}

impl ViewportSurfaceMetrics {
    pub fn from_logical(
        logical_width: f32,
        logical_height: f32,
        scale_factor: f32,
    ) -> Option<Self> {
        if logical_width < 1.0 || logical_height < 1.0 {
            return None;
        }
        let scale = scale_factor.max(1.0e-3);
        Some(Self {
            device_width: ((logical_width * scale).round() as i64)
                .clamp(1, MAX_VIEWPORT_DEVICE_SIZE as i64) as u32,
            device_height: ((logical_height * scale).round() as i64)
                .clamp(1, MAX_VIEWPORT_DEVICE_SIZE as i64) as u32,
        })
    }

    pub fn size(self) -> (u32, u32) {
        (self.device_width, self.device_height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderBufferMetrics {
    pub surface: ViewportSurfaceMetrics,
    pub scale_factor: f64,
}

impl RenderBufferMetrics {
    pub fn from_logical(width: f32, height: f32, scale: f32) -> Option<Self> {
        ViewportSurfaceMetrics::from_logical(width, height, scale)
            .map(|surface| Self::from_surface(surface, f64::from(scale)))
    }

    pub fn new(device_width: u32, device_height: u32, scale_factor: f64) -> Self {
        Self {
            surface: ViewportSurfaceMetrics {
                device_width: device_width.clamp(1, MAX_VIEWPORT_DEVICE_SIZE),
                device_height: device_height.clamp(1, MAX_VIEWPORT_DEVICE_SIZE),
            },
            scale_factor,
        }
    }

    fn from_surface(surface: ViewportSurfaceMetrics, scale_factor: f64) -> Self {
        Self {
            surface,
            scale_factor,
        }
    }

    pub fn size(self) -> (u32, u32) {
        self.surface.size()
    }

    /// The play viewport this buffer gives the game: its size in pixels and
    /// the display scale it is drawn at. Focus stays as `current` has it.
    pub fn play_viewport(self, current: PlayViewport) -> PlayViewport {
        let (width, height) = self.size();
        PlayViewport {
            width,
            height,
            scale_factor: self.scale_factor,
            ..current
        }
    }
}

/// Select a measured native surface before applying the Game View's size, so
/// floating windows retain their own display scale through fallback.
pub fn game_view_surface_metrics(
    visible: Option<RenderBufferMetrics>,
    fallback: Option<RenderBufferMetrics>,
    size: GameViewSize,
) -> Option<RenderBufferMetrics> {
    let measured = visible.or(fallback);
    game_view_render_metrics(
        measured.map(|metrics| metrics.surface),
        size,
        measured.map_or(1.0, |metrics| metrics.scale_factor as f32),
    )
}

/// Map a pointer position in panel-logical pixels to render-buffer pixel
/// coordinates. The viewport panels draw the buffer with `image-fit: contain`,
/// so the buffer is scaled uniformly to fill the panel (in device pixels) and
/// centered; inverting that also undoes the HiDPI logical-to-device scale that
/// `ViewportSurfaceMetrics::from_logical` applies to the buffer. For the world
/// viewport the buffer tracks the panel size, so this reduces to multiplying
/// by the window scale factor; for the player's size it also removes the
/// letterbox offsets.
pub fn panel_point_to_buffer_px(
    panel_logical_width: f32,
    panel_logical_height: f32,
    scale_factor: f32,
    buffer_width: u32,
    buffer_height: u32,
    x: f32,
    y: f32,
) -> (f32, f32) {
    let buffer_w = buffer_width.max(1) as f32;
    let buffer_h = buffer_height.max(1) as f32;
    let scale = scale_factor.max(1.0e-3);
    let panel_w = (panel_logical_width * scale).max(1.0);
    let panel_h = (panel_logical_height * scale).max(1.0);
    let fit = (panel_w / buffer_w).min(panel_h / buffer_h);
    let offset_x = (panel_w - buffer_w * fit) / 2.0;
    let offset_y = (panel_h - buffer_h * fit) / 2.0;
    ((x * scale - offset_x) / fit, (y * scale - offset_y) / fit)
}

fn target_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    size: GameViewSize,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    visible_surface.map(|surface| {
        let (width, height) = size.resolve(surface.size(), display_scale);
        RenderBufferMetrics::new(width, height, f64::from(display_scale))
    })
}

pub fn game_view_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    size: GameViewSize,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    target_render_metrics(visible_surface, size, display_scale)
}

pub fn game_view_render_metrics_with_fallback(
    visible_surface: Option<ViewportSurfaceMetrics>,
    fallback_surface: Option<ViewportSurfaceMetrics>,
    size: GameViewSize,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    game_view_render_metrics(visible_surface.or(fallback_surface), size, display_scale)
}

pub fn viewport_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    target_render_metrics(visible_surface, GameViewSize::Free, display_scale)
}

#[cfg(test)]
mod size_tests {
    use super::*;
    use acacia_editor::presentation::GameViewSettings;

    #[test]
    fn every_game_view_preset_resolves_against_landscape_portrait_and_small_panels() {
        let sizes = GameViewSettings::sizes((640, 360));
        for (panel, expected) in [
            (
                (800, 600),
                [
                    (800, 450),
                    (800, 500),
                    (800, 600),
                    (750, 600),
                    (800, 342),
                    (337, 600),
                ],
            ),
            (
                (300, 800),
                [
                    (300, 168),
                    (300, 187),
                    (300, 225),
                    (300, 240),
                    (300, 128),
                    (300, 533),
                ],
            ),
            ((1, 1), [(1, 1); 6]),
        ] {
            let surface = Some(ViewportSurfaceMetrics {
                device_width: panel.0,
                device_height: panel.1,
            });
            assert_eq!(
                game_view_render_metrics(surface, sizes[0], 1.0)
                    .unwrap()
                    .size(),
                panel
            );
            assert_eq!(
                game_view_render_metrics(surface, sizes[1], 1.0)
                    .unwrap()
                    .size(),
                (640, 360)
            );
            for (index, size) in expected.into_iter().enumerate() {
                assert_eq!(
                    game_view_render_metrics(surface, sizes[index + 2], 1.0)
                        .unwrap()
                        .size(),
                    size
                );
            }
            for (index, size) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    game_view_render_metrics(surface, sizes[index + 8], 2.0)
                        .unwrap()
                        .size(),
                    size
                );
            }
        }
        for size in sizes {
            assert!(game_view_render_metrics(None, size, 1.0).is_none());
        }
    }
}
