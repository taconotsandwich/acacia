use std::{fmt, str};

use base64::{DecodeError, Engine as _, engine::general_purpose::STANDARD};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Debug)]
pub(in crate::evidence) enum CanonicalCodecError {
    EmptyDocument,
    ByteOrderMark,
    CarriageReturn {
        offset: usize,
    },
    MissingFinalLineFeed,
    MultipleFinalLineFeeds,
    BlankLine {
        line: usize,
    },
    InvalidUtf8(str::Utf8Error),
    Serialize(serde_json::Error),
    Deserialize {
        line: usize,
        source: serde_json::Error,
    },
    NonCanonicalDocument,
    Base64(DecodeError),
    NonCanonicalBase64,
}

impl fmt::Display for CanonicalCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDocument => formatter.write_str("canonical NDJSON document is empty"),
            Self::ByteOrderMark => {
                formatter.write_str("canonical NDJSON must not contain a UTF-8 byte-order mark")
            }
            Self::CarriageReturn { offset } => write!(
                formatter,
                "canonical NDJSON contains a carriage return at byte offset {offset}"
            ),
            Self::MissingFinalLineFeed => {
                formatter.write_str("canonical NDJSON must end with exactly one line feed")
            }
            Self::MultipleFinalLineFeeds => {
                formatter.write_str("canonical NDJSON ends with more than one line feed")
            }
            Self::BlankLine { line } => {
                write!(
                    formatter,
                    "canonical NDJSON contains a blank line at line {line}"
                )
            }
            Self::InvalidUtf8(error) => write!(formatter, "canonical NDJSON is not UTF-8: {error}"),
            Self::Serialize(error) => {
                write!(formatter, "serialize canonical NDJSON record: {error}")
            }
            Self::Deserialize { line, source } => {
                write!(
                    formatter,
                    "parse canonical NDJSON record at line {line}: {source}"
                )
            }
            Self::NonCanonicalDocument => {
                formatter.write_str("NDJSON document does not use its canonical byte encoding")
            }
            Self::Base64(error) => write!(formatter, "decode canonical base64 bytes: {error}"),
            Self::NonCanonicalBase64 => formatter
                .write_str("base64 bytes must use the padded canonical STANDARD alphabet encoding"),
        }
    }
}

impl std::error::Error for CanonicalCodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidUtf8(error) => Some(error),
            Self::Serialize(error) | Self::Deserialize { source: error, .. } => Some(error),
            Self::Base64(error) => Some(error),
            Self::EmptyDocument
            | Self::ByteOrderMark
            | Self::CarriageReturn { .. }
            | Self::MissingFinalLineFeed
            | Self::MultipleFinalLineFeeds
            | Self::BlankLine { .. }
            | Self::NonCanonicalDocument
            | Self::NonCanonicalBase64 => None,
        }
    }
}

pub(in crate::evidence) fn encode_document<Record: Serialize>(
    records: &[Record],
) -> Result<Vec<u8>, CanonicalCodecError> {
    if records.is_empty() {
        return Err(CanonicalCodecError::EmptyDocument);
    }
    let mut encoded = Vec::new();
    for record in records {
        let line = serde_json::to_vec(record).map_err(CanonicalCodecError::Serialize)?;
        debug_assert!(!line.contains(&b'\n'));
        debug_assert!(!line.contains(&b'\r'));
        encoded.extend_from_slice(&line);
        encoded.push(b'\n');
    }
    Ok(encoded)
}

pub(in crate::evidence) fn decode_document<Record>(
    source: &[u8],
) -> Result<Vec<Record>, CanonicalCodecError>
where
    Record: DeserializeOwned + Serialize,
{
    validate_document_bytes(source)?;
    let body = &source[..source.len() - 1];
    let mut records = Vec::new();
    for (index, line) in body.split(|byte| *byte == b'\n').enumerate() {
        let line_number = index + 1;
        if line.is_empty() {
            return Err(CanonicalCodecError::BlankLine { line: line_number });
        }
        records.push(serde_json::from_slice(line).map_err(|source| {
            CanonicalCodecError::Deserialize {
                line: line_number,
                source,
            }
        })?);
    }
    let canonical = encode_document(&records)?;
    if canonical != source {
        return Err(CanonicalCodecError::NonCanonicalDocument);
    }
    Ok(records)
}

fn validate_document_bytes(source: &[u8]) -> Result<(), CanonicalCodecError> {
    if source.is_empty() || source == b"\n" {
        return Err(CanonicalCodecError::EmptyDocument);
    }
    if source.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(CanonicalCodecError::ByteOrderMark);
    }
    if let Some(offset) = source.iter().position(|byte| *byte == b'\r') {
        return Err(CanonicalCodecError::CarriageReturn { offset });
    }
    str::from_utf8(source).map_err(CanonicalCodecError::InvalidUtf8)?;
    if !source.ends_with(b"\n") {
        return Err(CanonicalCodecError::MissingFinalLineFeed);
    }
    if source[..source.len() - 1].ends_with(b"\n") {
        return Err(CanonicalCodecError::MultipleFinalLineFeeds);
    }
    Ok(())
}

#[must_use]
pub(in crate::evidence) fn encode_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub(in crate::evidence) fn decode_base64(encoded: &str) -> Result<Vec<u8>, CanonicalCodecError> {
    let decoded = STANDARD
        .decode(encoded)
        .map_err(CanonicalCodecError::Base64)?;
    if encode_base64(&decoded) != encoded {
        return Err(CanonicalCodecError::NonCanonicalBase64);
    }
    Ok(decoded)
}
