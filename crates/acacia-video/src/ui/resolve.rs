//! Resolving an authored `src` string to a [`VideoClip`] handle.
//!
//! The catalog is asked first; a direct filesystem path is the development
//! fallback for sources that were never imported, and it is allowed only where
//! [`crate::filesystem`] says it is. A failure is remembered with a
//! fingerprint of the file it was read from, so a surface pointing at a broken
//! source backs off instead of retrying every frame, and picks the source up
//! again the moment it changes on disk.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::clip::VideoClip;
use crate::filesystem::FilesystemSources;
use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetServer, Handle, HandleState};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceFingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Debug)]
pub(super) struct WatchedSource {
    path: PathBuf,
    fingerprint: Option<SourceFingerprint>,
    failure: Option<ReloadFailure>,
}

#[derive(Clone, Debug)]
struct ReloadFailure {
    fingerprint: Option<SourceFingerprint>,
    retry_at: Instant,
}

impl WatchedSource {
    fn capture(path: PathBuf) -> Self {
        Self {
            fingerprint: source_fingerprint(&path),
            path,
            failure: None,
        }
    }

    pub(super) fn reload_if_changed(
        &mut self,
        handle: &Handle<VideoClip>,
        src: &str,
    ) -> Result<bool, String> {
        let fingerprint = source_fingerprint(&self.path);
        if fingerprint == self.fingerprint {
            self.failure = None;
            return Ok(false);
        }
        let repeated_failure = self
            .failure
            .as_ref()
            .is_some_and(|failed| failed.fingerprint == fingerprint);
        if repeated_failure
            && self
                .failure
                .as_ref()
                .is_some_and(|failed| Instant::now() < failed.retry_at)
        {
            return Ok(false);
        }
        let reload = || {
            let bytes = std::fs::read(&self.path)
                .map_err(|error| format!("hot reload '{src}' failed: {error}"))?;
            let replacement = VideoClip::from_bytes(&bytes)
                .map_err(|error| format!("hot reload '{src}' failed: {error}"))?;
            handle
                .reload_with(replacement)
                .then_some(())
                .ok_or_else(|| format!("hot reload '{src}' lost the loaded asset handle"))
        };
        match reload() {
            Ok(()) => {
                self.fingerprint = fingerprint;
                self.failure = None;
                Ok(true)
            }
            Err(error) => {
                self.failure = Some(ReloadFailure {
                    fingerprint,
                    retry_at: Instant::now() + Duration::from_millis(250),
                });
                if repeated_failure {
                    Ok(false)
                } else {
                    Err(error)
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct FailedSource {
    src: String,
    /// The file the fingerprint is of, which is the path the policy approved
    /// rather than the string the author wrote. `None` for a catalog key and
    /// for a path no approved root contains: neither is a file this engine
    /// reads, so neither is one it stats.
    path: Option<PathBuf>,
    fingerprint: Option<SourceFingerprint>,
    pub(super) attempts: u8,
    pub(super) retry_at: Instant,
}

impl FailedSource {
    pub(super) fn capture(src: &str, path: Option<PathBuf>, attempts: u8) -> Self {
        let multiplier = 1u32 << u32::from(attempts.min(5));
        Self {
            src: src.to_string(),
            fingerprint: path.as_deref().and_then(source_fingerprint),
            path,
            attempts,
            retry_at: Instant::now() + Duration::from_millis(250).saturating_mul(multiplier),
        }
    }

    pub(super) fn is_same_source(&self, src: &str) -> bool {
        self.src == src && self.fingerprint == self.path.as_deref().and_then(source_fingerprint)
    }
}

fn source_fingerprint(path: &Path) -> Option<SourceFingerprint> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(SourceFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// What a resolved source turned out to be.
pub(super) struct Loaded {
    pub(super) handle: Handle<VideoClip>,
    /// The asset was created from bytes read here rather than found in the
    /// catalog, so it is the presenter's to release.
    pub(super) transient: bool,
    /// A successful filesystem source, checked for authoring-time changes.
    pub(super) watched: Option<WatchedSource>,
}

/// Resolve a catalog key first, with direct filesystem paths reserved for
/// external and development sources that are not present in the catalog --
/// and only where `filesystem` allows one. The path this reads is the one the
/// policy resolved, never the string as written: checking one path and opening
/// another is how a sandbox comes to guard nothing.
pub(super) fn load_clip(
    server: &AssetServer,
    filesystem: &FilesystemSources,
    src: &str,
) -> Result<Loaded, (String, Option<PathBuf>)> {
    match server.load_key::<VideoClip>(src) {
        Ok(handle) => {
            let handle = if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                server.retry::<VideoClip>(handle.id())
            } else {
                handle
            };
            return Ok(Loaded {
                handle,
                transient: false,
                watched: None,
            });
        }
        Err(AssetError::NotFound(_)) => {}
        Err(error) => return Err((format!("load video asset '{src}': {error}"), None)),
    }

    let Some(path) = filesystem.resolve(src) else {
        return Err((filesystem.refusal(src), None));
    };
    let watched = WatchedSource::capture(path.clone());
    let bytes =
        std::fs::read(&path).map_err(|e| (format!("read '{src}': {e}"), Some(path.clone())))?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"acacia://runtime/video");
    let id = AssetId::from_uuid(Uuid::new_v5(
        &namespace,
        path.as_os_str().as_encoded_bytes(),
    ));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == HandleState::Failed {
        let detail = handle
            .error()
            .map(|error| error.to_string())
            .unwrap_or_else(|| "unknown loader error".to_string());
        drop(handle);
        server.release(id);
        return Err((format!("decode '{src}' failed: {detail}"), Some(path)));
    }
    Ok(Loaded {
        handle,
        transient: true,
        watched: Some(watched),
    })
}
