use super::super::floating_windows::FloatingWindows;
use super::super::surface_sync::sync_hints_surfaces;
use crate::MainWindow;
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor_host::model_thumbnails::ModelThumbnails;
use acacia_editor_host::thumbnails::ThumbnailCache;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn drive_thumbnail_surface(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    service: &mut ModelThumbnails,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) {
    let update = service.poll(&session.borrow());
    if let Some(live) = update.live_keys {
        thumbnails.retain_renders(&live);
    }
    if let Some(frame) = update.completed {
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &frame.pixels,
            frame.width,
            frame.height,
        );
        thumbnails.insert_render(
            &frame.asset_id,
            &frame.import_action_sha256,
            Image::from_rgba8(buffer),
        );
        sync_hints_surfaces(
            window,
            &session.borrow().snapshot(),
            &[EditorRefreshHint::Assets],
            floating_windows,
            thumbnails,
        );
    }
}
