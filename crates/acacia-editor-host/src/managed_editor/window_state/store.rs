use super::EditorWindowStateLocation;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_WINDOWS: usize = 4096;
const VERSION: u16 = 0;
const ENTRY_VERSION: u16 = 0;
const CODEC_VERSION: u16 = 0;

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    provider: String,
    id: String,
    declaration: String,
    type_name: String,
    payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EntryIssue {
    provider: String,
    id: String,
    reason: String,
}

#[derive(Debug, Default, PartialEq)]
struct DecodedEntries {
    entries: Vec<Entry>,
    issues: Vec<EntryIssue>,
}

enum ReadEntriesError {
    Io(String),
    Corrupt(String),
    QuarantineFailed(String),
}

impl ReadEntriesError {
    fn into_message(self) -> String {
        match self {
            Self::Io(message) | Self::Corrupt(message) | Self::QuarantineFailed(message) => message,
        }
    }
}

/// The saved windows of the Rust `provider`, `Linked`.
pub(crate) fn read(location: &EditorWindowStateLocation, provider: &str) -> Result<(Value, Vec<String>), String> {
    let decoded = read_decoded(location).map_err(ReadEntriesError::into_message)?;
    let mut windows = vec![];
    let mut failures: Vec<String> = decoded
        .issues
        .into_iter()
        .filter(|issue| issue.provider == provider)
        .map(|issue| format!("Rust window '{}' state was ignored: {}", issue.id, issue.reason))
        .collect();
    for entry in decoded.entries.into_iter().filter(|entry| entry.provider == provider) {
        let result: Result<Value, String> = (|| {
            let mut reader = Reader(&entry.payload);
            if reader.take(4)? != b"ARWS" {
                return Err("Unsupported Rust window entry format".into());
            }
            let version = reader.u16()?;
            if version != ENTRY_VERSION {
                return Err(format!(
                    "Rust window entry: unsupported version {version}; expected {ENTRY_VERSION}"
                ));
            }
            let fields = reader.blob()?.to_vec();
            let mut metadata: Value = serde_json::from_slice(reader.blob()?).map_err(|error| error.to_string())?;
            reader.finish()?;
            if metadata["id"] != entry.id || metadata["declarationId"] != entry.declaration {
                return Err("Rust window entry identity mismatch".into());
            }
            metadata["fields"] = json!(fields);
            let saved: acacia_editor_rs::native::SavedWindow =
                serde_json::from_value(metadata.clone()).map_err(|error| error.to_string())?;
            saved.validate().map_err(|error| error.to_string())?;
            Ok(metadata)
        })();
        match result {
            Ok(window) => windows.push(window),
            Err(error) => failures.push(format!("Rust window '{}' state was ignored: {error}", entry.id)),
        }
    }
    Ok((json!({"windows": windows}), failures))
}

/// Replace the saved windows of one Rust `provider` with `capture`, keeping
/// every other provider's.
pub(crate) fn write(location: &EditorWindowStateLocation, provider: &str, capture: &Value) -> Result<(), String> {
    let mut incoming = Vec::new();
    let mut incoming_ids = BTreeSet::new();
    for window in capture["windows"].as_array().ok_or("Invalid Rust window capture")? {
        let id = window["id"].as_str().ok_or("Missing Rust window id")?;
        let declaration = window["declarationId"]
            .as_str()
            .ok_or("Missing Rust window declaration")?;
        let fields: Vec<u8> = serde_json::from_value(window["fields"].clone()).map_err(|error| error.to_string())?;
        let mut metadata = window.clone();
        metadata
            .as_object_mut()
            .ok_or("Invalid Rust window metadata")?
            .remove("fields");
        let metadata = serde_json::to_vec(&metadata).map_err(|error| error.to_string())?;
        let mut payload = b"ARWS".to_vec();
        payload.extend(ENTRY_VERSION.to_le_bytes());
        blob(&mut payload, &fields)?;
        blob(&mut payload, &metadata)?;
        let entry = Entry {
            provider: provider.into(),
            id: id.into(),
            declaration: declaration.into(),
            type_name: declaration.into(),
            payload,
        };
        validate(&entry)?;
        if !incoming_ids.insert(entry.id.clone()) {
            return Err("Duplicate window state instance id".into());
        }
        incoming.push(entry);
    }
    let previous = match read_decoded(location) {
        Ok(decoded) => decoded.entries,
        Err(ReadEntriesError::Corrupt(error)) => {
            tracing::warn!(
                target: "editor extensions",
                "Quarantined corrupt window state file before writing: {error}"
            );
            vec![]
        }
        Err(ReadEntriesError::Io(error) | ReadEntriesError::QuarantineFailed(error)) => return Err(error),
    };
    let mut entries: Vec<_> = previous
        .into_iter()
        .filter(|entry| entry.provider != provider)
        .collect();
    entries.extend(incoming);
    write_entries(location, &entries)
}

#[cfg(test)]
fn read_entries(location: &EditorWindowStateLocation) -> Result<Vec<Entry>, String> {
    read_decoded(location)
        .map(|decoded| decoded.entries)
        .map_err(ReadEntriesError::into_message)
}

fn read_decoded(location: &EditorWindowStateLocation) -> Result<DecodedEntries, ReadEntriesError> {
    let bytes = match std::fs::read(&location.file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(DecodedEntries::default()),
        Err(error) => return Err(ReadEntriesError::Io(error.to_string())),
    };
    match decode_entries(location, &bytes) {
        Ok(decoded) => Ok(decoded),
        Err(error) => match quarantine_corrupt_file(Path::new(&location.file)) {
            Ok(_) => Err(ReadEntriesError::Corrupt(error)),
            Err(quarantine_error) => Err(ReadEntriesError::QuarantineFailed(format!(
                "{error}; could not quarantine corrupt window state file: {quarantine_error}"
            ))),
        },
    }
}

fn quarantine_corrupt_file(path: &Path) -> Result<PathBuf, String> {
    for attempt in 0..=10_000u32 {
        let mut candidate = OsString::from(path.as_os_str());
        candidate.push(".corrupt");
        if attempt > 0 {
            candidate.push(format!(".{attempt}"));
        }
        let target = PathBuf::from(candidate);
        if target.exists() {
            continue;
        }
        std::fs::rename(path, &target).map_err(|error| error.to_string())?;
        return Ok(target);
    }
    Err("Could not allocate quarantine path for corrupt window state".into())
}

fn decode_entries(location: &EditorWindowStateLocation, bytes: &[u8]) -> Result<DecodedEntries, String> {
    if !(44..=MAX_BYTES).contains(&bytes.len()) {
        return Err("Invalid window state file size".into());
    }
    let mut reader = Reader(bytes);
    if reader.take(4)? != b"AEWS" {
        return Err("Unsupported window state format".into());
    }
    let version = reader.u16()?;
    if version != VERSION {
        return Err(format!(
            "Window state: unsupported version {version}; expected {VERSION}"
        ));
    }
    let codec = reader.u16()?;
    if codec != CODEC_VERSION {
        return Err(format!(
            "Window state codec: unsupported version {codec}; expected {CODEC_VERSION}"
        ));
    }
    let body = reader.blob()?;
    let checksum = reader.take(32)?;
    reader.finish()?;
    if Sha256::digest(body).as_slice() != checksum {
        return Err("Window state checksum mismatch".into());
    }
    let mut reader = Reader(body);
    if reader.string()? != location.project_identity {
        return Err("Window state belongs to another project".into());
    }
    let count = reader.length()?;
    if count > MAX_WINDOWS {
        return Err("Invalid window state instance count".into());
    }
    let mut raw = Vec::with_capacity(count);
    for _ in 0..count {
        raw.push(Entry {
            provider: reader.string()?,
            id: reader.string()?,
            declaration: reader.string()?,
            type_name: reader.string()?,
            payload: reader.blob()?.to_vec(),
        });
    }
    reader.finish()?;
    let mut entries = Vec::with_capacity(raw.len());
    let mut issues = Vec::new();
    let mut ids = BTreeSet::new();
    for entry in raw {
        if let Err(reason) = validate(&entry) {
            issues.push(EntryIssue {
                provider: entry.provider,
                id: entry.id,
                reason,
            });
            continue;
        }
        if !ids.insert((entry.provider.clone(), entry.id.clone())) {
            issues.push(EntryIssue {
                provider: entry.provider,
                id: entry.id,
                reason: "Duplicate window state instance id".into(),
            });
            continue;
        }
        entries.push(entry);
    }
    Ok(DecodedEntries { entries, issues })
}

fn write_entries(location: &EditorWindowStateLocation, entries: &[Entry]) -> Result<(), String> {
    if entries.len() > MAX_WINDOWS {
        return Err("Too many window state instances".into());
    }
    let mut body = vec![];
    string(&mut body, &location.project_identity)?;
    body.extend((entries.len() as i32).to_le_bytes());
    let mut ids = BTreeSet::new();
    for entry in entries {
        validate(entry)?;
        if !ids.insert((&entry.provider, &entry.id)) {
            return Err("Duplicate window state instance id".into());
        }
        for value in [&entry.provider, &entry.id, &entry.declaration, &entry.type_name] {
            string(&mut body, value)?;
        }
        blob(&mut body, &entry.payload)?;
        if body.len() > MAX_BYTES - 44 {
            return Err("Window state is too large".into());
        }
    }
    let file = Path::new(&location.file);
    std::fs::create_dir_all(file.parent().ok_or("Missing window state directory")?)
        .map_err(|error| error.to_string())?;
    let pending = format!("{}.pending", location.file);
    let mut output = std::fs::File::create(&pending).map_err(|error| error.to_string())?;
    let mut bytes = b"AEWS".to_vec();
    bytes.extend(VERSION.to_le_bytes());
    bytes.extend(CODEC_VERSION.to_le_bytes());
    blob(&mut bytes, &body)?;
    bytes.extend(Sha256::digest(&body));
    output
        .write_all(&bytes)
        .and_then(|()| output.sync_all())
        .map_err(|error| error.to_string())?;
    drop(output);
    std::fs::rename(pending, file).map_err(|error| error.to_string())
}

fn validate(entry: &Entry) -> Result<(), String> {
    if !matches!(entry.provider.as_str(), "CoreClr" | "Linked") {
        return Err("Unknown window state provider".into());
    }
    for value in [&entry.id, &entry.declaration, &entry.type_name] {
        if value.trim().is_empty() || value.encode_utf16().count() > 4096 {
            return Err("Invalid window state identity".into());
        }
    }
    if entry.id != entry.declaration {
        let suffix = entry
            .id
            .strip_prefix(&format!("{}:", entry.declaration))
            .ok_or("Window instance does not belong to its declaration")?;
        let valid = if entry.provider != "CoreClr" {
            suffix.parse::<u64>().is_ok_and(|value| value > 0)
        } else {
            suffix.len() == 32 && suffix.bytes().all(|value| value.is_ascii_hexdigit())
        };
        if !valid {
            return Err("Invalid window instance id".into());
        }
    }
    Ok(())
}

fn blob(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_BYTES {
        return Err("Window state payload is too large".into());
    }
    output.extend((bytes.len() as i32).to_le_bytes());
    output.extend(bytes);
    Ok(())
}
fn string(output: &mut Vec<u8>, value: &str) -> Result<(), String> {
    if value.len() > MAX_BYTES {
        return Err("Window state string is too large".into());
    }
    let mut length = value.len() as u32;
    while length >= 128 {
        output.push(length as u8 | 128);
        length >>= 7;
    }
    output.push(length as u8);
    output.extend(value.as_bytes());
    Ok(())
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let (bytes, rest) = self.0.split_at_checked(count).ok_or("Truncated window state")?;
        self.0 = rest;
        Ok(bytes)
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn length(&mut self) -> Result<usize, String> {
        let value = i32::from_le_bytes(self.take(4)?.try_into().unwrap());
        usize::try_from(value).map_err(|_| "Invalid window state length".into())
    }
    fn blob(&mut self) -> Result<&'a [u8], String> {
        let length = self.length()?;
        self.take(length)
    }
    fn string(&mut self) -> Result<String, String> {
        let mut length = 0u32;
        for shift in (0..35).step_by(7) {
            let byte = self.take(1)?[0];
            if shift == 28 && byte > 15 {
                return Err("Invalid window state string length".into());
            }
            length |= ((byte & 127) as u32) << shift;
            if byte & 128 == 0 {
                return String::from_utf8(self.take(length as usize)?.to_vec()).map_err(|error| error.to_string());
            }
        }
        Err("Invalid window state string length".into())
    }
    fn finish(self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("Trailing window state data".into())
        }
    }
}

#[cfg(test)]
#[path = "../../tests/managed_editor/window_state_store.rs"]
mod tests;
