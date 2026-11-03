macro_rules! with_output_exports {
    ($($exports:tt)*) => {
        synth::with_synth_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_output_exports;
