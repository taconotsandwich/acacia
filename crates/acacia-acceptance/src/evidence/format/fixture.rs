use std::{fmt::Write as _, path::Component};

use crate::{fixture::fixture_content_digest, FixtureFileIdentity, FixtureIdentity};

use super::{decode_field, encode_field};

pub(super) fn validate_fixture_identity(
    scenario_id: &str,
    fixture: &FixtureIdentity,
) -> Result<(), String> {
    if fixture.name.is_empty()
        || !fixture
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!(
            "scenario `{scenario_id}` has invalid fixture name `{}`",
            fixture.name
        ));
    }
    if !fixture.source_path.is_absolute() {
        return Err(format!(
            "scenario `{scenario_id}` fixture source {} is not canonical absolute provenance",
            fixture.source_path.display()
        ));
    }
    if fixture.source_path.to_str().is_none() {
        return Err(format!(
            "scenario `{scenario_id}` fixture source is not valid UTF-8"
        ));
    }
    if fixture
        .source_path
        .components()
        .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(format!(
            "scenario `{scenario_id}` fixture source {} is not lexically normalized",
            fixture.source_path.display()
        ));
    }
    if fixture.files.is_empty() {
        return Err(format!(
            "scenario `{scenario_id}` fixture inventory is empty"
        ));
    }
    for pair in fixture.files.windows(2) {
        if pair[0].relative_path >= pair[1].relative_path {
            return Err(format!(
                "scenario `{scenario_id}` fixture files are duplicate or out of order at `{}`",
                pair[1].relative_path
            ));
        }
    }
    for file in &fixture.files {
        if !valid_fixture_relative_path(&file.relative_path) {
            return Err(format!(
                "scenario `{scenario_id}` fixture inventory contains invalid relative path `{}`",
                file.relative_path
            ));
        }
        if file.byte_length != file.contents.len() as u64 {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` declares {} bytes but records {}",
                file.relative_path,
                file.byte_length,
                file.contents.len()
            ));
        }
        if file.permission_mode > 0o7777 {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` has invalid permission mode {}",
                file.relative_path, file.permission_mode
            ));
        }
        if file.content_digest != acacia_validation::EvidenceDigest::from_bytes(&file.contents) {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` digest does not match recorded bytes",
                file.relative_path
            ));
        }
    }
    if fixture.content_digest != fixture_content_digest(&fixture.files) {
        return Err(format!(
            "scenario `{scenario_id}` fixture tree digest does not match recorded files"
        ));
    }
    Ok(())
}

pub(super) fn encode_fixture_files(files: &[FixtureFileIdentity]) -> String {
    files
        .iter()
        .map(|file| {
            format!(
                "{}|{}|{}|{}|{}",
                encode_field(&file.relative_path),
                file.permission_mode,
                file.byte_length,
                file.content_digest.as_str(),
                encode_bytes(&file.contents)
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn parse_fixture_files(source: &str) -> Result<Vec<FixtureFileIdentity>, String> {
    if source.is_empty() {
        return Err("fixture file inventory must not be empty".to_owned());
    }
    source
        .split(',')
        .map(|record| {
            let fields = record.split('|').collect::<Vec<_>>();
            let [relative_path, permission_mode, byte_length, content_digest, contents] =
                fields.as_slice()
            else {
                return Err(format!("invalid fixture file identity `{record}`"));
            };
            Ok(FixtureFileIdentity {
                relative_path: decode_field(relative_path)?,
                permission_mode: permission_mode.parse::<u32>().map_err(|error| {
                    format!("invalid fixture file permission mode `{permission_mode}`: {error}")
                })?,
                byte_length: byte_length.parse::<u64>().map_err(|error| {
                    format!("invalid fixture file length `{byte_length}`: {error}")
                })?,
                content_digest: acacia_validation::EvidenceDigest::parse(*content_digest)
                    .map_err(|error| format!("invalid fixture file digest: {error}"))?,
                contents: decode_bytes(contents)?,
            })
        })
        .collect()
}

fn valid_fixture_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains('\\')
        && path
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

pub(crate) fn encode_bytes(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02X}")
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
    }
    encoded
}

pub(crate) fn decode_bytes(encoded: &str) -> Result<Vec<u8>, String> {
    if !encoded.len().is_multiple_of(2) {
        return Err("fixture file bytes contain a truncated hexadecimal byte".to_owned());
    }
    let bytes = encoded.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let digits = std::str::from_utf8(pair)
            .map_err(|error| format!("fixture file bytes are not ASCII: {error}"))?;
        decoded.push(
            u8::from_str_radix(digits, 16)
                .map_err(|error| format!("invalid fixture file byte `{digits}`: {error}"))?,
        );
    }
    if encode_bytes(&decoded) != encoded {
        return Err("fixture file bytes do not use canonical uppercase hexadecimal".to_owned());
    }
    Ok(decoded)
}
