use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use serde_json::{json, Map, Value};

use super::{
    bundle_id::BundleId,
    layout::{BundleLayout, SlotLocations},
    InstallPlatform,
};

pub(super) const BUNDLE_OWNER_FILE: &str = ".acacia-dev-bundle-owner";
pub(super) const COMMANDS: [&str; 3] = ["acacia", "acacia-launcher", "acacia-editor-shell"];
const ACTIVE_SCHEMA_V1: u64 = 1;
const RECEIPT_SCHEMA_V1: u64 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BundleShape {
    App,
    Tree,
}

impl BundleShape {
    fn id(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Tree => "tree",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "app" => Ok(Self::App),
            "tree" => Ok(Self::Tree),
            other => Err(format!("invalid development bundle shape '{other}'")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BundleReceipt {
    pub(super) id: BundleId,
    pub(super) selector: String,
    pub(super) platform: InstallPlatform,
    pub(super) shape: BundleShape,
    pub(super) token: String,
    pub(super) commands: Vec<String>,
}

impl BundleReceipt {
    pub(super) fn command_target(
        &self,
        slot: &SlotLocations,
        name: &str,
    ) -> Result<PathBuf, String> {
        match self.shape {
            BundleShape::Tree => Ok(slot.payload_dir.join("bin").join(name)),
            BundleShape::App if name == "acacia" => {
                Ok(slot.payload_dir.join("Contents/MacOS/acacia-cli"))
            }
            BundleShape::App => Err(format!(
                "application bundle receipt has invalid command '{name}'"
            )),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "schema": RECEIPT_SCHEMA_V1,
            "id": self.id.as_str(),
            "selector": self.selector,
            "platform": self.platform.id(),
            "shape": self.shape.id(),
            "token": self.token,
            "commands": self.commands,
        })
    }
}

pub(super) fn read_receipt(slot: &SlotLocations) -> Result<BundleReceipt, String> {
    let text = fs::read_to_string(&slot.receipt_path).map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            format!("bundle '{}' is not installed", slot.id)
        } else {
            format!("read bundle receipt {}: {err}", slot.receipt_path.display())
        }
    })?;
    parse_receipt(&text, slot)
}

pub(super) fn read_optional_receipt(slot: &SlotLocations) -> Result<Option<BundleReceipt>, String> {
    match fs::read_to_string(&slot.receipt_path) {
        Ok(text) => parse_receipt(&text, slot).map(Some),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!(
            "read bundle receipt {}: {err}",
            slot.receipt_path.display()
        )),
    }
}

fn parse_receipt(text: &str, slot: &SlotLocations) -> Result<BundleReceipt, String> {
    let value: Value = serde_json::from_str(text).map_err(|err| {
        format!(
            "parse bundle receipt {}: {err}",
            slot.receipt_path.display()
        )
    })?;
    let object = exact_object(
        &value,
        &[
            "commands", "id", "platform", "schema", "selector", "shape", "token",
        ],
        &slot.receipt_path,
    )?;
    if object.get("schema").and_then(Value::as_u64) != Some(RECEIPT_SCHEMA_V1) {
        return Err(format!(
            "unsupported bundle receipt schema in {}",
            slot.receipt_path.display()
        ));
    }
    let id = string_field(object, "id", &slot.receipt_path).and_then(BundleId::parse)?;
    if id != slot.id {
        return Err(format!(
            "bundle receipt id '{}' does not match slot '{}'",
            id, slot.id
        ));
    }
    let selector = string_field(object, "selector", &slot.receipt_path)?.to_string();
    if !valid_selector(&selector) {
        return Err(format!(
            "bundle receipt {} has an invalid selector",
            slot.receipt_path.display()
        ));
    }
    let platform = InstallPlatform::parse(string_field(object, "platform", &slot.receipt_path)?)?;
    let shape = BundleShape::parse(string_field(object, "shape", &slot.receipt_path)?)?;
    if shape == BundleShape::App && !platform.is_macos() {
        return Err("only a macOS bundle may use the app shape".to_string());
    }
    let token = string_field(object, "token", &slot.receipt_path)?.to_string();
    if !valid_token(&token) {
        return Err(format!(
            "bundle receipt {} has an invalid token",
            slot.receipt_path.display()
        ));
    }
    let commands = parse_commands(object, &slot.receipt_path)?;
    if shape == BundleShape::App && commands != ["acacia"] {
        return Err(format!(
            "application bundle receipt {} has invalid commands",
            slot.receipt_path.display()
        ));
    }
    Ok(BundleReceipt {
        id,
        selector,
        platform,
        shape,
        token,
        commands,
    })
}

pub(super) fn write_receipt_atomic(
    slot: &SlotLocations,
    receipt: &BundleReceipt,
) -> Result<(), String> {
    write_json_atomic(&slot.receipt_path, &receipt.to_json(), &receipt.token)
}

pub(super) fn read_active(layout: &BundleLayout) -> Result<Option<BundleId>, String> {
    let text = match fs::read_to_string(&layout.active_path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(format!(
                "read active bundle state {}: {err}",
                layout.active_path.display()
            ))
        }
    };
    let value: Value = serde_json::from_str(&text).map_err(|err| {
        format!(
            "parse active bundle state {}: {err}",
            layout.active_path.display()
        )
    })?;
    let object = exact_object(&value, &["id", "schema"], &layout.active_path)?;
    if object.get("schema").and_then(Value::as_u64) != Some(ACTIVE_SCHEMA_V1) {
        return Err(format!(
            "unsupported active bundle schema in {}",
            layout.active_path.display()
        ));
    }
    string_field(object, "id", &layout.active_path)
        .and_then(BundleId::parse)
        .map(Some)
}

pub(super) fn write_active_atomic(
    layout: &BundleLayout,
    id: &BundleId,
    token: &str,
) -> Result<(), String> {
    write_json_atomic(
        &layout.active_path,
        &json!({"schema": ACTIVE_SCHEMA_V1, "id": id.as_str()}),
        token,
    )
}

fn exact_object<'a>(
    value: &'a Value,
    fields: &[&str],
    path: &Path,
) -> Result<&'a Map<String, Value>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("metadata {} is not an object", path.display()))?;
    let actual = object.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = fields.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(format!(
            "metadata {} does not match the strict v1 fields",
            path.display()
        ));
    }
    Ok(object)
}

fn string_field<'a>(
    object: &'a Map<String, Value>,
    name: &str,
    path: &Path,
) -> Result<&'a str, String> {
    object
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("metadata {} has no string field '{name}'", path.display()))
}

fn parse_commands(object: &Map<String, Value>, path: &Path) -> Result<Vec<String>, String> {
    let values = object
        .get("commands")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("bundle receipt {} has no commands", path.display()))?;
    let mut commands = Vec::with_capacity(values.len());
    let mut unique = BTreeSet::new();
    for value in values {
        let command = value
            .as_str()
            .ok_or_else(|| format!("bundle receipt {} has a non-string command", path.display()))?;
        if !COMMANDS.contains(&command) || !unique.insert(command) {
            return Err(format!(
                "bundle receipt {} has invalid command '{command}'",
                path.display()
            ));
        }
        commands.push(command.to_string());
    }
    if !commands.iter().any(|command| command == "acacia") {
        return Err(format!(
            "bundle receipt {} does not own the acacia command",
            path.display()
        ));
    }
    Ok(commands)
}

fn write_json_atomic(path: &Path, value: &Value, token: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("metadata path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("metadata path has no file name: {}", path.display()))?;
    let temporary = parent.join(format!(".{name}.{token}.tmp"));
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|err| format!("serialize {}: {err}", path.display()))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|err| format!("create metadata {}: {err}", temporary.display()))?;
    let result = file
        .write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|err| format!("write metadata {}: {err}", temporary.display()));
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, path).map_err(|err| {
        let _ = fs::remove_file(&temporary);
        format!("activate metadata {}: {err}", path.display())
    })
}

fn valid_selector(selector: &str) -> bool {
    selector.len() <= 128
        && selector
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && selector
            .bytes()
            .skip(1)
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_token(token: &str) -> bool {
    if token.len() > 64 {
        return false;
    }
    let Some((process, timestamp)) = token.split_once('-') else {
        return false;
    };
    !process.is_empty()
        && !timestamp.is_empty()
        && !timestamp.contains('-')
        && process.bytes().all(|byte| byte.is_ascii_digit())
        && timestamp.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn fixture() -> (tempfile::TempDir, BundleLayout, SlotLocations) {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let slot = layout.slot(&BundleId::parse("dev").unwrap());
        (temp, layout, slot)
    }

    #[test]
    fn receipt_and_active_state_round_trip_v1() {
        let (_temp, layout, slot) = fixture();
        let receipt = BundleReceipt {
            id: slot.id.clone(),
            selector: "acacia-core".to_string(),
            platform: InstallPlatform::Ubuntu,
            shape: BundleShape::Tree,
            token: "1-2".to_string(),
            commands: vec!["acacia".to_string()],
        };

        write_receipt_atomic(&slot, &receipt).unwrap();
        write_active_atomic(&layout, &slot.id, &receipt.token).unwrap();

        assert_eq!(read_receipt(&slot).unwrap(), receipt);
        assert_eq!(read_active(&layout).unwrap(), Some(slot.id));
    }

    #[test]
    fn metadata_rejects_unknown_fields_and_slot_mismatch() {
        let (_temp, _layout, slot) = fixture();
        fs::create_dir_all(&slot.slot_dir).unwrap();
        fs::write(
            &slot.receipt_path,
            br#"{"schema":1,"id":"other","selector":"core","platform":"ubuntu","shape":"tree","token":"1-2","commands":["acacia"],"legacy":true}"#,
        )
        .unwrap();
        assert!(read_receipt(&slot)
            .unwrap_err()
            .contains("strict v1 fields"));
    }
}
