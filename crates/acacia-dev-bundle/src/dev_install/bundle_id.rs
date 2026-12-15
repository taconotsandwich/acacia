use std::fmt;

use crate::InstallError;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct BundleId(String);

impl BundleId {
    pub(super) fn parse(value: &str) -> Result<Self, InstallError> {
        let bytes = value.as_bytes();
        let valid_first = bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        let valid_rest = bytes
            .iter()
            .skip(1)
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'));
        if bytes.len() > 64 || !valid_first || !valid_rest {
            return Err(InstallError::InvalidBundleId {
                value: value.to_owned(),
            });
        }
        Ok(Self(value.to_string()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BundleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
#[path = "../tests/dev_install/bundle_id/mod.rs"]
mod tests;
