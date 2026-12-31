macro_rules! with_delivery_exports {
    ($($exports:tt)*) => {
        use crate::events::exports::delivery::{
            acacia_audio_delivery_get_language, acacia_audio_delivery_set_language,
        };
        output::with_output_exports! {
            acacia_audio_delivery_get_language,
            acacia_audio_delivery_set_language,
            $($exports)*
        }
    };
}
pub(super) use with_delivery_exports;
