use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use acacia_file_lock::FileLock;
use acacia_paths::install::{Bundle, Tool};
use serde_json::json;

use crate::{
    InstallError,
    dev_install::{
        canonicalize_available_path, path_entry_exists as entry_exists, remove_dir_if_empty,
        validate_managed_directory, validate_stable_prefix,
    },
    target_platform::{BundleTargetPlatform, TargetPlatform},
};

pub(super) struct Layout {
    pub(super) prefix: PathBuf,
    pub(super) payload: PathBuf,
    pub(super) receipt: PathBuf,
    pub(super) desktop: Option<PathBuf>,
    pub(super) mime: Option<PathBuf>,
    /// Where the CLI is linked for the user's shell, when HOME is known and
    /// can be recorded.
    pub(super) command: Option<PathBuf>,
    /// User-level NuGet configuration and package cache under HOME, when known.
    pub(super) nuget_config: Option<PathBuf>,
    pub(super) nuget_packages: Option<PathBuf>,
    /// Where the installed engine keeps its caches, when it has a folder of
    /// its own beside the payload for them (`Bundle::cache_dir`).
    pub(super) cache: Option<PathBuf>,
    pub(super) platform: TargetPlatform,
    lock: PathBuf,
}

impl Layout {
    pub(super) fn resolve(
        prefix: Option<&Path>,
        home: Option<&Path>,
        platform: TargetPlatform,
    ) -> Result<Self, InstallError> {
        let destination = match prefix {
            Some(prefix) => prefix.to_path_buf(),
            None if platform.is_macos() => PathBuf::from("/Applications"),
            None => home.ok_or(InstallError::HomeNotSet)?.join(".local"),
        };
        let prefix = canonicalize_available_path(&destination, "install prefix")?;
        let prefix_text = prefix.to_str().ok_or(InstallError::InvalidPrefix {
            reason: "install prefix must be valid UTF-8",
            path: None,
        })?;
        if prefix_text.chars().any(char::is_control) {
            return Err(InstallError::InvalidPrefix {
                reason: "install prefix cannot contain control characters",
                path: None,
            });
        }
        let state = if platform.is_macos() {
            prefix.clone()
        } else {
            prefix.join("share/acacia")
        };
        let payload = state.join(if platform.is_macos() {
            "acacia.app"
        } else {
            "application"
        });
        Ok(Self {
            cache: bundle_at(platform, &payload).cache_dir(),
            payload,
            receipt: state.join(".acacia-application.json"),
            desktop: platform
                .is_linux()
                .then(|| prefix.join("share/applications/acacia.desktop")),
            mime: platform
                .is_linux()
                .then(|| prefix.join("share/mime/packages/acacia.xml")),
            lock: state.join(".acacia-application.lock"),
            command: home
                .filter(|home| home.to_str().is_some())
                .map(|home| home.join(".local/bin").join(Tool::Cli.file_name())),
            nuget_config: home.map(crate::nuget_source::user_nuget_config_path),
            nuget_packages: home.map(crate::nuget_source::user_nuget_packages_dir),
            prefix,
            platform,
        })
    }

    pub(super) fn validate(&self) -> Result<(), InstallError> {
        validate_stable_prefix(&self.prefix)?;
        for path in [&self.payload, &self.receipt]
            .into_iter()
            .chain(&self.desktop)
            .chain(&self.mime)
            .chain(&self.cache)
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

    pub(super) fn lock(&self) -> Result<FileLock, InstallError> {
        self.validate()?;
        fs::create_dir_all(self.lock.parent().unwrap()).map_err(|source| InstallError::IOAction {
            action: "create application directory",
            source,
        })?;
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
        let file = options.open(&self.lock).map_err(|source| InstallError::IO {
            action: "open",
            path: self.lock.clone(),
            source,
        })?;
        regular_file(&self.lock)?;
        let lock = FileLock::try_lock(file).map_err(|source| InstallError::AcquireLock {
            owner: "application operation",
            path: self.lock.clone(),
            source,
        })?;
        let named = has_name(lock.file()).map_err(|source| InstallError::IO {
            action: "inspect",
            path: self.lock.clone(),
            source,
        })?;
        // An uninstall that ends between the open and the lock removes the
        // file, and the next operation would lock another one of that name.
        if named { Ok(lock) } else { self.lock() }
    }

    /// Ends an uninstall, which leaves neither `lock` nor, where the folder
    /// around it is the engine's own, that folder once it is empty.
    pub(super) fn remove_lock(&self, lock: FileLock) -> Result<(), InstallError> {
        fs::remove_file(&self.lock).map_err(|source| InstallError::IO {
            action: "remove",
            path: self.lock.clone(),
            source,
        })?;
        drop(lock);
        if self.platform.is_macos() {
            return Ok(());
        }
        remove_dir_if_empty(self.lock.parent().unwrap())
    }

    pub(super) fn installed(&self) -> Result<Option<Receipt>, InstallError> {
        self.validate()?;
        if !entry_exists(&self.receipt)? {
            if entry_exists(&self.payload)?
                || self
                    .desktop
                    .as_ref()
                    .map(|path| entry_exists(path))
                    .transpose()?
                    .unwrap_or(false)
                || self
                    .mime
                    .as_ref()
                    .map(|path| entry_exists(path))
                    .transpose()?
                    .unwrap_or(false)
            {
                return Err(InstallError::UnownedApplication);
            }
            return Ok(None);
        }
        regular_file(&self.receipt)?;
        let text = fs::read_to_string(&self.receipt).map_err(|source| InstallError::IO {
            action: "read",
            path: self.receipt.clone(),
            source,
        })?;
        let receipt = Receipt::parse(&text)?;
        if receipt.identity != directory_identity(&self.payload)? {
            return Err(InstallError::ApplicationReceiptMismatch);
        }
        if let Some(path) = &self.desktop
            && entry_exists(path)?
        {
            regular_file(path)?;
            let contents = fs::read_to_string(path).map_err(|source| InstallError::IO {
                action: "read",
                path: path.clone(),
                source,
            })?;
            if receipt.desktop.as_deref() != Some(contents.as_str()) {
                return Err(InstallError::ModifiedDesktopEntry { path: path.clone() });
            }
        }
        Ok(Some(receipt))
    }

    /// The engine install rooted at `root`, shaped as this platform stages it.
    pub(super) fn bundle_at(&self, root: &Path) -> Bundle {
        bundle_at(self.platform, root)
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
            format!(
                "[Desktop Entry]\nType=Application\nName=Acacia\nExec={encoded} %f\nTerminal=false\nCategories=Development;\nMimeType=application/x-acacia-project;\n"
            )
        })
    }

    pub(super) fn mime_contents(&self) -> Option<String> {
        self.mime.as_ref().map(|_| {
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
                "  <mime-type type=\"application/x-acacia-project\">\n",
                "    <comment>Acacia Project</comment>\n",
                "    <sub-class-of type=\"text/plain\"/>\n",
                "    <glob pattern=\"*.acaprj\"/>\n",
                "  </mime-type>\n",
                "</mime-info>\n",
            )
            .to_string()
        })
    }
}

fn bundle_at(platform: TargetPlatform, root: &Path) -> Bundle {
    if platform.is_macos() {
        Bundle::macos(root.join("Contents"))
    } else {
        Bundle::prefix(root.to_path_buf())
    }
}

pub(super) struct Receipt {
    identity: u64,
    pub(super) desktop: Option<String>,
    pub(super) mime: Option<String>,
    /// The command link this install made.
    pub(super) command: Option<PathBuf>,
}

impl Receipt {
    pub(super) fn for_directory(
        path: &Path,
        desktop: Option<String>,
        mime: Option<String>,
        command: Option<PathBuf>,
    ) -> Result<Self, InstallError> {
        Ok(Self {
            identity: directory_identity(path)?,
            desktop,
            mime,
            command,
        })
    }

    pub(super) fn text(&self) -> String {
        json!({
            "kind": "acacia-application",
            "inode": self.identity,
            "desktop": self.desktop,
            "mime": self.mime,
            "command": self.command.as_deref().and_then(Path::to_str),
        })
        .to_string()
    }

    fn parse(text: &str) -> Result<Self, InstallError> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|source| InstallError::ParseJson {
            label: "invalid application receipt",
            path: None,
            source,
        })?;
        if value["kind"] != "acacia-application" {
            return Err(InstallError::InvalidApplicationReceipt {
                reason: "invalid application ownership receipt",
            });
        }
        let identity = value["inode"].as_u64().ok_or(InstallError::InvalidApplicationReceipt {
            reason: "application receipt has no inode identity",
        })?;
        let desktop = match &value["desktop"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => Some(value.clone()),
            _ => {
                return Err(InstallError::InvalidApplicationReceipt {
                    reason: "application receipt has an invalid desktop entry",
                });
            }
        };
        let mime = match value.get("mime") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(value)) => Some(value.clone()),
            Some(_) => {
                return Err(InstallError::InvalidApplicationReceipt {
                    reason: "application receipt has an invalid MIME package entry",
                });
            }
        };
        let command = match &value["command"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(value) => Some(PathBuf::from(value)),
            _ => {
                return Err(InstallError::InvalidApplicationReceipt {
                    reason: "application receipt has an invalid command link",
                });
            }
        };
        Ok(Self {
            identity,
            desktop,
            mime,
            command,
        })
    }
}

fn regular_file(path: &Path) -> Result<(), InstallError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| InstallError::IO {
        action: "inspect",
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.is_file() && !metadata.file_type().is_symlink() {
        Ok(())
    } else {
        Err(InstallError::InvalidPathKind {
            reason: "application metadata is not a regular file",
            path: path.to_path_buf(),
        })
    }
}

/// Whether an open file still has a name in some directory.
#[cfg(unix)]
pub(super) fn has_name(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink() > 0)
}

#[cfg(not(unix))]
pub(super) fn has_name(_file: &File) -> io::Result<bool> {
    Ok(true)
}

/// The directory's inode. The device number stays out of it: macOS renumbers
/// devices across reboots, which would disown an untouched application.
#[cfg(unix)]
fn directory_identity(path: &Path) -> Result<u64, InstallError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path).map_err(|source| InstallError::IO {
        action: "inspect application",
        path: path.to_path_buf(),
        source,
    })?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(InstallError::InvalidPathKind {
            reason: "application is not an owned directory",
            path: path.to_path_buf(),
        });
    }
    Ok(metadata.ino())
}

#[cfg(not(unix))]
fn directory_identity(_path: &Path) -> Result<u64, InstallError> {
    Err(InstallError::UnixPlatformRequired {
        message: "application installation requires macOS or Linux",
    })
}
