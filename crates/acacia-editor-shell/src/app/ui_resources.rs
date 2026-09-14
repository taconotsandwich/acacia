use acacia_editor_host::thumbnails::ThumbnailCache;

use super::floating_windows::FloatingWindows;
use super::toast::ToastQueue;

pub(super) struct UiResources {
    thumbnails: ThumbnailCache<slint::Image>,
    floating_windows: FloatingWindows,
    toasts: ToastQueue,
}

impl UiResources {
    pub(super) fn new() -> Self {
        Self {
            thumbnails: crate::thumbnails::create_thumbnail_cache(),
            floating_windows: FloatingWindows::new(),
            toasts: ToastQueue::new(),
        }
    }

    pub(super) fn thumbnails(&self) -> &ThumbnailCache<slint::Image> {
        &self.thumbnails
    }

    pub(super) fn floating_windows(&self) -> &FloatingWindows {
        &self.floating_windows
    }

    pub(super) fn toasts(&self) -> &ToastQueue {
        &self.toasts
    }
}
