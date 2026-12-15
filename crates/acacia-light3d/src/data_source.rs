use std::fmt;

use acacia_core::Asset;
use serde::{Serialize, de::DeserializeOwned};

/// Error returned when decoding a baked lighting asset from its TOML source form.
#[derive(Debug)]
pub enum LightingDataSourceError {
    ParseToml(toml::de::Error),
    NotATable,
    MissingType,
    WrongType {
        expected: &'static str,
        actual: Option<String>,
    },
    Deserialize(toml::de::Error),
}

impl fmt::Display for LightingDataSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParseToml(error) => write!(f, "{error}"),
            Self::NotATable => f.write_str("lighting data source must be a table"),
            Self::MissingType => f.write_str("lighting data source requires type"),
            Self::WrongType { expected, actual } => match actual {
                Some(actual) => write!(f, "lighting data source type must be {expected}, got '{actual}'"),
                None => write!(f, "lighting data source type must be {expected}"),
            },
            Self::Deserialize(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LightingDataSourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ParseToml(error) | Self::Deserialize(error) => Some(error),
            Self::NotATable | Self::MissingType | Self::WrongType { .. } => None,
        }
    }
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
