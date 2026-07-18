use std::fmt;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct BundleId(String);

impl BundleId {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        let bytes = value.as_bytes();
        let valid_first = bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        let valid_rest = bytes.iter().skip(1).all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        });
        if bytes.len() > 64 || !valid_first || !valid_rest {
            return Err(format!(
                "invalid bundle id '{value}'; expected [a-z0-9][a-z0-9_-]{{0,63}}"
            ));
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
mod tests {
    use super::*;

    #[test]
    fn accepts_only_exact_bundle_ids() {
        for valid in ["a", "dev", "dev-2d", "nightly_3d", &"a".repeat(64)] {
            assert_eq!(BundleId::parse(valid).unwrap().as_str(), valid);
        }
        for invalid in [
            "",
            "Dev",
            "-dev",
            "_dev",
            "dev.bundle",
            "dev/bundle",
            "dev bundle",
            &"a".repeat(65),
        ] {
            assert!(BundleId::parse(invalid).is_err(), "accepted {invalid:?}");
        }
    }
}
