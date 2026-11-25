use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    value.to_bits().serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    u64::deserialize(deserializer).map(f64::from_bits)
}

pub mod release {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Option<(u64, f64)>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .map(|(age, level)| (age, level.to_bits()))
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<(u64, f64)>, D::Error> {
        Option::<(u64, u64)>::deserialize(deserializer)
            .map(|value| value.map(|(age, bits)| (age, f64::from_bits(bits))))
    }
}
