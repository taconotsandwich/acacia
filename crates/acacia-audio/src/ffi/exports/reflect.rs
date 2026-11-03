macro_rules! with_reflect_exports {
    ($($exports:tt)*) => {
        music::with_music_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_reflect_exports;
