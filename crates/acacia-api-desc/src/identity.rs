use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;
use core::str::FromStr;

#[cfg(feature = "authoring")]
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DESCRIPTOR_URI_PREFIX: &str = "acacia://descriptor/";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum DescriptorError {
    #[error("descriptor key cannot be empty")]
    EmptyKey,

    #[error("descriptor key contains a non-ASCII character: {0}")]
    KeyNonAscii(String),

    #[error("descriptor key contains leading or trailing whitespace: {0}")]
    KeyWhitespace(String),

    #[error("descriptor key contains a control character: {0}")]
    KeyControlCharacter(String),

    #[error("descriptor id mismatch for key '{key}': expected {expected}, got {actual}")]
    IdMismatch {
        key: DescriptorKey,
        expected: DescriptorId,
        actual: DescriptorId,
    },

    #[error("descriptor field '{field}' appears more than once in '{descriptor}'")]
    DuplicateField {
        descriptor: DescriptorKey,
        field: String,
    },

    #[error("descriptor '{descriptor}' names itself as one of its groups")]
    SelfGroup { descriptor: DescriptorKey },

    #[error("invalid reference contract for field '{field}' in '{descriptor}': {reason}")]
    InvalidReferenceContract {
        descriptor: DescriptorKey,
        field: String,
        reason: String,
    },

    #[error("descriptor '{descriptor}' has icon '{icon}' outside the project assets: {reason}")]
    InvalidIcon {
        descriptor: DescriptorKey,
        icon: String,
        reason: &'static str,
    },

    #[error(
        "descriptor '{descriptor}' has help URL '{url}', which is not an absolute http(s) URL"
    )]
    InvalidHelpUrl {
        descriptor: DescriptorKey,
        url: String,
    },
}

// ---------------------------------------------------------------------------
// Stable identity
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(transparent))]
pub struct DescriptorKey(String);

impl DescriptorKey {
    pub fn new(key: impl Into<String>) -> Result<Self, DescriptorError> {
        let key = key.into();
        if key.is_empty() {
            return Err(DescriptorError::EmptyKey);
        }
        // ASCII first: the whitespace comparison below only sees leading and
        // trailing ASCII, so a key padded - or interrupted - by U+00A0 would
        // otherwise be stored verbatim and never match a lookup by its name.
        if !key.is_ascii() {
            return Err(DescriptorError::KeyNonAscii(key));
        }
        if key.trim_ascii() != key {
            return Err(DescriptorError::KeyWhitespace(key));
        }
        if key.chars().any(char::is_control) {
            return Err(DescriptorError::KeyControlCharacter(key));
        }
        Ok(Self(key))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn descriptor_id(&self) -> DescriptorId {
        DescriptorId::from_key(self)
    }
}

impl fmt::Display for DescriptorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for DescriptorKey {
    type Err = DescriptorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(transparent))]
pub struct DescriptorId(Uuid);

impl DescriptorId {
    pub fn from_key(key: &DescriptorKey) -> Self {
        let name = format!("{DESCRIPTOR_URI_PREFIX}{}", key.as_str());
        Self(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Debug for DescriptorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let simple = self.0.simple().to_string();
        write!(f, "DescriptorId({})", &simple[..8])
    }
}

impl fmt::Display for DescriptorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for DescriptorId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(s)?))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(transparent))]
pub struct FieldId(Uuid);

impl FieldId {
    pub fn from_component_field(component_key: &DescriptorKey, field_path: &str) -> Self {
        let name = format!(
            "{DESCRIPTOR_URI_PREFIX}{}#field/{field_path}",
            component_key.as_str()
        );
        Self(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Debug for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let simple = self.0.simple().to_string();
        write!(f, "FieldId({})", &simple[..8])
    }
}

impl fmt::Display for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for FieldId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(s)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "authoring",
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct DescriptorRef {
    pub id: DescriptorId,
    pub key: DescriptorKey,
}

impl DescriptorRef {
    pub fn new(key: DescriptorKey) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
        }
    }
}
