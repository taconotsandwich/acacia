macro_rules! with_sync_exports {
    ($($exports:tt)*) => {
        container::with_container_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_sync_exports;
