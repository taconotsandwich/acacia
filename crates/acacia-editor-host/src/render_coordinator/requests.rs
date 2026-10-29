use crate::viewport_contract::ViewportDebugStats;

pub fn request_frames(pending: &mut u8, frames: u8) {
    *pending = (*pending).max(frames);
}

pub fn consume_frame_request(pending: &mut u8, drive_continuously: bool) {
    if !drive_continuously && *pending > 0 {
        *pending -= 1;
    }
}

pub fn editor_surface_should_render(
    drive_continuously: bool,
    visible: bool,
    requested_frames: u8,
    size_changed: bool,
    live_frame_available: bool,
) -> bool {
    drive_continuously
        || (visible && (requested_frames > 0 || size_changed || live_frame_available))
}

pub fn viewport_needs_startup_render(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 {
        return true;
    }
    if stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    // Only content the view draws can still be waiting on its atlas. Sprites
    // the view does not collect (no active 2D camera, or all out of view) gain
    // nothing from another frame, and without this the surface would render
    // every tick for as long as it stays open.
    let sprites_waiting = stats.asset_preload_sprites > 0 && stats.collected_sprites > 0;
    let tiles_waiting = stats.asset_preload_tilesets > 0 && stats.tilemaps > 0;
    (sprites_waiting || tiles_waiting)
        && stats.prepared_viewable_atlases == 0
        && stats.prepared_tile_viewable_atlases == 0
}

pub const VIEWPORT_SINGLE_FRAME_REQUEST: u8 = 1;
pub const VIEWPORT_SETTLE_FRAME_REQUESTS: u8 = 8;
