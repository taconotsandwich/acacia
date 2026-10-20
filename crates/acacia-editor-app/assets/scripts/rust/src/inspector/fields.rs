use std::collections::BTreeMap;

use super::rows::{field_row, RowContext};
use crate::{
    collection_elements::{CollectionElements, SetStyle},
    elements::Elements,
    thumbnails::{self, ThumbnailTarget},
};
use acacia_editor::presentation::inspector::{FieldFeedback, InspectorPanel};
use acacia_editor::state::AssetEntry;
use acacia_ui::script::{UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiStyleValue, UiStyleValueData};

/// The in-list Add Component button, which the component picker opens over.
const ADD: &str = "inspector-add";

#[derive(Clone, Default)]
pub struct Fields {
    swatches: CollectionElements,
    /// The sliders of the shown fields a `Range` bounds.
    pub(super) ranges: super::range::Ranges,
    anchors: CollectionElements,
    /// Each section header's icon image and the box it sits in, by row key.
    icons: CollectionElements,
    /// The project image each section header's icon draws, by row key.
    icon_assets: BTreeMap<String, String>,
    viewport: Option<[f32; 2]>,
    refresh: bool,
}

impl Fields {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = self.swatches.poll(snapshot);
        found.extend(self.anchors.poll(snapshot));
        found.extend(self.icons.poll(snapshot));
        found.extend(self.ranges.poll(snapshot));
        found
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.swatches.clear(commands);
        self.anchors.clear(commands);
        self.icons.clear(commands);
        self.ranges.clear(commands);
        self.icon_assets.clear();
    }

    /// The section header icons shown now, for the thumbnail pipeline to
    /// draw their images into.
    pub fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        project: &str,
    ) -> Vec<ThumbnailTarget> {
        let Some(clip) = thumbnails::clip(snapshot, elements.get("inspector-fields")) else {
            return Vec::new();
        };
        self.icons
            .iter()
            .filter_map(|(slot, image)| {
                let key = slot.strip_prefix("image:")?;
                let container = self.icons.get(&format!("icon:{key}"))?;
                let asset = self.icon_assets.get(key)?;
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

    /// The Add Component button in the action band, once it is mounted.
    pub fn add_button(&self) -> Option<UiElementId> {
        self.anchors.get(ADD)
    }

    pub fn observe(&mut self, snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        let viewport = elements
            .get("inspector-fields")
            .and_then(|id| snapshot.element(id))
            .filter(|record| record.visible.get())
            .and_then(|record| {
                record
                    .rect
                    .get()
                    .map(|rect| [record.scroll_y, rect.height.get()])
            });
        self.ranges.measure(snapshot);
        let changed = self.viewport != viewport;
        self.viewport = viewport;
        self.refresh |= changed;
        changed
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        panel: &InspectorPanel,
        feedback: &FieldFeedback,
        assets: &[AssetEntry],
        collections: &mut UiCollectionRows,
        elements: &Elements,
        cx: RowContext,
    ) {
        let rows = panel
            .rows
            .iter()
            .filter(|row| cx.shows(row))
            .collect::<Vec<_>>();
        let changed = collections.publish(
            commands,
            document,
            "inspector-fields",
            rows.iter()
                .map(|row| field_row(row, feedback, cx))
                .collect(),
        );
        let refresh = changed || self.refresh;
        self.refresh = false;
        let view = elements.get("inspector-fields");
        let add = rows
            .iter()
            .find(|row| row.editor_kind == "inspector-actions")
            .filter(|_| cx.node && !cx.multi);
        if let (Some(view), Some(row)) = (view, add) {
            self.anchors
                .request(commands, view, ADD.into(), &row.key, ADD, refresh);
        }
        self.anchors
            .retain(commands, |_, _, _| add.is_some() && view.is_some());
        // A component names its icon by project path; one the project does
        // not hold as an image asset leaves the default icon showing.
        self.icon_assets = rows
            .iter()
            .filter(|row| {
                cx.node && row.editor_kind == "section-header" && !row.icon_path.is_empty()
            })
            .filter_map(|row| {
                let asset = assets.iter().find(|asset| asset.path == row.icon_path)?;
                Some((row.key.clone(), asset.id.clone()))
            })
            .collect();
        if let Some(view) = view {
            for key in self.icon_assets.keys() {
                for (slot, local) in [("image", "field-icon-image"), ("icon", "field-icon")] {
                    self.icons.request(
                        commands,
                        view,
                        format!("{slot}:{key}"),
                        key,
                        local,
                        refresh,
                    );
                }
            }
        }
        let icon_assets = &self.icon_assets;
        self.icons.retain(commands, |slot, _, _| {
            view.is_some()
                && slot
                    .split_once(':')
                    .is_some_and(|(_, key)| icon_assets.contains_key(key))
        });
        let mut visible = Vec::new();
        let mut shown = Vec::new();
        if let (Some(view), Some([scroll, height])) = (view, self.viewport) {
            // Unmeasured rows use the 26px estimate; rows measure 24 to 34px.
            // Cover either bound while virtualization settles its cache. A
            // component editor's GUI is as tall as its document, so above
            // one no row can be told off the scroll.
            let first = if rows.iter().any(|row| row.editor_kind == "component-gui") {
                0
            } else {
                (scroll.max(0.0) / 34.0).floor() as usize
            };
            let end = ((scroll.max(0.0) + height) / 24.0).ceil() as usize + 3;
            shown.extend(rows.iter().copied().take(end).skip(first.saturating_sub(3)));
            for row in shown
                .iter()
                .filter(|row| matches!(row.editor_kind.as_str(), "rgba" | "ui-style-color"))
            {
                visible.push(*row);
                self.swatches.request(
                    commands,
                    view,
                    row.key.clone(),
                    &row.key,
                    "field-swatch",
                    refresh,
                );
            }
        }
        self.ranges.publish(commands, view, &shown, refresh);
        self.swatches.retain(commands, |key, element, commands| {
            let Some(row) = visible.iter().find(|row| row.key == key) else {
                return false;
            };
            let color = row.swatch_color;
            commands.set_style(
                element,
                acacia_ui::longhand_id("background-color").unwrap(),
                UiStyleValue::new(UiStyleValueData::Color(
                    [color.red, color.green, color.blue, color.alpha]
                        .map(|channel| f32::from(channel) / 255.0),
                )),
            );
            true
        });
    }
}
