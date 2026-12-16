use std::{fmt, io, path::PathBuf};

/// Failure while installing, uninstalling, activating, or inspecting a normal
/// application installation or a named development slot.
#[derive(Debug)]
pub enum InstallError {
    IO {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    IOAction {
        action: &'static str,
        source: io::Error,
    },
    IOLabeled {
        action: &'static str,
        label: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    IOTransfer {
        action: &'static str,
        prep: &'static str,
        first: PathBuf,
        second: PathBuf,
        source: io::Error,
    },
    AcquireLock {
        owner: &'static str,
        path: PathBuf,
        source: acacia_file_lock::TryLockError,
    },
    ParseJson {
        label: &'static str,
        path: Option<PathBuf>,
        source: serde_json::Error,
    },
    SerializeJson {
        path: PathBuf,
        source: serde_json::Error,
    },
    UnknownDevCommand {
        command: String,
    },
    UnknownTargetPlatform {
        value: String,
    },
    SigningIdentityRequiresMacos,
    NotInstalled,
    InvalidBundleId {
        value: String,
    },
    InvalidPrefix {
        reason: &'static str,
        path: Option<PathBuf>,
    },
    MissingDevCommandId {
        command: &'static str,
        exact: bool,
    },
    UnexpectedDevArgument {
        command: &'static str,
        argument: String,
    },
    InstallTargetHostMismatch {
        target: &'static str,
        host: &'static str,
    },
    HomeNotSet,
    UnixPlatformRequired {
        message: &'static str,
    },
    PathNotAbsolute {
        label: &'static str,
        path: PathBuf,
    },
    PathEscapesRoot {
        label: &'static str,
        path: PathBuf,
    },
    PrefixChanged {
        during: &'static str,
        before: PathBuf,
        after: PathBuf,
    },
    PathInsideDevSlot {
        path: PathBuf,
    },
    InvalidPathKind {
        reason: &'static str,
        path: PathBuf,
    },
    PathMissingComponent {
        label: &'static str,
        missing: &'static str,
        path: PathBuf,
    },
    StaleTransactionPath {
        label: &'static str,
        path: PathBuf,
    },
    UnownedApplication,
    ApplicationReceiptMismatch,
    ModifiedDesktopEntry {
        path: PathBuf,
    },
    InvalidApplicationReceipt {
        reason: &'static str,
    },
    MissingStagedArtifact {
        label: &'static str,
        path: PathBuf,
    },
    CommandLinkChanged {
        path: PathBuf,
    },
    DestinationInsideSource {
        destination: PathBuf,
        source_path: PathBuf,
    },
    NugetConfigMissingClosingTag,
    InvalidBundleShape {
        value: String,
    },
    AppShapeRequiresMacos,
    BundleNotInstalled {
        id: String,
    },
    ActiveBundleNotInstalled {
        id: String,
    },
    ActiveBundleMissingReceipt {
        id: String,
    },
    InvalidReceiptCommand {
        is_app: bool,
        path: Option<PathBuf>,
        command: String,
    },
    UnsupportedMetadataSchema {
        label: &'static str,
        path: PathBuf,
    },
    ReceiptIdMismatch {
        receipt_id: String,
        slot_id: String,
    },
    InvalidMetadata {
        path: PathBuf,
        reason: &'static str,
        field: Option<&'static str>,
    },
    UnownedPayload {
        payload: PathBuf,
        reason: &'static str,
    },
    UnownedSlot {
        path: PathBuf,
    },
    BundlePlatformMismatch {
        id: String,
        target_platform: &'static str,
        host_platform: &'static str,
        uninstall_first: bool,
    },
    UnownedCommandSymlink {
        verb: &'static str,
        path: PathBuf,
        target: PathBuf,
    },
    NonSymlinkCommandPath {
        verb: &'static str,
        path: PathBuf,
    },
    ActiveLinkInconsistent {
        path: PathBuf,
    },
    IncompleteLinkRollbackState,
    ConcurrentlyChangedCommand {
        label: &'static str,
        path: PathBuf,
    },
    CannotRestoreNonSymlinkCommand {
        path: PathBuf,
    },
    QuarantineRestoreFailed {
        quarantine: PathBuf,
        source: Box<InstallError>,
    },
    InspectQuarantinedEntry {
        quarantine: PathBuf,
        source: Box<InstallError>,
    },
    OwnershipChangedDuringUninstall {
        source: Box<InstallError>,
        rollback: Option<io::Error>,
    },
    RollbackFailed {
        label: &'static str,
        primary: Box<InstallError>,
        rollback_errors: Vec<InstallError>,
        preserved_dir: Option<PathBuf>,
    },
    MultipleLinkRestoreFailures {
        errors: Vec<InstallError>,
    },
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IO { action, path, source } => write!(f, "{action} {}: {source}", path.display()),
            Self::IOAction { action, source } => write!(f, "{action}: {source}"),
            Self::IOLabeled {
                action,
                label,
                path,
                source,
            } => write!(f, "{action} {label} {}: {source}", path.display()),
            Self::IOTransfer {
                action,
                prep,
                first,
                second,
                source,
            } => write!(f, "{action} {} {prep} {}: {source}", first.display(), second.display()),
            Self::AcquireLock { owner, path, source } => {
                write!(f, "another {owner} owns {}: {source}", path.display())
            }
            Self::ParseJson {
                label,
                path: Some(path),
                source,
            } => write!(f, "{label} {}: {source}", path.display()),
            Self::ParseJson {
                label,
                path: None,
                source,
            } => write!(f, "{label}: {source}"),
            Self::SerializeJson { path, source } => write!(f, "serialize {}: {source}", path.display()),
            Self::UnknownDevCommand { command } => write!(f, "unknown bundle dev command '{command}'"),
            Self::UnknownTargetPlatform { value } => {
                write!(
                    f,
                    "unknown target platform '{value}'; expected fedora, steamos, ubuntu, or macos"
                )
            }
            Self::SigningIdentityRequiresMacos => f.write_str("--signing-identity is only supported on macOS"),
            Self::NotInstalled => f.write_str("Acacia is not installed; run just bundle install first"),
            Self::InvalidBundleId { value } => {
                write!(f, "invalid bundle id '{value}'; expected [a-z0-9][a-z0-9_-]{{0,63}}")
            }
            Self::InvalidPrefix {
                reason,
                path: Some(path),
            } => write!(f, "{reason}, got '{}'", path.display()),
            Self::InvalidPrefix { reason, path: None } => f.write_str(reason),
            Self::MissingDevCommandId { command, exact: true } => {
                write!(f, "bundle dev {command} requires exactly one id")
            }
            Self::MissingDevCommandId { command, exact: false } => write!(f, "bundle dev {command} requires an id"),
            Self::UnexpectedDevArgument {
                command: "list",
                argument,
            } => write!(
                f,
                "bundle dev list accepts no positional arguments; unexpected '{argument}'"
            ),
            Self::UnexpectedDevArgument { command, argument } => {
                write!(f, "unexpected bundle dev {command} argument '{argument}'")
            }
            Self::InstallTargetHostMismatch { target, host } => write!(
                f,
                "install target '{target}' does not match host platform '{host}'; \
                 development installs must target the host"
            ),
            Self::HomeNotSet => f.write_str("HOME is not set; pass --prefix explicitly"),
            Self::UnixPlatformRequired { message } => f.write_str(message),
            Self::PathNotAbsolute { label, path } => {
                write!(f, "{label} must be an absolute path, got '{}'", path.display())
            }
            Self::PathEscapesRoot { label, path } => {
                write!(f, "{label} escapes the filesystem root: {}", path.display())
            }
            Self::PrefixChanged {
                during: "build",
                before,
                after,
            } => write!(
                f,
                "install prefix changed during the build: {} became {}",
                before.display(),
                after.display()
            ),
            Self::PrefixChanged { before, after, .. } => write!(
                f,
                "install prefix changed while preparing the operation: {} now resolves to {}",
                before.display(),
                after.display()
            ),
            Self::PathInsideDevSlot { path } => {
                write!(
                    f,
                    "normal installation cannot modify a development slot: {}",
                    path.display()
                )
            }
            Self::InvalidPathKind { reason, path } => write!(f, "{reason}: {}", path.display()),
            Self::PathMissingComponent { label, missing, path } => {
                write!(f, "{label} has no {missing}: {}", path.display())
            }
            Self::StaleTransactionPath { label, path } => write!(f, "stale {label} exists: {}", path.display()),
            Self::UnownedApplication => {
                f.write_str("refusing to replace or remove an application without an ownership receipt")
            }
            Self::ApplicationReceiptMismatch => {
                f.write_str("installed application does not match its ownership receipt")
            }
            Self::ModifiedDesktopEntry { path } => {
                write!(f, "refusing to overwrite modified desktop entry {}", path.display())
            }
            Self::InvalidApplicationReceipt { reason } => f.write_str(reason),
            Self::MissingStagedArtifact { label, path } => write!(f, "{label} {}", path.display()),
            Self::CommandLinkChanged { path } => {
                write!(
                    f,
                    "refusing to remove {}; it changed during the operation",
                    path.display()
                )
            }
            Self::DestinationInsideSource {
                destination,
                source_path,
            } => write!(
                f,
                "install destination {} is nested inside staged bundle {}",
                destination.display(),
                source_path.display()
            ),
            Self::NugetConfigMissingClosingTag => f.write_str("NuGet.Config is missing a </configuration> closing tag"),
            Self::InvalidBundleShape { value } => write!(f, "invalid development bundle shape '{value}'"),
            Self::AppShapeRequiresMacos => f.write_str("only a macOS bundle may use the app shape"),
            Self::BundleNotInstalled { id } => write!(f, "bundle '{id}' is not installed"),
            Self::ActiveBundleNotInstalled { id } => write!(f, "active bundle '{id}' is not installed"),
            Self::ActiveBundleMissingReceipt { id } => write!(f, "active bundle '{id}' has no installed receipt"),
            Self::InvalidReceiptCommand {
                path: Some(path),
                command,
                ..
            } => write!(f, "bundle receipt {} has invalid command '{command}'", path.display()),
            Self::InvalidReceiptCommand {
                is_app: true,
                path: None,
                command,
            } => write!(f, "application bundle receipt has invalid command '{command}'"),
            Self::InvalidReceiptCommand {
                is_app: false,
                path: None,
                command,
            } => write!(f, "bundle receipt has invalid command '{command}'"),
            Self::UnsupportedMetadataSchema { label, path } => {
                write!(f, "unsupported {label} in {}", path.display())
            }
            Self::ReceiptIdMismatch { receipt_id, slot_id } => {
                write!(f, "bundle receipt id '{receipt_id}' does not match slot '{slot_id}'")
            }
            Self::InvalidMetadata {
                path,
                reason,
                field: Some(field),
            } => write!(f, "metadata {} {reason} '{field}'", path.display()),
            Self::InvalidMetadata {
                path,
                reason,
                field: None,
            } => write!(f, "{reason} {}", path.display()),
            Self::UnownedPayload { payload, reason } => {
                write!(
                    f,
                    "refusing to alter unowned bundle payload {}; {reason}",
                    payload.display()
                )
            }
            Self::UnownedSlot { path } => write!(f, "refusing to replace unowned bundle slot {}", path.display()),
            Self::BundlePlatformMismatch {
                id,
                target_platform,
                host_platform,
                uninstall_first: true,
            } => write!(
                f,
                "bundle '{id}' targets '{target_platform}'; uninstall it before installing for '{host_platform}'"
            ),
            Self::BundlePlatformMismatch {
                id,
                target_platform,
                host_platform,
                uninstall_first: false,
            } => write!(
                f,
                "bundle '{id}' targets '{target_platform}' and cannot be activated on '{host_platform}'"
            ),
            Self::UnownedCommandSymlink { verb, path, target } => write!(
                f,
                "refusing to {verb} unowned command symlink {} -> {}",
                path.display(),
                target.display()
            ),
            Self::NonSymlinkCommandPath { verb, path } => {
                write!(f, "refusing to {verb} non-symlink command path {}", path.display())
            }
            Self::ActiveLinkInconsistent { path } => {
                write!(f, "active command link is inconsistent: {}", path.display())
            }
            Self::IncompleteLinkRollbackState => f.write_str("command link rollback state is incomplete"),
            Self::ConcurrentlyChangedCommand { label, path } => write!(f, "{label} {}", path.display()),
            Self::CannotRestoreNonSymlinkCommand { path } => {
                write!(f, "refusing to alter command path while restoring {}", path.display())
            }
            Self::QuarantineRestoreFailed { quarantine, source } => write!(
                f,
                "concurrently changed command entry preserved at {}; restore failed: {source}",
                quarantine.display()
            ),
            Self::InspectQuarantinedEntry { quarantine, source } => {
                write!(
                    f,
                    "inspect quarantined command entry {}: {source}",
                    quarantine.display()
                )
            }
            Self::OwnershipChangedDuringUninstall {
                source,
                rollback: Some(rollback),
            } => write!(
                f,
                "bundle ownership changed during uninstall: {source}; rollback failed: {rollback}"
            ),
            Self::OwnershipChangedDuringUninstall { source, rollback: None } => {
                write!(f, "bundle ownership changed during uninstall: {source}")
            }
            Self::RollbackFailed {
                label,
                primary,
                rollback_errors,
                preserved_dir,
            } => {
                let joined = rollback_errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                match preserved_dir {
                    Some(dir) => write!(
                        f,
                        "{primary}; {label}: {joined}; recovery files preserved at {}",
                        dir.display()
                    ),
                    None => write!(f, "{primary}; {label}: {joined}"),
                }
            }
            Self::MultipleLinkRestoreFailures { errors } => {
                let joined = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
                f.write_str(&joined)
            }
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::IO { source, .. }
            | Self::IOAction { source, .. }
            | Self::IOLabeled { source, .. }
            | Self::IOTransfer { source, .. } => Some(source),
            Self::AcquireLock { source, .. } => Some(source),
            Self::ParseJson { source, .. } | Self::SerializeJson { source, .. } => Some(source),
            Self::QuarantineRestoreFailed { source, .. }
            | Self::InspectQuarantinedEntry { source, .. }
            | Self::OwnershipChangedDuringUninstall { source, .. } => Some(source.as_ref()),
            Self::RollbackFailed { primary, .. } => Some(primary.as_ref()),
            Self::MultipleLinkRestoreFailures { errors } => {
                errors.first().map(|e| e as &(dyn std::error::Error + 'static))
            }
            _ => None,
        }
    }
}
