macro_rules! with_mix_exports {
    ($($exports:tt)*) => {
        use crate::events::exports::mix::acacia_audio_mix_set_bus_hdr;
        reflect::with_reflect_exports! {
            acacia_audio_mix_set_bus_hdr,
            $($exports)*
        }
    };
}
pub(super) use with_mix_exports;
