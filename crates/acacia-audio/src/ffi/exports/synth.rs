macro_rules! with_synth_exports {
    ($($exports:tt)*) => {
        midi::with_midi_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_synth_exports;
