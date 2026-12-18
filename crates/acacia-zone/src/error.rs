use std::fmt;

use acacia_core::{AssetId, Entity, SettingError, SettingErrorCode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneErrorCode {
    InvalidShape,
    InvalidTransform,
    InvalidValue,
    InvalidSchema,
    UnknownType,
    UnknownField,
    SchemaConflict,
    StaleBinding,
    StaleHandle,
    InsufficientCapacity,
    WrongThread,
    UnavailableContent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneError {
    pub code: ZoneErrorCode,
    pub message: String,
    pub source: Option<Entity>,
    pub profile: Option<AssetId>,
    pub type_name: Option<String>,
    pub field: Option<String>,
}

impl ZoneError {
    pub(crate) fn new(code: ZoneErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            source: None,
            profile: None,
            type_name: None,
            field: None,
        }
    }

    pub(crate) fn context(mut self, type_name: &str, field: Option<&str>) -> Self {
        self.type_name = Some(type_name.into());
        if let Some(field) = field {
            self.field = Some(field.to_owned());
        }
        self
    }
}

impl fmt::Display for ZoneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)?;
        if let Some(name) = &self.type_name {
            write!(f, " (type '{name}')")?;
        }
        if let Some(name) = &self.field {
            write!(f, " (field '{name}')")?;
        }
        if let Some(id) = self.profile {
            write!(f, " (profile {id})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ZoneError {}

impl From<SettingError> for ZoneError {
    fn from(error: SettingError) -> Self {
        Self {
            code: match error.code {
                SettingErrorCode::InvalidSchema => ZoneErrorCode::InvalidSchema,
                SettingErrorCode::InvalidValue => ZoneErrorCode::InvalidValue,
                SettingErrorCode::UnknownField => ZoneErrorCode::UnknownField,
            },
            message: error.message,
            source: None,
            profile: None,
            type_name: error.type_name,
            field: error.field,
        }
    }
}
