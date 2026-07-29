use std::fmt;

use crate::evidence::format::codec::CanonicalCodecError;

#[derive(Debug)]
pub(in crate::evidence) enum WireDocumentError {
    Codec(CanonicalCodecError),
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for WireDocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => error.fmt(formatter),
            Self::Json(error) => write!(formatter, "serialize canonical wire record: {error}"),
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for WireDocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Codec(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Invalid(_) => None,
        }
    }
}

impl From<CanonicalCodecError> for WireDocumentError {
    fn from(value: CanonicalCodecError) -> Self {
        Self::Codec(value)
    }
}
