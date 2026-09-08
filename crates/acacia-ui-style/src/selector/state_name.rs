use crate::custom_state::{custom_state_name, intern_custom_state};
use acacia_ui_api::UiStateId;
use serde::{Deserialize, Deserializer, Serializer};

pub(super) fn serialize<S: Serializer>(
    state: &UiStateId,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let name = custom_state_name(*state)
        .ok_or_else(|| serde::ser::Error::custom("unknown custom state"))?;
    serializer.serialize_str(&name)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<UiStateId, D::Error> {
    let name = String::deserialize(deserializer)?;
    if name.is_empty() {
        return Err(serde::de::Error::custom("empty custom state"));
    }
    Ok(intern_custom_state(&name))
}
