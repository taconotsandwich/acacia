use alloc::string::String;
use core::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Fields")]
pub struct EngineBuildIdentity {
    version: String,
    commit: String,
    dirty: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    version: String,
    commit: String,
    dirty: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineIdentityError {
    InvalidVersion,
    InvalidCommit,
}

impl fmt::Display for EngineIdentityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersion => formatter.write_str("engine version must be a nonempty, single-line version"),
            Self::InvalidCommit => formatter.write_str("engine commit must be a full lowercase Git object ID"),
        }
    }
}

impl core::error::Error for EngineIdentityError {}

impl EngineBuildIdentity {
    pub fn new(version: String, commit: String, dirty: bool) -> Result<Self, EngineIdentityError> {
        if version.is_empty() || version.trim() != version || version.chars().any(char::is_control) {
            return Err(EngineIdentityError::InvalidVersion);
        }
        if !matches!(commit.len(), 40 | 64)
            || !commit
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(EngineIdentityError::InvalidCommit);
        }
        Ok(Self { version, commit, dirty })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
}

impl TryFrom<Fields> for EngineBuildIdentity {
    type Error = EngineIdentityError;

    fn try_from(fields: Fields) -> Result<Self, Self::Error> {
        Self::new(fields.version, fields.commit, fields.dirty)
    }
}

impl fmt::Display for EngineBuildIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} ({}{})",
            self.version,
            &self.commit[..12],
            if self.dirty { ", dirty" } else { "" },
        )
    }
}
