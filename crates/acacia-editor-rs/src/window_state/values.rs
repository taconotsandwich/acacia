use super::WindowStateValue;

impl WindowStateValue for acacia_core::AssetId {
    fn state_schema() -> String {
        "AssetId".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        Ok(self.to_string().into_bytes())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        std::str::from_utf8(bytes)
            .map_err(|error| error.to_string())?
            .parse()
            .map_err(|error: acacia_core::AssetIdParseError| error.to_string())
    }
}
impl<T: acacia_core::Asset> WindowStateValue for acacia_core::AssetRef<T> {
    fn state_schema() -> String {
        format!("AssetRef<{}>", T::TYPE_NAME)
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        Ok(self.to_bytes().to_vec())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self::from_bytes(
            bytes
                .try_into()
                .map_err(|_| "Invalid asset reference state size")?,
        ))
    }
}
impl WindowStateValue for std::time::Duration {
    fn state_schema() -> String {
        "Duration".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        (self.as_secs(), self.subsec_nanos()).encode_state()
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let (seconds, nanos) = <(u64, u32)>::decode_state(bytes)?;
        if nanos >= 1_000_000_000 {
            return Err("Invalid duration state value".into());
        }
        Ok(Self::new(seconds, nanos))
    }
}
macro_rules! vector {
    ($($ty:ident => $count:literal),*) => { $(impl WindowStateValue for glam::$ty {
        fn state_schema() -> String { stringify!($ty).into() }
        fn encode_state(&self) -> Result<Vec<u8>, String> { self.to_array().encode_state() }
        fn decode_state(bytes: &[u8]) -> Result<Self, String> { Ok(Self::from_array(<[f32; $count]>::decode_state(bytes)?)) }
    })* };
}
vector!(Vec2 => 2, Vec3 => 3, Vec3A => 3, Vec4 => 4, Quat => 4);
macro_rules! matrix {
    ($($ty:ident => $count:literal),*) => { $(impl WindowStateValue for glam::$ty {
        fn state_schema() -> String { stringify!($ty).into() }
        fn encode_state(&self) -> Result<Vec<u8>, String> { self.to_cols_array().encode_state() }
        fn decode_state(bytes: &[u8]) -> Result<Self, String> { Ok(Self::from_cols_array(&<[f32; $count]>::decode_state(bytes)?)) }
    })* };
}
matrix!(Mat2 => 4, Mat3 => 9, Mat4 => 16);
