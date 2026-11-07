use std::path::{Path, PathBuf};
use std::{
    fs::File,
    io::{self, Read, Seek as _, SeekFrom, Write},
};

use acacia_asset::{Sha256Digest, hash_bytes};
use sha2::{Digest as _, Sha256};

pub(crate) mod capture;
mod error;

use capture::{
    CapturedExecutable, permission_identity, platform_file_identity, same_file_identity,
    stable_metadata,
};
use capture::{MAX_EXECUTABLE_BYTES, PermissionIdentity, PlatformFileIdentity, capture_executable};
pub(crate) use error::ExecutableArtifactError;
use error::{prepare_host_destination, validate_hosted_path};

#[cfg(test)]
static TEST_EXECUTABLE_ENVIRONMENT_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

/// Serialize every test that reads or writes the executable environment.
///
/// The variables are process-global, so a test module that guarded them with a
/// mutex of its own would still race the other modules. The lock protects no
/// data of its own, which is why a poisoned lock is taken rather than unwrapped:
/// one panicking test would otherwise fail every later test that touches the
/// environment, hiding the failure that actually mattered.
#[cfg(test)]
pub(crate) fn lock_test_environment() -> std::sync::MutexGuard<'static, ()> {
    TEST_EXECUTABLE_ENVIRONMENT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Fail a test that reads the executable environment without
/// [`lock_test_environment`]. A free lock proves the omission, so a serial run
/// catches every such test; a lock another test holds proves nothing.
#[cfg(test)]
fn assert_test_environment_locked(variable: &str) {
    let held = matches!(
        TEST_EXECUTABLE_ENVIRONMENT_LOCK.try_lock(),
        Err(std::sync::TryLockError::WouldBlock)
    );
    assert!(held, "test read {variable} without lock_test_environment()");
}

impl std::error::Error for ExecutableArtifactError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExecutableRole {
    AcaciaCli,
    AcceptanceTest,
    Dotnet,
    ImportWorker,
    EditorUiDriver,
    WasmBindgen,
    TargetDeviceRunner,
}

impl ExecutableRole {
    pub(crate) const fn environment_variable(self) -> &'static str {
        match self {
            Self::AcaciaCli => "ACACIA_ACCEPTANCE_ACACIA_PATH",
            Self::AcceptanceTest => "ACACIA_ACCEPTANCE_TEST_PATH",
            Self::Dotnet => "DOTNET_HOST_PATH",
            Self::ImportWorker => "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
            Self::EditorUiDriver => "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
            Self::WasmBindgen => "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH",
            Self::TargetDeviceRunner => "ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH",
        }
    }

    pub(crate) fn file_name(self) -> String {
        match self {
            Self::AcaciaCli => format!("acacia{}", std::env::consts::EXE_SUFFIX),
            Self::AcceptanceTest => {
                format!("acacia-acceptance-test{}", std::env::consts::EXE_SUFFIX)
            }
            Self::Dotnet => format!("dotnet{}", std::env::consts::EXE_SUFFIX),
            Self::ImportWorker => {
                format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX)
            }
            Self::EditorUiDriver => {
                format!("hierarchy-driver{}", std::env::consts::EXE_SUFFIX)
            }
            Self::WasmBindgen => format!("wasm-bindgen{}", std::env::consts::EXE_SUFFIX),
            Self::TargetDeviceRunner => {
                format!(
                    "acacia-target-device-runner{}",
                    std::env::consts::EXE_SUFFIX
                )
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExecutableFileIdentity {
    canonical_path: PathBuf,
    sha256: Sha256Digest,
    byte_length: u64,
    platform_identity: Option<PlatformFileIdentity>,
    permission_identity: Option<PermissionIdentity>,
}

impl ExecutableFileIdentity {
    pub(crate) fn from_observed_bytes(
        canonical_path: PathBuf,
        bytes: &[u8],
    ) -> Result<Self, String> {
        if !canonical_path.is_absolute() {
            return Err(format!(
                "executable identity path `{}` is not absolute",
                canonical_path.display()
            ));
        }
        if bytes.is_empty() {
            return Err(format!(
                "executable identity path `{}` is empty",
                canonical_path.display()
            ));
        }
        if bytes.len() as u64 > MAX_EXECUTABLE_BYTES {
            return Err(format!(
                "executable identity path `{}` exceeds the {MAX_EXECUTABLE_BYTES}-byte limit",
                canonical_path.display()
            ));
        }
        Ok(Self {
            canonical_path,
            sha256: hash_bytes(bytes),
            byte_length: bytes.len() as u64,
            platform_identity: None,
            permission_identity: None,
        })
    }

    pub(crate) fn capture(candidate: PathBuf) -> Result<Self, String> {
        capture_executable(candidate)
            .map(|captured| captured.identity)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn validate_unchanged(&self) -> Result<(), String> {
        let observed = Self::capture(self.canonical_path.clone())?;
        if observed == *self {
            Ok(())
        } else {
            Err(format!(
                "executable `{}` changed: expected {} bytes {}, identity {:?}, permissions {:?}; \
                 observed {} bytes {}, identity {:?}, permissions {:?}",
                self.canonical_path.display(),
                self.byte_length,
                self.sha256,
                self.platform_identity,
                self.permission_identity,
                observed.byte_length,
                observed.sha256,
                observed.platform_identity,
                observed.permission_identity
            ))
        }
    }

    pub(crate) fn validate_expected_content(
        &self,
        label: &str,
        expected_byte_length: u64,
        expected_sha256: &Sha256Digest,
    ) -> Result<(), String> {
        if self.byte_length == expected_byte_length && &self.sha256 == expected_sha256 {
            Ok(())
        } else {
            Err(format!(
                "{label} `{}` does not match its build-time identity: expected {} bytes {}, observed {} bytes {}",
                self.canonical_path.display(),
                expected_byte_length,
                expected_sha256,
                self.byte_length,
                self.sha256
            ))
        }
    }

    #[cfg(test)]
    pub(crate) fn copy_into(&self, destination: &Path) -> Result<Self, String> {
        let mut source = capture_executable(self.canonical_path.clone())
            .map_err(|error| format!("recapture executable before isolated copy: {error}"))?;
        if source.identity != *self {
            return Err(format!(
                "executable `{}` changed before isolated copy",
                self.canonical_path.display()
            ));
        }
        let directory = destination.parent().ok_or_else(|| {
            format!(
                "isolated executable destination `{}` has no parent directory",
                destination.display()
            )
        })?;
        let prepared = prepare_host_destination(directory, destination).map_err(|error| {
            format!(
                "prepare isolated host for executable `{}`: {error}",
                self.canonical_path.display()
            )
        })?;
        let pending = copy_file_create_new(&mut source, prepared).map_err(|error| {
            format!(
                "copy executable `{}` to isolated host `{}`: {error}",
                self.canonical_path.display(),
                destination.display()
            )
        })?;
        pending.identity().validate_same_artifact(self)?;
        let canonical_path =
            validate_hosted_path(&pending.prepared, &pending.hosted).map_err(|error| {
                format!(
                    "validate isolated host for executable `{}`: {error}",
                    self.canonical_path.display(),
                )
            })?;
        let hosted = pending.identity_with_path(canonical_path);
        hosted.validate_same_artifact(self)?;
        pending.commit();
        Ok(hosted)
    }

    #[cfg(test)]
    pub(crate) fn validate_same_bytes(&self, retained: &Self) -> Result<(), String> {
        if self.byte_length == retained.byte_length && self.sha256 == retained.sha256 {
            Ok(())
        } else {
            Err(format!(
                "isolated executable `{}` differs from retained executable `{}`: expected {} \
                 bytes {}, observed {} bytes {}",
                self.canonical_path.display(),
                retained.canonical_path.display(),
                retained.byte_length,
                retained.sha256,
                self.byte_length,
                self.sha256
            ))
        }
    }

    #[cfg(test)]
    fn validate_same_artifact(&self, retained: &Self) -> Result<(), String> {
        self.validate_same_bytes(retained)?;
        if self.permission_identity == retained.permission_identity {
            Ok(())
        } else {
            Err(format!(
                "isolated executable `{}` permissions differ from retained executable `{}`",
                self.canonical_path.display(),
                retained.canonical_path.display()
            ))
        }
    }

    pub(crate) fn canonical_path(&self) -> &Path {
        &self.canonical_path
    }

    fn same_artifact_content(&self, retained: &Self) -> bool {
        self.byte_length == retained.byte_length
            && self.sha256 == retained.sha256
            && self.permission_identity == retained.permission_identity
    }
}

pub(crate) fn executable_identity_token(
    executables: &[(&str, &ExecutableFileIdentity)],
) -> Result<String, String> {
    let mut projection = Vec::new();
    for (label, executable) in executables {
        let path = executable.canonical_path.to_str().ok_or_else(|| {
            format!(
                "{label} executable path `{}` is not UTF-8",
                executable.canonical_path.display()
            )
        })?;
        let byte_length = executable.byte_length.to_string();
        let digest = executable.sha256.to_string();
        let platform_identity = executable
            .platform_identity
            .map_or_else(|| "unobserved".to_owned(), PlatformFileIdentity::token);
        let permission_identity = executable
            .permission_identity
            .map_or_else(|| "unobserved".to_owned(), PermissionIdentity::token);
        for field in [
            label.as_bytes(),
            path.as_bytes(),
            byte_length.as_bytes(),
            digest.as_bytes(),
            platform_identity.as_bytes(),
            permission_identity.as_bytes(),
        ] {
            projection.extend_from_slice(&(field.len() as u64).to_le_bytes());
            projection.extend_from_slice(field);
        }
    }
    Ok(hash_bytes(&projection).to_string())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequiredExecutableArtifact {
    role: ExecutableRole,
    identity: ExecutableFileIdentity,
}

impl RequiredExecutableArtifact {
    pub(crate) fn from_environment(role: ExecutableRole) -> Result<Self, ExecutableArtifactError> {
        let variable = role.environment_variable();
        #[cfg(test)]
        assert_test_environment_locked(variable);
        let value = std::env::var_os(variable)
            .ok_or(ExecutableArtifactError::EnvironmentMissing { role, variable })?;
        Self::capture(role, PathBuf::from(value))
    }

    pub(crate) fn capture(
        role: ExecutableRole,
        candidate: PathBuf,
    ) -> Result<Self, ExecutableArtifactError> {
        let captured = capture_executable(candidate).map_err(|error| error.with_role(role))?;
        let canonical_path = captured.identity.canonical_path.clone();
        if canonical_path.file_name().and_then(|name| name.to_str())
            != Some(role.file_name().as_str())
        {
            return Err(ExecutableArtifactError::WrongFileName {
                role,
                canonical_path,
                expected: role.file_name(),
            });
        }
        Ok(Self {
            role,
            identity: captured.identity,
        })
    }

    pub(crate) fn validate_unchanged(&self) -> Result<(), ExecutableArtifactError> {
        let observed = Self::capture(self.role, self.identity.canonical_path.clone())?;
        if observed == *self {
            Ok(())
        } else {
            Err(ExecutableArtifactError::Changed {
                expected: Box::new(self.clone()),
                observed: Box::new(observed),
            })
        }
    }

    pub(crate) fn canonical_path(&self) -> &Path {
        &self.identity.canonical_path
    }

    pub(crate) const fn sha256(&self) -> &Sha256Digest {
        &self.identity.sha256
    }

    pub(crate) const fn byte_length(&self) -> u64 {
        self.identity.byte_length
    }

    pub(crate) fn copy_into(
        &self,
        directory: &Path,
    ) -> Result<HostedExecutableArtifact, ExecutableArtifactError> {
        let destination = directory.join(self.role.file_name());
        let mut source = capture_executable(self.identity.canonical_path.clone())
            .map_err(|error| error.with_role(self.role))?;
        if source.identity != self.identity {
            return Err(ExecutableArtifactError::Changed {
                expected: Box::new(self.clone()),
                observed: Box::new(Self {
                    role: self.role,
                    identity: source.identity,
                }),
            });
        }
        let prepared = prepare_host_destination(directory, &destination).map_err(|source| {
            ExecutableArtifactError::HostIsolation {
                role: self.role,
                source,
            }
        })?;
        let pending = copy_file_create_new(&mut source, prepared).map_err(|source| {
            ExecutableArtifactError::Copy {
                role: self.role,
                source_path: self.identity.canonical_path.clone(),
                destination: destination.clone(),
                source,
            }
        })?;
        let readback = pending.required_artifact(self.role);
        if !readback.identity.same_artifact_content(&self.identity) {
            return Err(ExecutableArtifactError::CopyMismatch {
                expected: Box::new(self.clone()),
                observed: Box::new(readback),
            });
        }
        let canonical_path =
            validate_hosted_path(&pending.prepared, &pending.hosted).map_err(|source| {
                ExecutableArtifactError::HostIsolation {
                    role: self.role,
                    source,
                }
            })?;
        let hosted = Self {
            role: self.role,
            identity: pending.identity_with_path(canonical_path),
        };
        if !hosted.identity.same_artifact_content(&self.identity) {
            return Err(ExecutableArtifactError::CopyMismatch {
                expected: Box::new(self.clone()),
                observed: Box::new(hosted),
            });
        }
        pending.commit();
        Ok(HostedExecutableArtifact { artifact: hosted })
    }
}

struct PendingHostedCopy {
    prepared: error::PreparedHostDestination,
    hosted: File,
    identity: Option<ExecutableFileIdentity>,
    committed: bool,
}

impl PendingHostedCopy {
    fn identity(&self) -> &ExecutableFileIdentity {
        self.identity
            .as_ref()
            .expect("pending hosted copy was fully read back")
    }

    fn identity_with_path(&self, canonical_path: PathBuf) -> ExecutableFileIdentity {
        let mut identity = self.identity().clone();
        identity.canonical_path = canonical_path;
        identity
    }

    fn required_artifact(&self, role: ExecutableRole) -> RequiredExecutableArtifact {
        RequiredExecutableArtifact {
            role,
            identity: self.identity().clone(),
        }
    }

    fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for PendingHostedCopy {
    fn drop(&mut self) {
        if !self.committed {
            self.prepared.remove_created_file_if_same(&self.hosted);
        }
    }
}

fn copy_file_create_new(
    source: &mut CapturedExecutable,
    prepared: error::PreparedHostDestination,
) -> io::Result<PendingHostedCopy> {
    let hosted = prepared.create_new_file()?;
    let mut pending = PendingHostedCopy {
        prepared,
        hosted,
        identity: None,
        committed: false,
    };
    source.file.seek(SeekFrom::Start(0))?;
    let copied = copy_and_hash_bounded(&mut source.file, &mut pending.hosted)?;
    let source_after = source.file.metadata()?;
    let source_named_after = std::fs::symlink_metadata(&source.identity.canonical_path)?;
    if copied.byte_length != source.identity.byte_length
        || copied.sha256 != source.identity.sha256
        || !stable_metadata(&source.metadata, &source_after)
        || !same_file_identity(&source_after, &source_named_after)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "source executable changed during bounded streaming copy",
        ));
    }
    pending.hosted.set_permissions(source.permissions.clone())?;
    pending.hosted.sync_all()?;
    pending.hosted.seek(SeekFrom::Start(0))?;
    let before = pending.hosted.metadata()?;
    if before.len() > MAX_EXECUTABLE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hosted executable exceeds the hard byte limit",
        ));
    }
    let observed = hash_bounded(&mut pending.hosted)?;
    let after = pending.hosted.metadata()?;
    if observed.byte_length == 0
        || observed.byte_length > MAX_EXECUTABLE_BYTES
        || observed.byte_length != after.len()
        || !stable_metadata(&before, &after)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hosted executable changed during bounded readback",
        ));
    }
    let identity = ExecutableFileIdentity {
        canonical_path: pending.prepared.destination.clone(),
        sha256: observed.sha256,
        byte_length: observed.byte_length,
        platform_identity: platform_file_identity(&after),
        permission_identity: Some(permission_identity(&after)),
    };
    if !identity.same_artifact_content(&source.identity) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hosted executable bytes or permissions differ from the source handle",
        ));
    }
    pending.identity = Some(identity);
    Ok(pending)
}

struct StreamedIdentity {
    sha256: Sha256Digest,
    byte_length: u64,
}

fn hash_bounded(reader: &mut impl Read) -> io::Result<StreamedIdentity> {
    let mut sink = io::sink();
    copy_and_hash_bounded(reader, &mut sink)
}

fn copy_and_hash_bounded(
    reader: &mut impl Read,
    writer: &mut impl Write,
) -> io::Result<StreamedIdentity> {
    let mut hasher = Sha256::new();
    let mut byte_length = 0_u64;
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let remaining = MAX_EXECUTABLE_BYTES.saturating_sub(byte_length);
        let request = usize::try_from((remaining + 1).min(chunk.len() as u64))
            .expect("bounded executable chunk length fits usize");
        let read = reader.read(&mut chunk[..request])?;
        if read == 0 {
            break;
        }
        byte_length = byte_length
            .checked_add(read as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "byte length overflow"))?;
        if byte_length > MAX_EXECUTABLE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "executable exceeds the hard byte limit",
            ));
        }
        writer.write_all(&chunk[..read])?;
        hasher.update(&chunk[..read]);
    }
    Ok(StreamedIdentity {
        sha256: Sha256Digest::from_bytes(hasher.finalize().into()),
        byte_length,
    })
}

#[derive(Debug)]
pub(crate) struct HostedExecutableArtifact {
    artifact: RequiredExecutableArtifact,
}

impl HostedExecutableArtifact {
    pub(crate) fn canonical_path(&self) -> &Path {
        self.artifact.canonical_path()
    }

    pub(crate) fn identity(&self) -> &ExecutableFileIdentity {
        &self.artifact.identity
    }

    pub(crate) fn validate_unchanged(
        &self,
        retained: &RequiredExecutableArtifact,
    ) -> Result<(), ExecutableArtifactError> {
        self.artifact.validate_unchanged()?;
        if self
            .artifact
            .identity
            .same_artifact_content(&retained.identity)
        {
            Ok(())
        } else {
            Err(ExecutableArtifactError::CopyMismatch {
                expected: Box::new(retained.clone()),
                observed: Box::new(self.artifact.clone()),
            })
        }
    }
}

#[cfg(test)]
#[path = "tests/executable_artifact/mod.rs"]
mod tests;
