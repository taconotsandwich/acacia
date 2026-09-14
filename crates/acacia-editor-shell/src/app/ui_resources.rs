use acacia_editor_host::thumbnails::ThumbnailCache;

use super::floating_windows::FloatingWindows;
use super::toast::ToastQueue;
#[cfg(feature = "editor-package-acacia-graph")]
use acacia_editor_host::graph_surface::GraphSurfaceState;

pub(super) struct UiResources {
    thumbnails: ThumbnailCache<slint::Image>,
    floating_windows: FloatingWindows,
    #[cfg(feature = "editor-package-acacia-graph")]
    graph_surface: GraphSurfaceState,
    toasts: ToastQueue,
}

impl UiResources {
    pub(super) fn new() -> Self {
        Self {
            thumbnails: crate::thumbnails::create_thumbnail_cache(),
            floating_windows: FloatingWindows::new(),
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_surface: GraphSurfaceState::new(),
            toasts: ToastQueue::new(),
        }
    }

    pub(super) fn thumbnails(&self) -> &ThumbnailCache<slint::Image> {
        &self.thumbnails
    }

    pub(super) fn floating_windows(&self) -> &FloatingWindows {
        &self.floating_windows
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub(super) fn graph_surface(&self) -> &GraphSurfaceState {
        &self.graph_surface
    }

    pub(super) fn toasts(&self) -> &ToastQueue {
        &self.toasts
    }
}
