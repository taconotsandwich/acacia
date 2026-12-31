use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_editor::state::EditorPanelSnapshot;

use super::{SessionHandle, state::SessionState};

/// Asset thumbnails by project path and asset id.
pub type AssetThumbnails = BTreeMap<(String, String), Arc<image::RgbaImage>>;

/// Asset ids or declared tool icon paths by project path.
pub type WantedThumbnails = BTreeMap<String, BTreeSet<String>>;

/// The thumbnails the frontend wants and the ones the session thread made of
/// them. The frontend reads what was made without waiting for the thread,
/// which makes them after its ticks: a tile drawn while the thread runs a
/// long command keeps the image it has.
#[derive(Default)]
pub(super) struct ThumbnailShelf(Mutex<Shelved>);

#[derive(Default)]
struct Shelved {
    wanted: WantedThumbnails,
    /// Raised whenever `wanted` changes.
    asked: u64,
    made: Arc<AssetThumbnails>,
}

impl ThumbnailShelf {
    fn shelved(&self) -> std::sync::MutexGuard<'_, Shelved> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many times what is wanted changed.
    pub(super) fn asked(&self) -> u64 {
        self.shelved().asked
    }

    /// What is wanted now, and [`Self::asked`] when it was.
    pub(super) fn wanted(&self) -> (u64, WantedThumbnails) {
        let shelved = self.shelved();
        (shelved.asked, shelved.wanted.clone())
    }

    /// Put out `made`, and say whether it differs from what was out.
    pub(super) fn shelve(&self, made: AssetThumbnails) -> bool {
        let mut shelved = self.shelved();
        let same = shelved.made.len() == made.len()
            && shelved
                .made
                .iter()
                .zip(&made)
                .all(|((key, image), (other_key, other))| key == other_key && Arc::ptr_eq(image, other));
        if !same {
            shelved.made = Arc::new(made);
        }
        !same
    }
}

impl SessionHandle {
    /// The thumbnails the session made so far of the assets in `wanted`.
    ///
    /// Never waits for the session thread, which it wakes when `wanted`
    /// names something else than last time. The thread makes those after its
    /// next tick, and wakes the frontend once they came out different, so
    /// only a frontend that runs frames gets any.
    pub fn thumbnails(&self, wanted: &WantedThumbnails) -> Arc<AssetThumbnails> {
        let (made, newly_wanted) = {
            let mut shelved = self.feed.thumbnails.shelved();
            let newly_wanted = shelved.wanted != *wanted;
            if newly_wanted {
                shelved.wanted.clone_from(wanted);
                shelved.asked += 1;
            }
            (shelved.made.clone(), newly_wanted)
        };
        if newly_wanted {
            self.inbox.rouse();
        }
        made
    }
}

impl SessionState {
    /// The thumbnails of the assets in `wanted` that the project `published`
    /// shows has; any other project's assets are stale.
    pub(super) fn thumbnails(&self, wanted: &WantedThumbnails, published: &EditorPanelSnapshot) -> AssetThumbnails {
        let Self::Live { services, .. } = self else {
            return AssetThumbnails::new();
        };
        let thumbnails = services.thumbnails();
        let project = &published.project_path;
        let Some(ids) = wanted.get(project) else {
            return AssetThumbnails::new();
        };
        let mut images: AssetThumbnails = published
            .assets
            .iter()
            .filter(|asset| ids.contains(&asset.id) && thumbnails.has_thumbnail(asset))
            .map(|asset| {
                (
                    (project.clone(), asset.id.clone()),
                    thumbnails.thumbnail_for(asset, project),
                )
            })
            .collect();
        for tool in published.tools.entries() {
            let (path, image) = match &tool.icon {
                acacia_editor::state::ToolIcon::Asset(path) if ids.contains(path) => {
                    let Ok(modified) = std::fs::metadata(std::path::Path::new(project).join(path))
                        .and_then(|metadata| metadata.modified())
                    else {
                        continue;
                    };
                    let asset = acacia_editor::state::AssetEntry::new(format!("{project}/{path}"), path, "Image", path)
                        .with_import_action_sha256(format!("{modified:?}"));
                    (path, thumbnails.thumbnail_for(&asset, project))
                }
                acacia_editor::state::ToolIcon::Embedded { path, bytes } if ids.contains(path) => {
                    (path, thumbnails.embedded_thumbnail(path, bytes))
                }
                _ => continue,
            };
            images.insert((project.clone(), path.clone()), image);
        }
        images
    }

    /// Have the models drawn again that a thumbnail was just asked for and
    /// whose render the cache no longer holds. Whether there were any.
    pub(super) fn draw_dropped_thumbnails(&self) -> bool {
        let Self::Live { services, .. } = self else {
            return false;
        };
        let keys = services.thumbnails().take_renders_asked_again();
        if !keys.is_empty() {
            services.background().draw_models_again(&keys);
        }
        !keys.is_empty()
    }
}
