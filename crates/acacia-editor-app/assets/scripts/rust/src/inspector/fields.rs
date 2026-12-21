use std::collections::BTreeMap;

use super::rows::{RowContext, field_row};
use crate::{
    component_icons::{IconImages, IconView},
    thumbnails::ThumbnailTarget,
};
use acacia_core::Entity;
use acacia_editor::presentation::inspector::{FieldFeedback, InspectorPanel, InspectorRow};
use acacia_editor::state::AssetEntry;
use acacia_ui_api::presentation::UICollectionKey;
use acacia_ui_mount::dom::{Document, UICollectionRows};

/// The in-list Add Component button, which the component picker opens over.
const ADD: &str = "inspector-add";

#[derive(Clone, Default)]
pub struct Fields {
    /// The sliders of the shown fields a `Range` bounds.
    pub(super) ranges: super::range::Ranges,
    pub(super) scrub: super::scrub::Scrub,
    add_row_key: Option<String>,
    /// Each section header's icon image and the box it sits in, by row key.
    icons: IconImages,
}

impl Fields {
    /// The section header icons shown now, for the thumbnail pipeline to
    /// draw their images into.
    pub fn thumbnails(&self, doc: &Document<'_>, project: &str) -> Vec<ThumbnailTarget> {
        let view = doc.get_element_by_id("inspector-fields").map(|el| el.entity());
        self.icons.thumbnails(doc, view, project)
    }

    /// The Add Component button in the action band, once it is mounted.
    pub fn add_button(&self, doc: &Document<'_>) -> Option<Entity> {
        let key = self.add_row_key.as_deref()?;
        let view = doc.get_element_by_id("inspector-fields")?;
        doc.find_collection_item(&view, &UICollectionKey::Text(key.into()), ADD)
            .map(|el| el.entity())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        doc: &Document<'_>,
        panel: &InspectorPanel,
        feedback: &FieldFeedback,
        assets: &[AssetEntry],
        gui_heights: &BTreeMap<String, f32>,
        collections: &mut UICollectionRows,
        cx: RowContext,
    ) {
        let rows = panel.rows.iter().filter(|row| cx.shows(row)).collect::<Vec<_>>();
        let slices = card_slices(&rows);
        let range_preview = self.ranges.preview();
        let published_rows = rows
            .iter()
            .zip(slices)
            .map(|(row, slice)| {
                let drag = range_preview
                    .filter(|(key, _)| *key == row.key)
                    .map(|(_, fraction)| fraction);
                let gui_height = gui_heights.get(&row.key).copied().unwrap_or(0.0);
                field_row(
                    row,
                    feedback,
                    cx,
                    slice,
                    self.scrub.preview_for(&row.key),
                    drag,
                    gui_height,
                )
            })
            .collect();
        let changed = collections.publish(doc, "inspector-fields", published_rows);
        self.add_row_key = rows
            .iter()
            .find(|row| row.editor_kind == "inspector-actions")
            .filter(|_| cx.node)
            .map(|row| row.key.clone());
        self.icons.publish(
            doc,
            IconView {
                image: "field-icon-image",
                container: "field-icon",
            },
            rows.iter()
                .filter(|row| cx.node && row.editor_kind == "section-header")
                .map(|row| (row.key.as_str(), row.icon_path.as_str())),
            assets,
            changed,
        );
        if let Some((key, channel, text)) = self.scrub.preview_target() {
            let local_id = match channel {
                None => Some("field-value"),
                Some(0) => Some("field-channel-0"),
                Some(1) => Some("field-channel-1"),
                Some(2) => Some("field-channel-2"),
                Some(3) => Some("field-channel-3"),
                _ => None,
            };
            if let Some(local_id) = local_id
                && let Some(view) = doc.get_element_by_id("inspector-fields")
                && let Some(el) = doc.find_collection_item(&view, &UICollectionKey::Text(key.into()), local_id)
            {
                let _ = el.set_value(text);
            }
        }
    }
}

fn card_slices(rows: &[&InspectorRow]) -> Vec<&'static str> {
    let mut out = vec![""; rows.len()];
    let mut i = 0;
    while i < rows.len() {
        if !matches!(rows[i].editor_kind.as_str(), "section-header" | "ui-section-header") {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < rows.len()
            && !matches!(
                rows[end].editor_kind.as_str(),
                "section-header" | "ui-section-header" | "inspector-actions"
            )
        {
            end += 1;
        }
        if end == i + 1 {
            out[i] = "card-single";
        } else {
            out[i] = "card-header";
            for slice in &mut out[(i + 1)..(end - 1)] {
                *slice = "card-body";
            }
            out[end - 1] = "card-last";
        }
        i = end;
    }
    out
}
