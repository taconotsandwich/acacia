macro_rules! with_delivery_exports {
    ($($exports:tt)*) => {
        output::with_output_exports! {
            $($exports)*
        }
    };
}
pub(super) use with_delivery_exports;
