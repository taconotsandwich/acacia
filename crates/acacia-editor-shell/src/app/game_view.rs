use crate::{GameViewContract, MainWindow};
use slint::ComponentHandle;

use super::action_surface::ActionSurface;
use super::model_helpers::string_model;
use super::MAX_VIEWPORT_DEVICE_SIZE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ViewportSurfaceMetrics {
    pub(super) device_width: u32,
    pub(super) device_height: u32,
}

impl ViewportSurfaceMetrics {
    pub(super) fn from_logical(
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

    pub(super) fn size(self) -> (u32, u32) {
        (self.device_width, self.device_height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RenderBufferMetrics {
    pub(super) surface: ViewportSurfaceMetrics,
    pub(super) scale_factor: f64,
}

impl RenderBufferMetrics {
    pub(super) fn new(device_width: u32, device_height: u32, scale_factor: f64) -> Self {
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

    pub(super) fn size(self) -> (u32, u32) {
        self.surface.size()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GameViewProfile {
    label: &'static str,
    pub(super) target: PreviewTargetProfile,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PreviewTargetProfile {
    Free,
    FixedResolution { width: u32, height: u32 },
    FixedAspect { aspect: f32 },
}

impl PreviewTargetProfile {
    pub(super) fn aspect(self) -> f32 {
        match self {
            PreviewTargetProfile::Free => 0.0,
            PreviewTargetProfile::FixedResolution { width, height } => width as f32 / height as f32,
            PreviewTargetProfile::FixedAspect { aspect } => aspect,
        }
    }
}

const GAME_VIEW_PROFILES: &[GameViewProfile] = &[
    GameViewProfile {
        label: "Free",
        target: PreviewTargetProfile::Free,
    },
    GameViewProfile {
        label: "16:9",
        target: PreviewTargetProfile::FixedAspect { aspect: 16.0 / 9.0 },
    },
    GameViewProfile {
        label: "4:3",
        target: PreviewTargetProfile::FixedAspect { aspect: 4.0 / 3.0 },
    },
    GameViewProfile {
        label: "960 x 448",
        target: PreviewTargetProfile::FixedResolution {
            width: 960,
            height: 448,
        },
    },
    GameViewProfile {
        label: "Android Portrait",
        target: PreviewTargetProfile::FixedAspect { aspect: 9.0 / 20.0 },
    },
    GameViewProfile {
        label: "Android Landscape",
        target: PreviewTargetProfile::FixedAspect { aspect: 20.0 / 9.0 },
    },
    GameViewProfile {
        label: "iOS Portrait",
        target: PreviewTargetProfile::FixedAspect { aspect: 9.0 / 19.5 },
    },
    GameViewProfile {
        label: "iOS Landscape",
        target: PreviewTargetProfile::FixedAspect { aspect: 19.5 / 9.0 },
    },
];

pub(super) fn game_view_profile_labels() -> Vec<String> {
    GAME_VIEW_PROFILES
        .iter()
        .map(|profile| profile.label.to_string())
        .collect()
}

pub(super) fn game_view_profile(index: i32) -> Option<GameViewProfile> {
    usize::try_from(index)
        .ok()
        .and_then(|i| GAME_VIEW_PROFILES.get(i).copied())
}

pub(super) fn seed_game_view_profiles(game_view: &GameViewContract) {
    let index = if game_view_profile(game_view.get_game_view_profile_index()).is_some() {
        game_view.get_game_view_profile_index()
    } else {
        0
    };
    let profile = game_view_profile(index).expect("startup Game View profile must exist");
    game_view.set_game_view_profiles(string_model(game_view_profile_labels()));
    game_view.set_game_view_profile_index(index);
    game_view.set_game_view_profile_aspect(profile.target.aspect());
}

pub(super) fn set_game_view_profile(game_view: &GameViewContract, index: i32) {
    let Some(profile) = game_view_profile(index) else {
        return;
    };
    game_view.set_game_view_profile_index(index);
    game_view.set_game_view_profile_aspect(profile.target.aspect());
}

pub(super) fn wire_game_view_actions(surface: ActionSurface<'_>) {
    let window = surface.main_window();
    let game_view = surface.global::<GameViewContract>();
    game_view.on_set_game_view_profile({
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let game_view = window.global::<GameViewContract>();
            set_game_view_profile(&game_view, index);
        }
    });
}

/// Map a pointer position in panel-logical pixels to render-buffer pixel
/// coordinates. The viewport panels draw the buffer with `image-fit: contain`,
/// so the buffer is scaled uniformly to fill the panel (in device pixels) and
/// centered; inverting that also undoes the HiDPI logical-to-device scale that
/// `ViewportSurfaceMetrics::from_logical` applies to the buffer. For the world
/// viewport the buffer tracks the panel size, so this reduces to multiplying
/// by the window scale factor; for Game View profiles it also removes the
/// letterbox offsets.
pub(super) fn panel_point_to_buffer_px(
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

/// Map a pointer position on the Game View panel to the play render buffer's
/// pixel space -- the coordinate system `set_viewport_size` reports to gameplay
/// as the screen size. Falls back to the raw position when the panel has no
/// usable size yet.
pub(super) fn game_view_point_to_buffer_px(window: &MainWindow, x: f32, y: f32) -> (f32, f32) {
    let game_view = window.global::<GameViewContract>();
    let scale = window.window().scale_factor();
    let panel_w = game_view.get_game_view_px_width();
    let panel_h = game_view.get_game_view_px_height();
    let surface = ViewportSurfaceMetrics::from_logical(panel_w, panel_h, scale);
    match game_view_render_metrics(surface, game_view.get_game_view_profile_index(), scale) {
        Some(buffer) => panel_point_to_buffer_px(
            panel_w,
            panel_h,
            scale,
            buffer.surface.device_width,
            buffer.surface.device_height,
            x,
            y,
        ),
        None => (x, y),
    }
}

fn target_profile_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    target: PreviewTargetProfile,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    match target {
        PreviewTargetProfile::Free => visible_surface
            .map(|surface| RenderBufferMetrics::from_surface(surface, f64::from(display_scale))),
        PreviewTargetProfile::FixedResolution { width, height } => {
            Some(RenderBufferMetrics::new(width, height, 1.0))
        }
        PreviewTargetProfile::FixedAspect { aspect } => {
            let surface = visible_surface?;
            let width = surface.device_width.max(1) as f32;
            let height = surface.device_height.max(1) as f32;
            let current_aspect = width / height;
            let (device_width, device_height) = if current_aspect > aspect {
                (
                    (height * aspect).round().max(1.0) as u32,
                    surface.device_height,
                )
            } else {
                (
                    surface.device_width,
                    (width / aspect).round().max(1.0) as u32,
                )
            };
            Some(RenderBufferMetrics::from_surface(
                ViewportSurfaceMetrics {
                    device_width: device_width.clamp(1, MAX_VIEWPORT_DEVICE_SIZE),
                    device_height: device_height.clamp(1, MAX_VIEWPORT_DEVICE_SIZE),
                },
                f64::from(display_scale),
            ))
        }
    }
}

pub(super) fn game_view_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    profile_index: i32,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    let target = game_view_profile(profile_index)
        .map(|profile| profile.target)
        .unwrap_or(PreviewTargetProfile::Free);
    target_profile_render_metrics(visible_surface, target, display_scale)
}

pub(super) fn game_view_render_metrics_with_fallback(
    visible_surface: Option<ViewportSurfaceMetrics>,
    fallback_surface: Option<ViewportSurfaceMetrics>,
    profile_index: i32,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    game_view_render_metrics(
        visible_surface.or(fallback_surface),
        profile_index,
        display_scale,
    )
}

pub(super) fn viewport_render_metrics(
    visible_surface: Option<ViewportSurfaceMetrics>,
    display_scale: f32,
) -> Option<RenderBufferMetrics> {
    target_profile_render_metrics(visible_surface, PreviewTargetProfile::Free, display_scale)
}
