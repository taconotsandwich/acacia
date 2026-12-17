use std::collections::BTreeMap;

use acacia_editor::state::AssetEntry;
use acacia_ui_api::UIElementId;
use acacia_ui_script::{UIPresentationCommands, UIPresentationSnapshot};

use crate::{
    collection_elements::CollectionElements,
    thumbnails::{self, ThumbnailTarget},
};

pub fn token(icon: &str, fallback: &str) -> &'static str {
    acacia_script_rs::script::EditorIcons::name(icon)
        .or_else(|| acacia_script_rs::script::EditorIcons::name(fallback))
        .expect("the fallback is a declared editor icon")
}

#[derive(Clone, Default)]
pub struct IconImages {
    elements: CollectionElements,
    assets: BTreeMap<String, String>,
    viewport: Option<[f32; 3]>,
    refresh: bool,
}

pub struct IconView<'a> {
    pub view: Option<UIElementId>,
    pub image: &'a str,
    pub container: &'a str,
}

impl IconImages {
    pub fn poll(&mut self, snapshot: &UIPresentationSnapshot) -> Vec<UIElementId> {
        self.elements.poll(snapshot)
    }

    pub fn clear(&mut self, commands: &mut UIPresentationCommands) {
        self.elements.clear(commands);
        self.assets.clear();
        self.viewport = None;
        self.refresh = false;
    }

    pub fn observe(&mut self, snapshot: &UIPresentationSnapshot, view: Option<UIElementId>) -> bool {
        let viewport = view
            .and_then(|view| snapshot.element(view))
            .filter(|record| record.visible.get())
            .and_then(|record| {
                record
                    .rect
                    .get()
                    .map(|rect| [record.scroll_y, rect.width.get(), rect.height.get()])
            });
        let changed = self.viewport != viewport;
        self.viewport = viewport;
        self.refresh |= changed;
        changed
    }

    pub fn publish<'a>(
        &mut self,
        commands: &mut UIPresentationCommands,
        view: IconView<'_>,
        icons: impl IntoIterator<Item = (&'a str, &'a str)>,
        assets: &[AssetEntry],
        refresh: bool,
    ) {
        let refresh = std::mem::take(&mut self.refresh) || refresh;
        self.assets = icons
            .into_iter()
            .filter(|(_, icon)| !icon.is_empty())
            .filter_map(|(key, icon)| {
                let asset = assets.iter().find(|asset| asset.path == icon)?;
                Some((key.to_owned(), asset.id.clone()))
            })
            .collect();
        if let Some(collection) = view.view {
            for key in self.assets.keys() {
                for (slot, local) in [("image", view.image), ("container", view.container)] {
                    self.elements
                        .request(commands, collection, format!("{slot}:{key}"), key, local, refresh);
                }
            }
        }
        let assets = &self.assets;
        self.elements.retain(commands, |slot, _| {
            view.view.is_some() && slot.split_once(':').is_some_and(|(_, key)| assets.contains_key(key))
        });
    }

    pub fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UIPresentationSnapshot,
        clip: Option<UIElementId>,
        project: &str,
    ) -> Vec<ThumbnailTarget> {
        let Some(clip) = thumbnails::clip(snapshot, clip) else {
            return Vec::new();
        };
        self.elements
            .iter()
            .filter_map(|(slot, image)| {
                let key = slot.strip_prefix("image:")?;
                let container = self.elements.get(&format!("container:{key}"))?;
                let asset = self.assets.get(key)?;
                thumbnails::shown(snapshot, &clip, container).then(|| ThumbnailTarget {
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
