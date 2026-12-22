//! Resolving a surface's source to a [`VideoClip`] handle: the `src` its
//! markup names, or a clip a game handed it by asset id.
//!
//! For a markup `src` the catalog is asked first; a direct filesystem path is
//! the development fallback for sources that were never imported, and it is
//! allowed only where [`crate::filesystem`] says it is. A failure is
//! remembered with a fingerprint of the file it was read from, so a surface
//! pointing at a broken source backs off instead of retrying every frame, and
//! picks the source up again the moment it changes on disk.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::clip::VideoClip;
use crate::filesystem::FilesystemSources;
use crate::session::PlaybackSession;
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_loader::{AssetError, AssetServer, Handle};
use uuid::Uuid;

/// What a surface plays: the source its markup names, or a clip a game handed
/// it, which stands until the markup names a different source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Markup(String),
    Clip(AssetId),
}

impl Source {
    /// Whether `session` already plays this source, so it is not opened again.
    pub(super) fn is_played_by(&self, session: &PlaybackSession) -> bool {
        match self {
            Self::Markup(src) => session.src() == src,
            Self::Clip(id) => session.clip().id() == *id,
        }
    }

    /// Open this source. A clip is the asset server's to find by its id, so it
    /// is never read from the filesystem and never watched.
    pub(super) fn load(
        &self,
        server: &AssetServer,
        filesystem: &FilesystemSources,
    ) -> Result<Loaded, (String, Option<PathBuf>)> {
        match self {
            Self::Markup(src) => load_clip(server, filesystem, src),
            Self::Clip(id) => Ok(Loaded {
                handle: retry_failed(server, server.load::<VideoClip>(*id)),
                transient: false,
                watched: None,
            }),
        }
    }

    /// What a session opened from this source carries as its `src`: the
    /// markup's string, or a clip's catalog key, or its asset id where the
    /// catalog has no key for it.
    pub(super) fn label(&self, server: &AssetServer) -> String {
        match self {
            Self::Markup(src) => src.clone(),
            Self::Clip(id) => server.id_to_path(*id).unwrap_or_else(|| id.to_string()),
        }
    }

    /// The file a failure of this source is fingerprinted by: the path the
    /// policy approves for a markup `src`. A catalog key, a path no approved
    /// root contains and a clip have none.
    pub(super) fn file(&self, filesystem: &FilesystemSources) -> Option<PathBuf> {
        match self {
            Self::Markup(src) => filesystem.resolve(src),
            Self::Clip(_) => None,
        }
    }
}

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

    pub(super) fn reload_if_changed(&mut self, handle: &Handle<VideoClip>, src: &str) -> Result<bool, String> {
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
            let bytes = std::fs::read(&self.path).map_err(|error| format!("hot reload '{src}' failed: {error}"))?;
            let replacement = VideoClip::from_bytes_internal(&bytes)
                .map_err(|error| format!("hot reload '{src}' failed: {error}"))?;
            acacia_loader::engine::handle_reload_with(handle, replacement)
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
                if repeated_failure { Ok(false) } else { Err(error) }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct FailedSource {
    source: Source,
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
    pub(super) fn capture(source: &Source, path: Option<PathBuf>, attempts: u8) -> Self {
        let multiplier = 1u32 << u32::from(attempts.min(5));
        Self {
            source: source.clone(),
            fingerprint: path.as_deref().and_then(source_fingerprint),
            path,
            attempts,
            retry_at: Instant::now() + Duration::from_millis(250).saturating_mul(multiplier),
        }
    }

    pub(super) fn is_same_source(&self, source: &Source) -> bool {
        self.source == *source && self.fingerprint == self.path.as_deref().and_then(source_fingerprint)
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
fn load_clip(
    server: &AssetServer,
    filesystem: &FilesystemSources,
    src: &str,
) -> Result<Loaded, (String, Option<PathBuf>)> {
    match server.load_key::<VideoClip>(src) {
        Ok(handle) => {
            return Ok(Loaded {
                handle: retry_failed(server, handle),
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
    let bytes = std::fs::read(&path).map_err(|e| (format!("read '{src}': {e}"), Some(path.clone())))?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"acacia://runtime/video");
    let id = AssetId::from_uuid(Uuid::new_v5(&namespace, path.as_os_str().as_encoded_bytes()));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == AssetState::Failed {
        let detail = acacia_loader::engine::handle_error(&handle)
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

/// A catalog handle whose last load failed or found nothing is asked for
/// again, keeping its shared identity, rather than answered from the failure.
fn retry_failed(server: &AssetServer, handle: Handle<VideoClip>) -> Handle<VideoClip> {
    if matches!(handle.state(), AssetState::Failed | AssetState::Missing) {
        server.retry::<VideoClip>(handle.id())
    } else {
        handle
    }
}
