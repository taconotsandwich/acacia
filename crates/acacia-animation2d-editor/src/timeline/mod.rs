//! Scene timeline 2D skeletal track descriptors in the editor:
//! `Animator2DTrack`, `Animator2DSkin`, `Animator2DSlot`, and
//! `AnimationOverride2D`.

mod tracks;

use std::sync::{Arc, Once};

use acacia_editor_rs::on_code_loaded;

static REGISTERED: Once = Once::new();

#[on_code_loaded]
fn loaded() {
    register_tracks();
}

pub(crate) fn register_tracks() {
    REGISTERED.call_once(|| {
        acacia_timeline_editor::project::register_timeline_track(Arc::new(tracks::Animator2DTrackDescriptor))
            .expect("Nothing else describes the Animator2DTrack track");
        acacia_timeline_editor::project::register_timeline_track(Arc::new(tracks::Animator2DSkinDescriptor))
            .expect("Nothing else describes the Animator2DSkin track");
        acacia_timeline_editor::project::register_timeline_track(Arc::new(tracks::Animator2DSlotDescriptor))
            .expect("Nothing else describes the Animator2DSlot track");
        acacia_timeline_editor::project::register_timeline_track(Arc::new(tracks::AnimationOverride2DDescriptor))
            .expect("Nothing else describes the AnimationOverride2D track");
    });
}

#[cfg(test)]
#[path = "../tests/timeline.rs"]
mod tests;
