use std::sync::{mpsc, Arc};

use acacia_editor_protocol::EditorHostResponse;

use super::{state::SessionState, SessionHandle};

pub struct AssetThumbnail {
    pub asset: String,
    pub image: Arc<image::RgbaImage>,
}

impl SessionHandle {
    pub fn thumbnails(&self, project: String, assets: Vec<String>) -> Vec<AssetThumbnail> {
        if assets.is_empty() {
            return Vec::new();
        }
        let (produced, values) = mpsc::channel();
        let snapshots = self.snapshots().clone();
        self.run_state(move |state| {
            if let SessionState::Live { thumbnails, .. } = state {
                let snapshot = snapshots.read().snapshot;
                let images = if snapshot.project_path == project {
                    snapshot
                        .assets
                        .iter()
                        .filter(|asset| {
                            assets.contains(&asset.id) && thumbnails.has_thumbnail(asset)
                        })
                        .map(|asset| AssetThumbnail {
                            asset: asset.id.clone(),
                            image: thumbnails.thumbnail_for(asset, &project),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let _ = produced.send(images);
            }
            EditorHostResponse::success(None)
        });
        values.try_recv().unwrap_or_default()
    }
}
