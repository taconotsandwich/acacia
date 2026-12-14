use std::path::{Path, PathBuf};
use std::{
    ffi::OsStr,
    fmt,
    fs::File,
    io::{self, Read, Seek as _, SeekFrom, Write},
};

use acacia_native_libs::{needed_libraries, pinned_library_dirs, stage_libraries};
use acacia_paths::install::{Bundle, InstallLayout, Tool};
use sha2::{Digest as _, Sha256};

pub(crate) mod capture;
mod error;
mod host_destination;
mod locations;

use capture::{
    CapturedExecutable, CapturedExecutableIdentity, PermissionIdentity, PlatformFileIdentity,
    capture_executable_identity, permission_identity, platform_file_identity, same_file_identity, stable_metadata,
};
use capture::{MAX_SHIPPED_EXECUTABLE_BYTES, MAX_TOOLCHAIN_EXECUTABLE_BYTES, capture_executable};
pub(crate) use error::ExecutableArtifactError;
use host_destination::{ensure_host_subdirectory, prepare_host_destination, validate_hosted_path};
pub(crate) use locations::ExecutableLocations;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArtifactDigest(String);

impl ArtifactDigest {
    pub(crate) fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(encode_hex(&bytes))
    }

    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        if is_sha256_hex(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(format!(
                "SHA-256 digest `{value}` is not canonical lowercase hexadecimal"
            ))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ArtifactDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl AsRef<str> for ArtifactDigest {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(transparent)]
pub(crate) struct ContentDigest(String);

impl ContentDigest {
    pub(crate) fn from_bytes(bytes: &[u8]) -> Self {
        Self(format!("sha256:{}", encode_hex(&Sha256::digest(bytes).into())))
    }

    pub(crate) fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        let valid = value.strip_prefix("sha256:").is_some_and(is_sha256_hex);
        if valid {
            Ok(Self(value))
        } else {
            Err(format!("content digest `{value}` is not canonical `sha256:<hex>`"))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContentDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ContentDigest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
    }
}

fn encode_hex(bytes: &[u8; 32]) -> String {
    let mut encoded = String::with_capacity(64);
    for byte in bytes {
        use fmt::Write as _;
        let _ = write!(&mut encoded, "{byte:02x}");
    }
    encoded
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn hash_bytes(bytes: &[u8]) -> ArtifactDigest {
    ArtifactDigest::from_bytes(Sha256::digest(bytes).into())
}

impl std::error::Error for ExecutableArtifactError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExecutableRole {
    AcaciaCli,
    Dotnet,
    ImportWorker,
}

impl ExecutableRole {
    pub(crate) const ALL: [Self; 3] = [Self::AcaciaCli, Self::Dotnet, Self::ImportWorker];

    pub(crate) const fn environment_variable(self) -> &'static str {
        match self {
            Self::AcaciaCli => "ACACIA_ACCEPTANCE_ACACIA_PATH",
            Self::Dotnet => "DOTNET_HOST_PATH",
            Self::ImportWorker => "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        }
    }

    pub(crate) fn file_name(self) -> String {
        match self {
            Self::AcaciaCli => format!("acacia{}", std::env::consts::EXE_SUFFIX),
            Self::Dotnet => format!("dotnet{}", std::env::consts::EXE_SUFFIX),
            Self::ImportWorker => {
                format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX)
            }
        }
    }
}

/// The identity a lease or probe retains of a host or toolchain program, read
/// under [`MAX_TOOLCHAIN_EXECUTABLE_BYTES`]; a [`RequiredExecutableArtifact`]
/// holds one read under [`MAX_SHIPPED_EXECUTABLE_BYTES`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExecutableFileIdentity {
    canonical_path: PathBuf,
    sha256: ArtifactDigest,
    byte_length: u64,
    platform_identity: Option<PlatformFileIdentity>,
    permission_identity: Option<PermissionIdentity>,
}

impl ExecutableFileIdentity {
    pub(crate) fn from_observed_bytes(canonical_path: PathBuf, bytes: &[u8]) -> Result<Self, String> {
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
        if bytes.len() as u64 > MAX_TOOLCHAIN_EXECUTABLE_BYTES {
            return Err(format!(
                "executable identity path `{}` exceeds the {MAX_TOOLCHAIN_EXECUTABLE_BYTES}-byte limit",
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
        capture_executable(candidate, MAX_TOOLCHAIN_EXECUTABLE_BYTES)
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
        expected_sha256: &ArtifactDigest,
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
        let mut source = capture_executable(self.canonical_path.clone(), MAX_TOOLCHAIN_EXECUTABLE_BYTES)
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
        let canonical_path = validate_hosted_path(&pending.prepared, &pending.hosted).map_err(|error| {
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

/// Retained canonical identity of the running test binary (`current_exe()`),
/// verified via file metadata and platform identity without reading debuginfo
/// under the shipped-executable byte cap.
#[derive(Clone, Debug)]
pub(crate) struct CurrentExecutableIdentity {
    inner: CapturedExecutableIdentity,
}

impl CurrentExecutableIdentity {
    pub(crate) fn current_exe() -> Result<Self, String> {
        let current = std::env::current_exe().map_err(|error| format!("resolve current executable: {error}"))?;
        let canonical = current
            .canonicalize()
            .map_err(|error| format!("canonicalize current executable `{}`: {error}", current.display()))?;
        Self::capture(canonical)
    }

    pub(crate) fn capture(candidate: PathBuf) -> Result<Self, String> {
        capture_executable_identity(candidate)
            .map(|inner| Self { inner })
            .map_err(|error| error.to_string())
    }

    pub(crate) fn validate_unchanged(&self) -> Result<(), String> {
        let observed = Self::capture(self.inner.canonical_path.clone())?;
        if observed.inner.byte_length == self.inner.byte_length
            && observed.inner.platform_identity == self.inner.platform_identity
            && observed.inner.permission_identity == self.inner.permission_identity
            && stable_metadata(&self.inner.metadata, &observed.inner.metadata)
        {
            Ok(())
        } else {
            Err(format!(
                "current executable `{}` changed: expected {} bytes, identity {:?}, permissions {:?}; \
                 observed {} bytes, identity {:?}, permissions {:?}",
                self.inner.canonical_path.display(),
                self.inner.byte_length,
                self.inner.platform_identity,
                self.inner.permission_identity,
                observed.inner.byte_length,
                observed.inner.platform_identity,
                observed.inner.permission_identity
            ))
        }
    }

    pub(crate) fn canonical_path(&self) -> &Path {
        &self.inner.canonical_path
    }

    pub(crate) const fn byte_length(&self) -> u64 {
        self.inner.byte_length
    }

    pub(crate) fn identity_token(&self) -> String {
        format!(
            "{}:{}:{}",
            self.inner.byte_length,
            self.inner
                .platform_identity
                .map_or_else(|| "unobserved".to_owned(), PlatformFileIdentity::token),
            self.inner.permission_identity.token()
        )
    }
}

#[cfg(test)]
pub(crate) fn executable_identity_token(executables: &[(&str, &ExecutableFileIdentity)]) -> Result<String, String> {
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

/// An executable a scenario runs in its role and copies into an isolated
/// host, read under [`MAX_SHIPPED_EXECUTABLE_BYTES`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequiredExecutableArtifact {
    role: ExecutableRole,
    identity: ExecutableFileIdentity,
}

impl RequiredExecutableArtifact {
    pub(crate) fn capture(role: ExecutableRole, candidate: PathBuf) -> Result<Self, ExecutableArtifactError> {
        let captured =
            capture_executable(candidate, MAX_SHIPPED_EXECUTABLE_BYTES).map_err(|error| error.with_role(role))?;
        let canonical_path = captured.identity.canonical_path.clone();
        if canonical_path.file_name().and_then(|name| name.to_str()) != Some(role.file_name().as_str()) {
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

    #[cfg(test)]
    pub(crate) const fn sha256(&self) -> &ArtifactDigest {
        &self.identity.sha256
    }

    #[cfg(test)]
    pub(crate) const fn byte_length(&self) -> u64 {
        self.identity.byte_length
    }

    pub(crate) fn copy_into(&self, prefix_root: &Path) -> Result<HostedExecutableArtifact, ExecutableArtifactError> {
        let search_dirs = executable_search_dirs(
            &self.identity.canonical_path,
            std::env::var_os("LD_LIBRARY_PATH").as_deref(),
        );
        self.copy_into_with_search_dirs(prefix_root, &search_dirs)
    }

    pub(crate) fn copy_into_with_search_dirs(
        &self,
        prefix_root: &Path,
        search_dirs: &[PathBuf],
    ) -> Result<HostedExecutableArtifact, ExecutableArtifactError> {
        let mut source = capture_executable(self.identity.canonical_path.clone(), MAX_SHIPPED_EXECUTABLE_BYTES)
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
        let bundle = Bundle::prefix(prefix_root.to_path_buf());
        let (bin_dir, destination) = staged_bundle_destination(&bundle, self.role);
        ensure_host_subdirectory(prefix_root, &bin_dir).map_err(|source| ExecutableArtifactError::HostIsolation {
            role: self.role,
            source,
        })?;
        let prepared = prepare_host_destination(&bin_dir, &destination).map_err(|source| {
            ExecutableArtifactError::HostIsolation {
                role: self.role,
                source,
            }
        })?;
        let pending = copy_file_create_new(&mut source, prepared).map_err(|source| ExecutableArtifactError::Copy {
            role: self.role,
            source_path: self.identity.canonical_path.clone(),
            destination: destination.clone(),
            source,
        })?;
        let readback = pending.required_artifact(self.role);
        if !readback.identity.same_artifact_content(&self.identity) {
            return Err(ExecutableArtifactError::CopyMismatch {
                expected: Box::new(self.clone()),
                observed: Box::new(readback),
            });
        }
        let canonical_path = validate_hosted_path(&pending.prepared, &pending.hosted).map_err(|source| {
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
        let libs =
            needed_libraries(std::slice::from_ref(&self.identity.canonical_path), search_dirs).map_err(|source| {
                ExecutableArtifactError::NativeLibraries {
                    role: self.role,
                    source,
                }
            })?;
        if !libs.is_empty() {
            let libs_dir = bundle.native_libs_dir();
            ensure_host_subdirectory(prefix_root, &libs_dir).map_err(|source| {
                ExecutableArtifactError::HostIsolation {
                    role: self.role,
                    source,
                }
            })?;
            stage_libraries(&libs, &libs_dir).map_err(|source| ExecutableArtifactError::NativeLibraries {
                role: self.role,
                source,
            })?;
        }
        pending.commit();
        Ok(HostedExecutableArtifact { artifact: hosted })
    }
}

fn executable_search_dirs(source_executable: &Path, library_path: Option<&OsStr>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(InstallLayout::Bundle(bundle)) = InstallLayout::of_executable(source_executable) {
        let libs_dir = bundle.native_libs_dir();
        if libs_dir.is_dir() {
            dirs.push(libs_dir);
        }
    }
    for dir in pinned_library_dirs(library_path) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn staged_bundle_destination(bundle: &Bundle, role: ExecutableRole) -> (PathBuf, PathBuf) {
    let cli_path = bundle.tool(Tool::Cli);
    let bin_dir = cli_path
        .parent()
        .expect("prefix bundle tool sits in bin/")
        .to_path_buf();
    let destination = match role {
        ExecutableRole::AcaciaCli => cli_path,
        ExecutableRole::ImportWorker => bundle.tool(Tool::ImportWorker),
        _ => bin_dir.join(role.file_name()),
    };
    (bin_dir, destination)
}

struct PendingHostedCopy {
    prepared: host_destination::PreparedHostDestination,
    hosted: File,
    identity: Option<ExecutableFileIdentity>,
    committed: bool,
}

impl PendingHostedCopy {
    fn identity(&self) -> &ExecutableFileIdentity {
        self.identity.as_ref().expect("pending hosted copy was fully read back")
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
    prepared: host_destination::PreparedHostDestination,
) -> io::Result<PendingHostedCopy> {
    let max_byte_length = source.max_byte_length;
    source.file.seek(SeekFrom::Start(0))?;
    let (hosted, writer) = prepared.create_new_file()?;
    let mut pending = PendingHostedCopy {
        prepared,
        hosted,
        identity: None,
        committed: false,
    };
    let copied = writer.write_with(&mut pending.hosted, |out| {
        copy_and_hash_bounded(&mut source.file, out, max_byte_length)
    })?;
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
    if before.len() > max_byte_length {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hosted executable exceeds the hard byte limit",
        ));
    }
    let observed = hash_bounded(&mut pending.hosted, max_byte_length)?;
    let after = pending.hosted.metadata()?;
    if observed.byte_length == 0
        || observed.byte_length > max_byte_length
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
    sha256: ArtifactDigest,
    byte_length: u64,
}

fn hash_bounded(reader: &mut impl Read, max_byte_length: u64) -> io::Result<StreamedIdentity> {
    let mut sink = io::sink();
    copy_and_hash_bounded(reader, &mut sink, max_byte_length)
}

fn copy_and_hash_bounded(
    reader: &mut impl Read,
    writer: &mut (impl Write + ?Sized),
    max_byte_length: u64,
) -> io::Result<StreamedIdentity> {
    let mut hasher = Sha256::new();
    let mut byte_length = 0_u64;
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let remaining = max_byte_length.saturating_sub(byte_length);
        let request = usize::try_from((remaining + 1).min(chunk.len() as u64))
            .expect("bounded executable chunk length fits usize");
        let read = reader.read(&mut chunk[..request])?;
        if read == 0 {
            break;
        }
        byte_length = byte_length
            .checked_add(read as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "byte length overflow"))?;
        if byte_length > max_byte_length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "executable exceeds the hard byte limit",
            ));
        }
        writer.write_all(&chunk[..read])?;
        hasher.update(&chunk[..read]);
    }
    Ok(StreamedIdentity {
        sha256: ArtifactDigest::from_bytes(hasher.finalize().into()),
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

    pub(crate) fn validate_unchanged(
        &self,
        retained: &RequiredExecutableArtifact,
    ) -> Result<(), ExecutableArtifactError> {
        self.artifact.validate_unchanged()?;
        if self.artifact.identity.same_artifact_content(&retained.identity) {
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
