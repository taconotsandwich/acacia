use serde_json::Value;

mod sealed {
    pub trait Sealed {}
}

/// Only engine-owned conversions participate in discovery. In particular, an
/// authored Serialize implementation cannot execute before the case starts.
#[doc(hidden)]
pub trait MetadataValue: sealed::Sealed {
    fn into_metadata(self) -> Value;
}

#[doc(hidden)]
pub fn parameter(value: impl MetadataValue) -> Value {
    value.into_metadata()
}

macro_rules! primitives {
    ($($ty:ty),* $(,)?) => {$(
        impl sealed::Sealed for $ty {}
        impl MetadataValue for $ty {
            fn into_metadata(self) -> Value { Value::from(self) }
        }
    )*};
}

primitives!(
    bool, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64, String, &str
);

impl<T: MetadataValue> sealed::Sealed for Option<T> {}
impl<T: MetadataValue> MetadataValue for Option<T> {
    fn into_metadata(self) -> Value {
        self.map_or(Value::Null, MetadataValue::into_metadata)
    }
}

impl<T: MetadataValue, const N: usize> sealed::Sealed for [T; N] {}
impl<T: MetadataValue, const N: usize> MetadataValue for [T; N] {
    fn into_metadata(self) -> Value {
        Value::Array(self.into_iter().map(MetadataValue::into_metadata).collect())
    }
}
