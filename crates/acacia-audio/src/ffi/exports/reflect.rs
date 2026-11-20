macro_rules! with_reflect_exports {
    ($($exports:tt)*) => {
        use acacia_audio_event::ffi::exports::reflect::acacia_audio_reflect_set_settings;
        music::with_music_exports! {
            acacia_audio_reflect_set_settings,
            $($exports)*
        }
    };
}
pub(super) use with_reflect_exports;
