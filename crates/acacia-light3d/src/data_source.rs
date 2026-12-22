use acacia_core::Asset;
use serde::{Serialize, de::DeserializeOwned};

/// Error returned when decoding a baked lighting asset from its TOML source form.
#[derive(Debug, thiserror::Error)]
pub enum LightingDataSourceError {
    #[error("{0}")]
    ParseToml(#[source] toml::de::Error),
    #[error("lighting data source must be a table")]
    NotATable,
    #[error("lighting data source requires type")]
    MissingType,
    #[error(
        "lighting data source type must be {expected}{}",
        actual.as_ref().map_or_else(String::new, |actual| format!(", got '{actual}'"))
    )]
    WrongType {
        expected: &'static str,
        actual: Option<String>,
    },
    #[error("{0}")]
    Deserialize(#[source] toml::de::Error),
}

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

pub(crate) fn from_source<T: Asset + DeserializeOwned>(source: &str) -> Result<T, LightingDataSourceError> {
    let mut value: toml::Value = toml::from_str(source).map_err(LightingDataSourceError::ParseToml)?;
    let table = value.as_table_mut().ok_or(LightingDataSourceError::NotATable)?;
    let type_name = table.remove("type").ok_or(LightingDataSourceError::MissingType)?;
    if type_name.as_str() != Some(T::TYPE_NAME) {
        return Err(LightingDataSourceError::WrongType {
            expected: T::TYPE_NAME,
            actual: type_name.as_str().map(str::to_owned),
        });
    }
    value.try_into().map_err(LightingDataSourceError::Deserialize)
}

#[cfg(test)]
#[path = "tests/data_source.rs"]
mod tests;
