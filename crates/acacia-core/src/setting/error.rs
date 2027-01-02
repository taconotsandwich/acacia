use alloc::borrow::ToOwned;
use alloc::string::String;
use core::fmt;

/// What kind of setting failure an error reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingErrorCode {
    /// A schema, field or former name breaks a schema rule.
    InvalidSchema,
    /// A value breaks its field's kind, range, enum domain or finiteness.
    InvalidValue,
    /// A name matches no field of the schema, current or former.
    UnknownField,
}

/// A schema or value failure, with the type and field it concerns when known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub struct SettingError {
    pub code: SettingErrorCode,
    pub message: String,
    pub type_name: Option<String>,
    pub field: Option<String>,
}

impl SettingError {
    pub(crate) fn new(code: SettingErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            type_name: None,
            field: None,
        }
    }

    pub(crate) fn context(mut self, type_name: &str, field: Option<&str>) -> Self {
        self.type_name = Some(type_name.to_owned());
        if let Some(field) = field {
            self.field = Some(field.to_owned());
        }
        self
    }
}

impl fmt::Display for SettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)?;
        if let Some(name) = &self.type_name {
            write!(f, " (type '{name}')")?;
        }
        if let Some(name) = &self.field {
            write!(f, " (field '{name}')")?;
        }
        Ok(())
    }
}
