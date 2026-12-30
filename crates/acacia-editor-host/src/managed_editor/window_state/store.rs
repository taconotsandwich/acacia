use super::{
    EditorWindowStateLocation, ManagedWindowState, SavedWindowMaxSize, SavedWindowProperties, SavedWindowSize,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_WINDOWS: usize = 4096;
const VERSION: u16 = 0;
const ENTRY_MAGIC: &[u8; 4] = b"AEWE";
const ENTRY_VERSION: u16 = 0;
const CODEC_VERSION: u16 = 0;
const PROVIDER_CORECLR: &str = "CoreClr";
const NANOS_PER_TICK: u128 = 100;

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

/// Both providers' saved window state decoded in one pass over `window-state.bin`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ProjectWindowState {
    pub(crate) envelope_error: Option<String>,
    pub(crate) rust_windows: Value,
    pub(crate) rust_warnings: Vec<String>,
    pub(crate) managed_windows: Vec<ManagedWindowState>,
    pub(crate) managed_warnings: Vec<String>,
}

/// Read `window-state.bin` once for both the Rust (`Linked`) and managed
/// (`CoreClr`) providers, quarantining corrupt envelopes once.
pub(crate) fn read_project(location: &EditorWindowStateLocation, rust_provider: &str) -> ProjectWindowState {
    match read_decoded(location) {
        Ok(decoded) => {
            let (rust_windows, rust_warnings) = decode_rust_entries(&decoded, rust_provider);
            let (managed_windows, managed_warnings) = decode_managed_entries(&decoded);
            ProjectWindowState {
                envelope_error: None,
                rust_windows,
                rust_warnings,
                managed_windows,
                managed_warnings,
            }
        }
        Err(error) => ProjectWindowState {
            envelope_error: Some(error.into_message()),
            rust_windows: json!({"windows": []}),
            rust_warnings: Vec::new(),
            managed_windows: Vec::new(),
            managed_warnings: Vec::new(),
        },
    }
}

/// The saved windows of the Rust `provider`, `Linked`.
pub(crate) fn read(location: &EditorWindowStateLocation, provider: &str) -> Result<(Value, Vec<String>), String> {
    let decoded = read_decoded(location).map_err(ReadEntriesError::into_message)?;
    Ok(decode_rust_entries(&decoded, provider))
}

/// The saved windows of the managed C# (`CoreClr`) provider.
#[cfg(test)]
pub(crate) fn read_managed(
    location: &EditorWindowStateLocation,
) -> Result<(Vec<ManagedWindowState>, Vec<String>), String> {
    let decoded = read_decoded(location).map_err(ReadEntriesError::into_message)?;
    Ok(decode_managed_entries(&decoded))
}

fn decode_rust_entries(decoded: &DecodedEntries, provider: &str) -> (Value, Vec<String>) {
    let mut windows = vec![];
    let mut failures: Vec<String> = decoded
        .issues
        .iter()
        .filter(|issue| issue.provider == provider)
        .map(|issue| format!("Rust window '{}' state was ignored: {}", issue.id, issue.reason))
        .collect();
    for entry in decoded.entries.iter().filter(|entry| entry.provider == provider) {
        let result: Result<Value, String> = (|| {
            let (fields, properties) = decode_entry_payload(&entry.payload)?;
            let title = properties.title.ok_or("Missing Rust window title")?;
            let min = properties.min_size.ok_or("Missing Rust window minimum size")?;
            let max = properties.max_size.ok_or("Missing Rust window maximum size")?;
            let unsaved = properties
                .has_unsaved_changes
                .ok_or("Missing Rust window unsaved flag")?;
            let ticks = properties
                .update_interval_ticks
                .ok_or("Missing Rust window update interval")?;
            let update_interval = ticks_to_duration(ticks)?;
            let saved = acacia_editor_rs::native::SavedWindow {
                id: entry.id.clone(),
                declaration_id: entry.declaration.clone(),
                fields,
                title,
                min_size: [min.width, min.height],
                max_size: [max.width, max.height],
                unsaved,
                update_interval,
            };
            saved.validate().map_err(|error| error.to_string())?;
            serde_json::to_value(&saved).map_err(|error| error.to_string())
        })();
        match result {
            Ok(window) => windows.push(window),
            Err(error) => failures.push(format!("Rust window '{}' state was ignored: {error}", entry.id)),
        }
    }
    (json!({"windows": windows}), failures)
}

fn decode_managed_entries(decoded: &DecodedEntries) -> (Vec<ManagedWindowState>, Vec<String>) {
    let mut windows = Vec::new();
    let mut failures: Vec<String> = decoded
        .issues
        .iter()
        .filter(|issue| issue.provider == PROVIDER_CORECLR)
        .map(|issue| format!("Managed window '{}' state was ignored: {}", issue.id, issue.reason))
        .collect();
    for entry in decoded
        .entries
        .iter()
        .filter(|entry| entry.provider == PROVIDER_CORECLR)
    {
        match decode_entry_payload(&entry.payload) {
            Ok((fields, properties)) => windows.push(ManagedWindowState {
                id: entry.id.clone(),
                declaration_id: entry.declaration.clone(),
                type_name: entry.type_name.clone(),
                payload: fields,
                properties: (!properties.is_empty()).then_some(properties),
            }),
            Err(error) => failures.push(format!("Managed window '{}' state was ignored: {error}", entry.id)),
        }
    }
    (windows, failures)
}

/// Replace the saved windows of one Rust `provider` with `capture`, keeping
/// every other provider's.
pub(crate) fn write(location: &EditorWindowStateLocation, provider: &str, capture: &Value) -> Result<(), String> {
    let mut incoming = Vec::new();
    let mut incoming_ids = BTreeSet::new();
    for window in capture["windows"].as_array().ok_or("Invalid Rust window capture")? {
        let saved: acacia_editor_rs::native::SavedWindow =
            serde_json::from_value(window.clone()).map_err(|error| error.to_string())?;
        saved.validate().map_err(|error| error.to_string())?;
        let properties = SavedWindowProperties {
            title: Some(saved.title),
            min_size: Some(SavedWindowSize {
                width: saved.min_size[0],
                height: saved.min_size[1],
            }),
            max_size: Some(SavedWindowMaxSize {
                width: saved.max_size[0],
                height: saved.max_size[1],
            }),
            has_unsaved_changes: Some(saved.unsaved),
            update_interval_ticks: Some(duration_to_ticks(saved.update_interval)?),
        };
        let payload = encode_entry_payload(&saved.fields, Some(&properties))?;
        let entry = Entry {
            provider: provider.into(),
            id: saved.id,
            declaration: saved.declaration_id.clone(),
            type_name: saved.declaration_id,
            payload,
        };
        validate(&entry)?;
        if !incoming_ids.insert(entry.id.clone()) {
            return Err("Duplicate window state instance id".into());
        }
        incoming.push(entry);
    }
    write_provider_entries(location, provider, incoming)
}

/// Replace the saved windows of the managed C# (`CoreClr`) provider with
/// `states`, keeping every other provider's.
pub(crate) fn write_managed(location: &EditorWindowStateLocation, states: &[ManagedWindowState]) -> Result<(), String> {
    let mut incoming = Vec::with_capacity(states.len());
    let mut incoming_ids = BTreeSet::new();
    for state in states {
        let payload = encode_entry_payload(&state.payload, state.properties.as_ref())?;
        let entry = Entry {
            provider: PROVIDER_CORECLR.into(),
            id: state.id.clone(),
            declaration: state.declaration_id.clone(),
            type_name: state.type_name.clone(),
            payload,
        };
        validate(&entry)?;
        if !incoming_ids.insert(entry.id.clone()) {
            return Err("Duplicate window state instance id".into());
        }
        incoming.push(entry);
    }
    write_provider_entries(location, PROVIDER_CORECLR, incoming)
}

fn write_provider_entries(
    location: &EditorWindowStateLocation,
    provider: &str,
    incoming: Vec<Entry>,
) -> Result<(), String> {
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

fn encode_entry_payload(fields: &[u8], properties: Option<&SavedWindowProperties>) -> Result<Vec<u8>, String> {
    if let Some(properties) = properties {
        properties.validate()?;
    }
    let properties_bytes = match properties.filter(|props| !props.is_empty()) {
        Some(props) => serde_json::to_vec(props).map_err(|error| error.to_string())?,
        None => b"{}".to_vec(),
    };
    let mut payload = ENTRY_MAGIC.to_vec();
    payload.extend(ENTRY_VERSION.to_le_bytes());
    blob(&mut payload, fields)?;
    blob(&mut payload, &properties_bytes)?;
    Ok(payload)
}

fn decode_entry_payload(payload: &[u8]) -> Result<(Vec<u8>, SavedWindowProperties), String> {
    let mut reader = Reader(payload);
    if reader.take(4)? != ENTRY_MAGIC {
        return Err("Unsupported window entry format".into());
    }
    let version = reader.u16()?;
    if version != ENTRY_VERSION {
        return Err(format!(
            "Window entry: unsupported version {version}; expected {ENTRY_VERSION}"
        ));
    }
    let fields = reader.blob()?.to_vec();
    let properties: SavedWindowProperties =
        serde_json::from_slice(reader.blob()?).map_err(|error| error.to_string())?;
    reader.finish()?;
    properties.validate()?;
    Ok((fields, properties))
}

fn duration_to_ticks(duration: Duration) -> Result<i64, String> {
    if duration.is_zero() {
        return Err("Invalid window update interval".into());
    }
    let ticks = (duration.as_nanos() / NANOS_PER_TICK).max(1);
    i64::try_from(ticks).map_err(|_| "Invalid window update interval".into())
}

fn ticks_to_duration(ticks: i64) -> Result<Duration, String> {
    let ticks = u64::try_from(ticks)
        .ok()
        .filter(|ticks| *ticks > 0)
        .ok_or("Invalid window update interval")?;
    let nanos = u128::from(ticks)
        .checked_mul(NANOS_PER_TICK)
        .ok_or("Invalid window update interval")?;
    let secs = u64::try_from(nanos / 1_000_000_000).map_err(|_| "Invalid window update interval")?;
    let subsec_nanos = (nanos % 1_000_000_000) as u32;
    Ok(Duration::new(secs, subsec_nanos))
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
