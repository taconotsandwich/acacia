//! Resolving an authored `src` string to a [`VideoClip`] handle.
//!
//! The catalog is asked first; a direct filesystem path is the development
//! fallback for sources that were never imported. A failure is remembered
//! with a fingerprint of the file it was read from, so a surface pointing at
//! a broken source backs off instead of retrying every frame, and picks the
//! source up again the moment it changes on disk.

use std::time::{Duration, Instant, SystemTime};

use crate::clip::VideoClip;
use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetServer, Handle, HandleState};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceFingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Debug)]
pub(super) struct FailedSource {
    src: String,
    fingerprint: Option<SourceFingerprint>,
    pub(super) attempts: u8,
    pub(super) retry_at: Instant,
}

impl FailedSource {
    pub(super) fn capture(src: &str, attempts: u8) -> Self {
        let multiplier = 1u32 << u32::from(attempts.min(5));
        Self {
            src: src.to_string(),
            fingerprint: source_fingerprint(src),
            attempts,
            retry_at: Instant::now() + Duration::from_millis(250).saturating_mul(multiplier),
        }
    }

    pub(super) fn is_same_source(&self, src: &str) -> bool {
        self.src == src && self.fingerprint == source_fingerprint(src)
    }
}

fn source_fingerprint(src: &str) -> Option<SourceFingerprint> {
    let metadata = std::fs::metadata(src).ok()?;
    Some(SourceFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// Resolve a catalog key first, with direct filesystem paths reserved for
/// external/development sources that are not present in the catalog.
pub(super) fn load_clip(
    server: &AssetServer,
    src: &str,
) -> Result<(Handle<VideoClip>, bool), String> {
    match server.load_key::<VideoClip>(src) {
        Ok(handle) => {
            let handle = if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                server.retry::<VideoClip>(handle.id())
            } else {
                handle
            };
            return Ok((handle, false));
        }
        Err(AssetError::NotFound(_)) => {}
        Err(error) => return Err(format!("load video asset '{src}': {error}")),
    }

    let bytes = std::fs::read(src).map_err(|e| format!("read '{src}': {e}"))?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"acacia://runtime/video");
    let id = AssetId::from_uuid(Uuid::new_v5(&namespace, &bytes));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == HandleState::Failed {
        let detail = handle
            .error()
            .map(|error| error.to_string())
            .unwrap_or_else(|| "unknown loader error".to_string());
        drop(handle);
        server.release(id);
        return Err(format!("decode '{src}' failed: {detail}"));
    }
    Ok((handle, true))
}
