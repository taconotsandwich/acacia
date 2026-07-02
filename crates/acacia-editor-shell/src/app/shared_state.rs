use std::cell::RefCell;
use std::rc::Rc;

use crate::thumbnails::ThumbnailCache;

use super::app_state::ReflectHandles;

thread_local! {
    /// Shell-side thumbnail cache for the asset browser. Lives on the UI thread
    /// and is consulted by the panel sink layer while building the asset grid.
    pub(super) static THUMBS: ThumbnailCache = ThumbnailCache::default();
}

thread_local! {
    /// Handles the inspector->viewport reflect loop reaches at the `run_command`
    /// seam: after an edit produces an `EditorRefreshHint::World`, the edited
    /// world is re-serialized and reloaded into the live renderer so the viewport
    /// reflects the change.
    pub(super) static REFLECT: RefCell<Option<ReflectHandles>> = RefCell::new(None);
}

pub(super) fn request_viewport_frames(requests: &Rc<RefCell<u8>>, frames: u8) {
    let mut pending = requests.borrow_mut();
    *pending = (*pending).max(frames);
}

pub(super) fn editor_surface_should_render(
    drive_continuously: bool,
    visible: bool,
    requested_frames: u8,
    size_changed: bool,
    live_frame_available: bool,
) -> bool {
    drive_continuously
        || (visible && (requested_frames > 0 || size_changed || live_frame_available))
}

pub(super) fn editor_surface_can_poll_pending_readback(
    drive_continuously: bool,
    live_frame_available: bool,
) -> bool {
    !drive_continuously && !live_frame_available
}
