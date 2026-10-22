use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

use acacia_file_lock::FileLock;
use acacia_paths::install::{Bundle, Tool};
use serde_json::json;

use crate::dev_install::path_entry_exists as entry_exists;
use crate::{
    dev_install::{
        canonicalize_available_path, validate_managed_directory, validate_stable_prefix,
    },
    target_platform::TargetPlatform,
};

pub(super) struct Layout {
    pub(super) prefix: PathBuf,
    pub(super) payload: PathBuf,
    pub(super) receipt: PathBuf,
    pub(super) desktop: Option<PathBuf>,
    /// Where the CLI is linked for the user's shell, when HOME is known and
    /// can be recorded.
    pub(super) command: Option<PathBuf>,
    pub(super) platform: TargetPlatform,
    lock: PathBuf,
}

impl Layout {
    pub(super) fn resolve(
        prefix: Option<&Path>,
        home: Option<&Path>,
        platform: TargetPlatform,
    ) -> Result<Self, String> {
        let destination = match prefix {
            Some(prefix) => prefix.to_path_buf(),
            None if platform.is_macos() => PathBuf::from("/Applications"),
            None => home
                .ok_or("HOME is not set; pass --prefix explicitly")?
                .join(".local"),
        };
        let prefix = canonicalize_available_path(&destination, "install prefix")?;
        let prefix_text = prefix
            .to_str()
            .ok_or("install prefix must be valid UTF-8")?;
        if prefix_text.chars().any(char::is_control) {
            return Err("install prefix cannot contain control characters".to_string());
        }
        let state = if platform.is_macos() {
            prefix.clone()
        } else {
            prefix.join("share/acacia")
        };
        Ok(Self {
            payload: state.join(if platform.is_macos() {
                "acacia.app"
            } else {
                "application"
            }),
            receipt: state.join(".acacia-application.json"),
            desktop: platform
                .is_linux()
                .then(|| prefix.join("share/applications/acacia.desktop")),
            lock: state.join(".acacia-application.lock"),
            command: home
                .filter(|home| home.to_str().is_some())
                .map(|home| home.join(".local/bin").join(Tool::Cli.file_name())),
            prefix,
            platform,
        })
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        validate_stable_prefix(&self.prefix)?;
        for path in [&self.payload, &self.receipt]
            .into_iter()
            .chain(self.desktop.iter())
        {
            crate::dev_install::validate_outside_dev_slots(path)?;
            for parent in path
                .ancestors()
                .skip(1)
                .take_while(|path| path.starts_with(&self.prefix))
            {
                validate_managed_directory(parent)?;
            }
        }
        Ok(())
    }

    pub(super) fn lock(&self) -> Result<FileLock, String> {
        self.validate()?;
        fs::create_dir_all(self.lock.parent().unwrap())
            .map_err(|err| format!("create application directory: {err}"))?;
        self.validate()?;
        let create = !entry_exists(&self.lock)?;
        if !create {
            regular_file(&self.lock)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        if create {
            options.create_new(true);
        }
        let file = options
            .open(&self.lock)
            .map_err(|err| format!("open {}: {err}", self.lock.display()))?;
        regular_file(&self.lock)?;
        FileLock::try_lock(file).map_err(|err| {
            format!(
                "another application operation owns {}: {err}",
                self.lock.display()
            )
        })
    }

    pub(super) fn installed(&self) -> Result<Option<Receipt>, String> {
        self.validate()?;
        if !entry_exists(&self.receipt)? {
            if entry_exists(&self.payload)?
                || self
                    .desktop
                    .as_ref()
                    .map(|path| entry_exists(path))
                    .transpose()?
                    .unwrap_or(false)
            {
                return Err(
                    "refusing to replace or remove an application without an ownership receipt"
                        .to_string(),
                );
            }
            return Ok(None);
        }
        regular_file(&self.receipt)?;
        let text = fs::read_to_string(&self.receipt)
            .map_err(|err| format!("read {}: {err}", self.receipt.display()))?;
        let receipt = Receipt::parse(&text)?;
        if receipt.identity != directory_identity(&self.payload)? {
            return Err("installed application does not match its ownership receipt".to_string());
        }
        if let Some(path) = &self.desktop {
            if entry_exists(path)? {
                regular_file(path)?;
                let contents = fs::read_to_string(path)
                    .map_err(|err| format!("read {}: {err}", path.display()))?;
                if receipt.desktop.as_deref() != Some(contents.as_str()) {
                    return Err(format!(
                        "refusing to overwrite modified desktop entry {}",
                        path.display()
                    ));
                }
            }
        }
        Ok(Some(receipt))
    }

    /// The engine install rooted at `root`, shaped as this platform stages it.
    pub(super) fn bundle_at(&self, root: &Path) -> Bundle {
        if self.platform.is_macos() {
            Bundle::macos(root.join("Contents"))
        } else {
            Bundle::prefix(root.to_path_buf())
        }
    }

    /// The installed CLI, which the command link points at.
    pub(super) fn command_target(&self) -> PathBuf {
        self.bundle_at(&self.payload).tool(Tool::Cli)
    }

    pub(super) fn desktop_contents(&self) -> Option<String> {
        self.desktop.as_ref().map(|_| {
            let executable = self.bundle_at(&self.payload).tool(Tool::Launcher);
            let quoted = executable.to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('`', "\\`")
                .replace('$', "\\$")
                .replace('%', "%%");
            // Desktop string escapes are decoded before Exec argument quoting.
            let encoded = format!("\"{quoted}\"").replace('\\', "\\\\");
            format!("[Desktop Entry]\nType=Application\nName=Acacia\nExec={encoded}\nTerminal=false\nCategories=Development;\n")
        })
    }
}

pub(super) struct Receipt {
    identity: (u64, u64),
    pub(super) desktop: Option<String>,
    /// The command link this install made.
    pub(super) command: Option<PathBuf>,
}

impl Receipt {
    pub(super) fn for_directory(
        path: &Path,
        desktop: Option<String>,
        command: Option<PathBuf>,
    ) -> Result<Self, String> {
        Ok(Self {
            identity: directory_identity(path)?,
            desktop,
            command,
        })
    }

    pub(super) fn text(&self) -> String {
        json!({"kind": "acacia-application", "device": self.identity.0, "inode": self.identity.1, "desktop": self.desktop, "command": self.command.as_deref().and_then(Path::to_str)}).to_string()
    }

    fn parse(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|err| format!("invalid application receipt: {err}"))?;
        if value["kind"] != "acacia-application" {
            return Err("invalid application ownership receipt".to_string());
        }
        let device = value["device"]
            .as_u64()
            .ok_or("application receipt has no device identity")?;
        let inode = value["inode"]
            .as_u64()
            .ok_or("application receipt has no inode identity")?;
        let desktop = match &value["desktop"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => Some(value.clone()),
            _ => return Err("application receipt has an invalid desktop entry".to_string()),
        };
        let command = match &value["command"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => Some(PathBuf::from(value)),
            _ => return Err("application receipt has an invalid command link".to_string()),
        };
        Ok(Self {
            identity: (device, inode),
            desktop,
            command,
        })
    }
}

fn regular_file(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|err| format!("inspect {}: {err}", path.display()))?;
    if metadata.is_file() && !metadata.file_type().is_symlink() {
        Ok(())
    } else {
        Err(format!(
            "application metadata is not a regular file: {}",
            path.display()
        ))
    }
}

#[cfg(unix)]
fn directory_identity(path: &Path) -> Result<(u64, u64), String> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)
        .map_err(|err| format!("inspect application {}: {err}", path.display()))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "application is not an owned directory: {}",
            path.display()
        ));
    }
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn directory_identity(_path: &Path) -> Result<(u64, u64), String> {
    Err("application installation requires macOS or Linux".to_string())
}
