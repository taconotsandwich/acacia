use acacia_core::Asset;
use serde::{Serialize, de::DeserializeOwned};

pub(crate) fn to_source<T: Asset + Serialize>(data: &T) -> Result<String, toml::ser::Error> {
    #[derive(Serialize)]
    struct Source<'a, T> {
        #[serde(rename = "type")]
        type_name: &'static str,
        #[serde(flatten)]
        data: &'a T,
    }
    toml::to_string(&Source {
        type_name: T::TYPE_NAME,
        data,
    })
}

pub(crate) fn from_source<T: Asset + DeserializeOwned>(source: &str) -> Result<T, String> {
    let mut value: toml::Value = toml::from_str(source).map_err(|error| error.to_string())?;
    let table = value
        .as_table_mut()
        .ok_or("lighting data source must be a table")?;
    let type_name = table
        .remove("type")
        .ok_or("lighting data source requires type")?;
    if type_name.as_str() != Some(T::TYPE_NAME) {
        return Err(format!(
            "lighting data source type must be {}",
            T::TYPE_NAME
        ));
    }
    value
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())
}

#[cfg(test)]
#[path = "tests/data_source.rs"]
mod tests;
