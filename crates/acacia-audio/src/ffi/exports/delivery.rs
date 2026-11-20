macro_rules! with_delivery_exports {
    ($($exports:tt)*) => {
        use acacia_audio_event::ffi::exports::delivery::acacia_audio_delivery_set_language;
        output::with_output_exports! {
            acacia_audio_delivery_set_language,
            $($exports)*
        }
    };
}
pub(super) use with_delivery_exports;
