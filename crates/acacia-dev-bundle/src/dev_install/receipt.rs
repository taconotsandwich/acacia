use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use serde_json::{json, Value};

use super::{InstallLocations, InstallPlatform};

pub(super) const INSTALL_MARKER_FILE: &str = ".acacia-dev-install";
pub(super) const INSTALL_RECEIPT_FILE: &str = "dev-install.json";
pub(super) const COMMANDS: [&str; 3] = ["acacia", "acacia-launcher", "acacia-editor-shell"];
const INSTALL_RECEIPT_SCHEMA: u64 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InstallShape {
    App,
    Tree,
}

impl InstallShape {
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
            other => Err(format!("invalid development install shape '{other}'")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct InstallReceipt {
    pub(super) platform: InstallPlatform,
    pub(super) shape: InstallShape,
    pub(super) token: String,
    pub(super) commands: Vec<String>,
}

impl InstallReceipt {
    pub(super) fn platform(&self) -> InstallPlatform {
        self.platform
    }

    pub(super) fn payload_path<'a>(
        &self,
        locations: &'a InstallLocations,
    ) -> Result<&'a Path, String> {
        match self.shape {
            InstallShape::Tree => Ok(&locations.tree_dir),
            InstallShape::App => locations
                .app_dir
                .as_deref()
                .ok_or_else(|| "recorded macOS application path is unavailable".to_string()),
        }
    }

    pub(super) fn command_target(
        &self,
        locations: &InstallLocations,
        name: &str,
    ) -> Result<PathBuf, String> {
        match self.shape {
            InstallShape::Tree => Ok(locations.tree_dir.join("bin").join(name)),
            InstallShape::App if name == "acacia" => Ok(locations
                .app_dir
                .as_ref()
                .ok_or_else(|| "recorded macOS application path is unavailable".to_string())?
                .join("Contents/MacOS/acacia-cli")),
            InstallShape::App => Err(format!(
                "recorded application install has invalid command '{name}'"
            )),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "schema": INSTALL_RECEIPT_SCHEMA,
            "platform": self.platform.id(),
            "shape": self.shape.id(),
            "token": self.token,
            "commands": self.commands,
        })
    }
}

pub(super) fn read_install_receipt(path: &Path) -> Result<InstallReceipt, String> {
    let text = fs::read_to_string(path).map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            format!(
                "no Acacia development installation receipt at {}",
                path.display()
            )
        } else {
            format!("read installation receipt {}: {err}", path.display())
        }
    })?;
    parse_receipt(&text, path)
}

pub(super) fn read_optional_receipt(path: &Path) -> Result<Option<InstallReceipt>, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse_receipt(&text, path).map(Some),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!(
            "read installation receipt {}: {err}",
            path.display()
        )),
    }
}

fn parse_receipt(text: &str, path: &Path) -> Result<InstallReceipt, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|err| format!("parse installation receipt {}: {err}", path.display()))?;
    if value["schema"].as_u64() != Some(INSTALL_RECEIPT_SCHEMA) {
        return Err(format!(
            "unsupported installation receipt schema in {}",
            path.display()
        ));
    }
    let platform = value["platform"]
        .as_str()
        .ok_or_else(|| format!("installation receipt {} has no platform", path.display()))
        .and_then(InstallPlatform::parse)?;
    let shape = value["shape"]
        .as_str()
        .ok_or_else(|| format!("installation receipt {} has no shape", path.display()))
        .and_then(InstallShape::parse)?;
    if shape == InstallShape::App && !platform.is_macos() {
        return Err("only a macOS development install may use the app shape".to_string());
    }
    let token = value["token"]
        .as_str()
        .ok_or_else(|| format!("installation receipt {} has no token", path.display()))?
        .to_string();
    if !valid_install_token(&token) {
        return Err(format!(
            "installation receipt {} has an invalid token",
            path.display()
        ));
    }
    let command_values = value["commands"]
        .as_array()
        .ok_or_else(|| format!("installation receipt {} has no commands", path.display()))?;
    let mut commands = Vec::with_capacity(command_values.len());
    let mut unique = BTreeSet::new();
    for command in command_values {
        let command = command.as_str().ok_or_else(|| {
            format!(
                "installation receipt {} has a non-string command",
                path.display()
            )
        })?;
        if !COMMANDS.contains(&command) || !unique.insert(command) {
            return Err(format!(
                "installation receipt {} has invalid command '{command}'",
                path.display()
            ));
        }
        commands.push(command.to_string());
    }
    if !commands.iter().any(|command| command == "acacia") {
        return Err(format!(
            "installation receipt {} does not own the acacia command",
            path.display()
        ));
    }
    if shape == InstallShape::App && commands != ["acacia"] {
        return Err(format!(
            "application installation receipt {} has invalid commands",
            path.display()
        ));
    }
    Ok(InstallReceipt {
        platform,
        shape,
        token,
        commands,
    })
}

pub(super) fn write_receipt_atomic(path: &Path, receipt: &InstallReceipt) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("receipt path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    let temporary = parent.join(format!(".dev-install-{}.tmp", receipt.token));
    let bytes = serde_json::to_vec_pretty(&receipt.to_json())
        .map_err(|err| format!("serialize development install receipt: {err}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|err| format!("create receipt {}: {err}", temporary.display()))?;
    let write_result = (|| {
        file.write_all(&bytes)
            .map_err(|err| format!("write receipt {}: {err}", temporary.display()))?;
        file.sync_all()
            .map_err(|err| format!("sync receipt {}: {err}", temporary.display()))
    })();
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, path).map_err(|err| {
        let _ = fs::remove_file(&temporary);
        format!("activate receipt {}: {err}", path.display())
    })
}

fn valid_install_token(token: &str) -> bool {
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
