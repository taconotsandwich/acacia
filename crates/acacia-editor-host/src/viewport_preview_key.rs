use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewportPreviewKey {
    World,
    Empty {
        context: &'static str,
    },
    StaticImage {
        asset_id: String,
        source_path: String,
        import_action_sha256: String,
    },
    NodeAsset {
        asset_id: String,
        source_path: String,
        selected_node_id: String,
        source_stamp: ViewportSourceStamp,
    },
    /// A package's preview on an empty world. `subject` names what the
    /// viewport frames and `content` what the preview draws.
    Package {
        world: &'static str,
        subject: String,
        content: String,
    },
    /// A world a package authored. `content` names what it draws;
    /// `runtime_size` is set when it renders on the runtime surface.
    PackageWorld {
        world: &'static str,
        content: String,
        runtime_size: Option<[u32; 2]>,
    },
}

impl ViewportPreviewKey {
    /// A package preview keeps the orbit while its subject stays, so edits
    /// and scrubbing under one never frame the viewport again.
    pub fn preserves_framing(&self, previous: Option<&Self>) -> bool {
        matches!(
            (self, previous),
            (Self::Package { subject, .. }, Some(Self::Package { subject: old, .. }))
                if subject == old
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewportSourceStamp {
    len: u64,
    modified_nanos: u128,
}

pub fn viewport_source_stamp(path: &Path) -> Result<ViewportSourceStamp, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| format!("Failed to inspect {}: {err}", path.display()))?;
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(ViewportSourceStamp {
        len: metadata.len(),
        modified_nanos,
    })
}

#[cfg(test)]
#[path = "tests/viewport_preview_key.rs"]
mod tests;
