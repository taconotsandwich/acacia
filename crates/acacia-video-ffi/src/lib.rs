mod video_abi;
mod video_control;

pub use video_control::{
    acacia_video_clear_source, acacia_video_pause, acacia_video_play, acacia_video_read_snapshot, acacia_video_seek,
    acacia_video_set_alignment, acacia_video_set_audio_bus, acacia_video_set_audio_enabled,
    acacia_video_set_audio_priority, acacia_video_set_error_poster, acacia_video_set_fit, acacia_video_set_looping,
    acacia_video_set_muted, acacia_video_set_poster, acacia_video_set_poster_when_stopped, acacia_video_set_source,
    acacia_video_set_speed, acacia_video_set_volume, acacia_video_snapshot_message, acacia_video_stop,
    acacia_video_surface_token,
};

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&["acacia.video.videoclip"]);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-video-ffi",
    exports: [
        acacia_video_clear_source,
        acacia_video_pause,
        acacia_video_play,
        acacia_video_read_snapshot,
        acacia_video_seek,
        acacia_video_set_alignment,
        acacia_video_set_audio_bus,
        acacia_video_set_audio_enabled,
        acacia_video_set_audio_priority,
        acacia_video_set_error_poster,
        acacia_video_set_fit,
        acacia_video_set_looping,
        acacia_video_set_muted,
        acacia_video_set_poster,
        acacia_video_set_poster_when_stopped,
        acacia_video_set_source,
        acacia_video_set_speed,
        acacia_video_set_volume,
        acacia_video_snapshot_message,
        acacia_video_stop,
        acacia_video_surface_token,
    ],
}

pub mod ffi_types {
    include!("ffi_types_video.rs");
}

#[cfg(test)]
#[path = "tests/video_events/mod.rs"]
mod video_event_tests;
