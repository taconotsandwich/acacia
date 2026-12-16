use crate::{InstallError, target_platform::BundleTargetPlatform};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use acacia_paths::install::{Bundle, Tool};
use serde_json::{Map, Value, json};

use super::{
    InstallPlatform,
    bundle_id::BundleId,
    layout::{BundleLayout, SlotLocations},
};

pub(super) const BUNDLE_OWNER_FILE: &str = ".acacia-dev-bundle-owner";
pub(super) const COMMANDS: [&str; 3] = ["acacia", "acacia-launcher-app", "acacia-editor-app"];

fn command_tool(name: &str) -> Option<Tool> {
    match name {
        "acacia" => Some(Tool::Cli),
        "acacia-launcher-app" => Some(Tool::Launcher),
        "acacia-editor-app" => Some(Tool::Editor),
        _ => None,
    }
}
const ACTIVE_SCHEMA: u64 = 0;
const RECEIPT_SCHEMA: u64 = 0;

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

    fn parse(value: &str) -> Result<Self, InstallError> {
        match value {
            "app" => Ok(Self::App),
            "tree" => Ok(Self::Tree),
            other => Err(InstallError::InvalidBundleShape {
                value: other.to_owned(),
            }),
        }
    }

    /// Where a payload of this shape keeps its ownership marker. An
    /// application keeps it among its resources, under its seal: codesign
    /// rejects any file at the root of a bundle.
    pub(super) fn owner_marker(self, payload: &Path) -> PathBuf {
        match self {
            Self::App => payload.join("Contents/Resources").join(BUNDLE_OWNER_FILE),
            Self::Tree => payload.join(BUNDLE_OWNER_FILE),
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
    pub(super) fn bundle(&self, slot: &SlotLocations) -> Bundle {
        match self.shape {
            BundleShape::App => Bundle::macos(slot.payload_dir.join("Contents")),
            BundleShape::Tree => Bundle::prefix(slot.payload_dir.clone()),
        }
    }

    pub(super) fn command_target(&self, slot: &SlotLocations, name: &str) -> Result<PathBuf, InstallError> {
        let tool = command_tool(name);
        match (self.shape, tool) {
            (BundleShape::Tree, Some(tool)) => Ok(Bundle::prefix(slot.payload_dir.clone()).tool(tool)),
            (BundleShape::App, Some(Tool::Cli)) => Ok(Bundle::macos(slot.payload_dir.join("Contents")).tool(Tool::Cli)),
            (BundleShape::Tree, _) => Err(InstallError::InvalidReceiptCommand {
                is_app: false,
                path: None,
                command: name.to_owned(),
            }),
            (BundleShape::App, _) => Err(InstallError::InvalidReceiptCommand {
                is_app: true,
                path: None,
                command: name.to_owned(),
            }),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "schema": RECEIPT_SCHEMA,
            "id": self.id.as_str(),
            "selector": self.selector,
            "platform": self.platform.id(),
            "shape": self.shape.id(),
            "token": self.token,
            "commands": self.commands,
        })
    }
}

pub(super) fn read_receipt(slot: &SlotLocations) -> Result<BundleReceipt, InstallError> {
    let text = fs::read_to_string(&slot.receipt_path).map_err(|source| {
        if source.kind() == ErrorKind::NotFound {
            InstallError::BundleNotInstalled {
                id: slot.id.to_string(),
            }
        } else {
            InstallError::IO {
                action: "read bundle receipt",
                path: slot.receipt_path.clone(),
                source,
            }
        }
    })?;
    parse_receipt(&text, slot)
}

pub(super) fn read_optional_receipt(slot: &SlotLocations) -> Result<Option<BundleReceipt>, InstallError> {
    match fs::read_to_string(&slot.receipt_path) {
        Ok(text) => parse_receipt(&text, slot).map(Some),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(source) => Err(InstallError::IO {
            action: "read bundle receipt",
            path: slot.receipt_path.clone(),
            source,
        }),
    }
}

fn parse_receipt(text: &str, slot: &SlotLocations) -> Result<BundleReceipt, InstallError> {
    let value: Value = serde_json::from_str(text).map_err(|source| InstallError::ParseJson {
        label: "parse bundle receipt",
        path: Some(slot.receipt_path.clone()),
        source,
    })?;
    let object = exact_object(
        &value,
        &["commands", "id", "platform", "schema", "selector", "shape", "token"],
        &slot.receipt_path,
    )?;
    if object.get("schema").and_then(Value::as_u64) != Some(RECEIPT_SCHEMA) {
        return Err(InstallError::UnsupportedMetadataSchema {
            label: "bundle receipt schema",
            path: slot.receipt_path.clone(),
        });
    }
    let id = string_field(object, "id", &slot.receipt_path).and_then(BundleId::parse)?;
    if id != slot.id {
        return Err(InstallError::ReceiptIdMismatch {
            receipt_id: id.to_string(),
            slot_id: slot.id.to_string(),
        });
    }
    let selector = string_field(object, "selector", &slot.receipt_path)?.to_string();
    let platform = InstallPlatform::parse(string_field(object, "platform", &slot.receipt_path)?)?;
    let shape = BundleShape::parse(string_field(object, "shape", &slot.receipt_path)?)?;
    if shape == BundleShape::App && !platform.is_macos() {
        return Err(InstallError::AppShapeRequiresMacos);
    }
    let token = string_field(object, "token", &slot.receipt_path)?.to_string();
    if !valid_token(&token) {
        return Err(InstallError::InvalidMetadata {
            path: slot.receipt_path.clone(),
            reason: "bundle receipt has an invalid token:",
            field: None,
        });
    }
    let commands = parse_commands(object, &slot.receipt_path)?;
    if shape == BundleShape::App && commands != ["acacia"] {
        return Err(InstallError::InvalidMetadata {
            path: slot.receipt_path.clone(),
            reason: "application bundle receipt has invalid commands:",
            field: None,
        });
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

pub(super) fn write_receipt_atomic(slot: &SlotLocations, receipt: &BundleReceipt) -> Result<(), InstallError> {
    write_json_atomic(&slot.receipt_path, &receipt.to_json(), &receipt.token)
}

pub(super) fn read_active(layout: &BundleLayout) -> Result<Option<BundleId>, InstallError> {
    let text = match fs::read_to_string(&layout.active_path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(InstallError::IO {
                action: "read active bundle state",
                path: layout.active_path.clone(),
                source,
            });
        }
    };
    let value: Value = serde_json::from_str(&text).map_err(|source| InstallError::ParseJson {
        label: "parse active bundle state",
        path: Some(layout.active_path.clone()),
        source,
    })?;
    let object = exact_object(&value, &["id", "schema"], &layout.active_path)?;
    if object.get("schema").and_then(Value::as_u64) != Some(ACTIVE_SCHEMA) {
        return Err(InstallError::UnsupportedMetadataSchema {
            label: "active bundle schema",
            path: layout.active_path.clone(),
        });
    }
    string_field(object, "id", &layout.active_path)
        .and_then(BundleId::parse)
        .map(Some)
}

pub(super) fn write_active_atomic(layout: &BundleLayout, id: &BundleId, token: &str) -> Result<(), InstallError> {
    write_json_atomic(
        &layout.active_path,
        &json!({"schema": ACTIVE_SCHEMA, "id": id.as_str()}),
        token,
    )
}

fn exact_object<'a>(value: &'a Value, fields: &[&str], path: &Path) -> Result<&'a Map<String, Value>, InstallError> {
    let object = value.as_object().ok_or_else(|| InstallError::InvalidMetadata {
        path: path.to_path_buf(),
        reason: "metadata is not an object:",
        field: None,
    })?;
    let actual = object.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = fields.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(InstallError::InvalidMetadata {
            path: path.to_path_buf(),
            reason: "metadata does not match the expected fields:",
            field: None,
        });
    }
    Ok(object)
}

fn string_field<'a>(object: &'a Map<String, Value>, name: &'static str, path: &Path) -> Result<&'a str, InstallError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| InstallError::InvalidMetadata {
            path: path.to_path_buf(),
            reason: "has no string field",
            field: Some(name),
        })
}

fn parse_commands(object: &Map<String, Value>, path: &Path) -> Result<Vec<String>, InstallError> {
    let values = object
        .get("commands")
        .and_then(Value::as_array)
        .ok_or_else(|| InstallError::InvalidMetadata {
            path: path.to_path_buf(),
            reason: "bundle receipt has no commands:",
            field: None,
        })?;
    let mut commands = Vec::with_capacity(values.len());
    let mut unique = BTreeSet::new();
    for value in values {
        let command = value.as_str().ok_or_else(|| InstallError::InvalidMetadata {
            path: path.to_path_buf(),
            reason: "bundle receipt has a non-string command:",
            field: None,
        })?;
        if !COMMANDS.contains(&command) || !unique.insert(command) {
            return Err(InstallError::InvalidReceiptCommand {
                is_app: false,
                path: Some(path.to_path_buf()),
                command: command.to_owned(),
            });
        }
        commands.push(command.to_string());
    }
    if !commands.iter().any(|command| command == "acacia") {
        return Err(InstallError::InvalidMetadata {
            path: path.to_path_buf(),
            reason: "bundle receipt does not own the acacia command:",
            field: None,
        });
    }
    Ok(commands)
}

fn write_json_atomic(path: &Path, value: &Value, token: &str) -> Result<(), InstallError> {
    let parent = path.parent().ok_or_else(|| InstallError::PathMissingComponent {
        label: "metadata path",
        missing: "parent",
        path: path.to_path_buf(),
    })?;
    fs::create_dir_all(parent).map_err(|source| InstallError::IO {
        action: "create",
        path: parent.to_path_buf(),
        source,
    })?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| InstallError::PathMissingComponent {
            label: "metadata path",
            missing: "file name",
            path: path.to_path_buf(),
        })?;
    let temporary = parent.join(format!(".{name}.{token}.tmp"));
    let bytes = serde_json::to_vec_pretty(value).map_err(|source| InstallError::SerializeJson {
        path: path.to_path_buf(),
        source,
    })?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|source| InstallError::IO {
            action: "create metadata",
            path: temporary.clone(),
            source,
        })?;
    let result = file
        .write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|source| InstallError::IO {
            action: "write metadata",
            path: temporary.clone(),
            source,
        });
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, path).map_err(|source| {
        let _ = fs::remove_file(&temporary);
        InstallError::IO {
            action: "activate metadata",
            path: path.to_path_buf(),
            source,
        }
    })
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
#[path = "../tests/dev_install/metadata/mod.rs"]
mod tests;
