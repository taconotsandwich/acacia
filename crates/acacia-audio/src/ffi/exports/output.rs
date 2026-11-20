macro_rules! with_output_exports {
    ($($exports:tt)*) => {
        use acacia_audio_event::ffi::exports::output::{
            acacia_audio_output_start_haptic, acacia_audio_output_stop_haptic,
            acacia_audio_output_clear_objects, acacia_audio_output_close_secondary,
            acacia_audio_output_object_counts, acacia_audio_output_open_secondary,
            acacia_audio_output_set_objects,
            acacia_audio_output_set_secondary_volume,
            acacia_audio_output_soundfield_decoding_matrix,
            acacia_audio_output_soundfield_encoding_matrix,
        };
        midi::with_midi_exports! {
            acacia_audio_output_start_haptic,
            acacia_audio_output_stop_haptic,
            acacia_audio_output_clear_objects,
            acacia_audio_output_close_secondary,
            acacia_audio_output_object_counts,
            acacia_audio_output_open_secondary,
            acacia_audio_output_set_objects,
            acacia_audio_output_set_secondary_volume,
            acacia_audio_output_soundfield_decoding_matrix,
            acacia_audio_output_soundfield_encoding_matrix,
            $($exports)*
        }
    };
}
pub(super) use with_output_exports;
