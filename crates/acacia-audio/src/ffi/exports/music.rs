macro_rules! with_music_exports {
    ($($exports:tt)*) => {
        delivery::with_delivery_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_music_exports;
