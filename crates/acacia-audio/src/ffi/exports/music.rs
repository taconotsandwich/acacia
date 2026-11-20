macro_rules! with_music_exports {
    ($($exports:tt)*) => {
        use acacia_audio_event::ffi::exports::music::{
            acacia_audio_music_get_trigger_error, acacia_audio_music_get_trigger_status,
            acacia_audio_music_post_trigger,
        };
        delivery::with_delivery_exports! {
            acacia_audio_music_post_trigger,
            acacia_audio_music_get_trigger_status,
            acacia_audio_music_get_trigger_error,
            $($exports)*
        }
    };
}
pub(super) use with_music_exports;
