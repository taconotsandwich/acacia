use std::ffi::{OsStr, OsString};

pub(crate) const GRAPHICS_BACKEND_ENV: &str = "ACACIA_GRAPHICS_BACKEND";

/// Error parsing the `ACACIA_GRAPHICS_BACKEND` environment override.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphicsBackendOverrideError {
    #[error("{GRAPHICS_BACKEND_ENV} must be 'native' or 'wgpu', found {value:?}")]
    InvalidValue { value: OsString },
}

/// The backend `ACACIA_GRAPHICS_BACKEND` names, when it names one. The
/// launcher sets it for the editor it starts, and every process the editor
/// starts inherits it, so a host opening its own device opens it on the
/// editor's backend. It exists in every build, so a feature another crate
/// turns on never removes it.
pub fn graphics_backend_override()
-> Result<Option<acacia_core::GraphicsBackendPreference>, GraphicsBackendOverrideError> {
    parse_backend(std::env::var_os(GRAPHICS_BACKEND_ENV).as_deref())
}

pub(crate) fn parse_backend(
    value: Option<&OsStr>,
) -> Result<Option<acacia_core::GraphicsBackendPreference>, GraphicsBackendOverrideError> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value.to_str() {
        Some("native") => Ok(Some(acacia_core::GraphicsBackendPreference::Native)),
        Some("wgpu") => Ok(Some(acacia_core::GraphicsBackendPreference::Wgpu)),
        _ => Err(GraphicsBackendOverrideError::InvalidValue {
            value: value.to_os_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_backend_names_the_backend_or_rejects_the_value() {
        assert_eq!(parse_backend(None), Ok(None));
        assert_eq!(
            parse_backend(Some(OsStr::new("native"))),
            Ok(Some(acacia_core::GraphicsBackendPreference::Native))
        );
        assert_eq!(
            parse_backend(Some(OsStr::new("wgpu"))),
            Ok(Some(acacia_core::GraphicsBackendPreference::Wgpu))
        );
        assert_eq!(
            parse_backend(Some(OsStr::new("Native"))),
            Err(GraphicsBackendOverrideError::InvalidValue {
                value: OsString::from("Native")
            })
        );
    }
}
