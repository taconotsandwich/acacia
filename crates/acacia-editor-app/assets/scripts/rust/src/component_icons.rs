use std::collections::BTreeMap;
use std::time::Duration;

use acacia_core::Entity;
use acacia_editor::state::AssetEntry;
use acacia_ui_api::presentation::UICollectionKey;
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::request_frame_after;

use crate::thumbnails::{self, ThumbnailTarget};

pub fn token(icon: &str, fallback: &str) -> &'static str {
    acacia_script_rs::script::EditorIcons::name(icon)
        .or_else(|| acacia_script_rs::script::EditorIcons::name(fallback))
        .expect("the fallback is a declared editor icon")
}

#[derive(Clone, Default)]
pub struct IconImages {
    image: &'static str,
    container: &'static str,
    assets: BTreeMap<String, String>,
}

pub struct IconView {
    pub image: &'static str,
    pub container: &'static str,
}

impl IconImages {
    pub fn clear(&mut self) -> bool {
        let had = !self.assets.is_empty();
        self.assets.clear();
        had
    }

    pub fn publish<'a>(
        &mut self,
        doc: &Document<'_>,
        view: IconView,
        icons: impl IntoIterator<Item = (&'a str, &'a str)>,
        assets: &[AssetEntry],
        refresh: bool,
    ) {
        self.image = view.image;
        self.container = view.container;
        let next: BTreeMap<String, String> = icons
            .into_iter()
            .filter(|(_, icon)| !icon.is_empty())
            .filter_map(|(key, icon)| {
                let asset = assets.iter().find(|asset| asset.path == icon)?;
                Some((key.to_owned(), asset.id.clone()))
            })
            .collect();
        let changed = self.assets != next;
        self.assets = next;
        if changed || (refresh && !self.assets.is_empty()) {
            request_frame_after(doc, Duration::ZERO);
        }
    }

    pub fn thumbnails(&self, doc: &Document<'_>, view: Option<Entity>, project: &str) -> Vec<ThumbnailTarget> {
        if self.assets.is_empty() || self.image.is_empty() || self.container.is_empty() {
            return Vec::new();
        }
        let Some(view_el) = view.and_then(|entity| doc.get_element(entity)) else {
            return Vec::new();
        };
        let Some(clip) = thumbnails::clip(doc, Some(view_el.entity())) else {
            return Vec::new();
        };
        let canvas = doc.canvas();
        self.assets
            .iter()
            .filter_map(|(key, asset)| {
                let key = UICollectionKey::Text(key.clone());
                let image = doc.find_collection_item(&view_el, &key, self.image)?.entity();
                let container = doc.find_collection_item(&view_el, &key, self.container)?.entity();
                thumbnails::shown(doc, &clip, container).then(|| ThumbnailTarget {
                    canvas,
                    image,
                    container,
                    project: project.into(),
                    asset: asset.clone(),
                })
            })
            .collect()
    }
}
