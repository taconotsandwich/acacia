//! Scene timeline audio in the editor: what a clip on an `Audio` track carries,
//! and what it sounds like under a scrubbing playhead.
//!
//! The timeline runs in C#, where `AudioTrackBinder` owns the voices of a playing
//! timeline. No Rust path plays one, so the scrub is all there is to hear here: it
//! has a place in a clip and nothing to pause, loop or stop.

mod scrub;
mod track;

#[cfg(any(test, feature = "benchmarks"))]
#[doc(hidden)]
#[path = "../workloads/grain.rs"]
pub mod grain_workload;

use std::sync::{Arc, Once};

use acacia_script_rs::script::{editor::on_code_loaded, editor::on_code_unloading};

pub use scrub::{ScrubStatus, scrub_status};

static REGISTERED: Once = Once::new();

/// Track descriptors belong to the process, which can run many sessions.
#[on_code_loaded]
fn loaded() {
    REGISTERED.call_once(|| {
        acacia_timeline_editor::project::register_timeline_track(Arc::new(track::AudioTrack))
            .expect("Nothing else describes the Audio track");
    });
    scrub::attach();
}

#[on_code_unloading]
fn unloading() {
    scrub::detach();
}

#[cfg(test)]
#[path = "../tests/timeline.rs"]
mod tests;
