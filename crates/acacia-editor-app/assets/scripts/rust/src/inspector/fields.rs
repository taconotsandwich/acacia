use super::rows::{RowContext, field_row};
use crate::{
    collection_elements::{CollectionElements, SetStyle},
    component_icons::{IconImages, IconView},
    elements::Elements,
    thumbnails::ThumbnailTarget,
};
use acacia_editor::presentation::inspector::{FieldFeedback, InspectorPanel, InspectorRow};
use acacia_editor::state::AssetEntry;
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiPropertyValue, UiPropertyValueData};
use acacia_ui_script::{UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};

/// The in-list Add Component button, which the component picker opens over.
const ADD: &str = "inspector-add";

#[derive(Clone, Default)]
pub struct Fields {
    swatches: CollectionElements,
    /// The sliders of the shown fields a `Range` bounds.
    pub(super) ranges: super::range::Ranges,
    pub(super) scrub: super::scrub::Scrub,
    scrub_inputs: CollectionElements,
    anchors: CollectionElements,
    /// Each section header's icon image and the box it sits in, by row key.
    icons: IconImages,
    viewport: Option<[f32; 2]>,
    refresh: bool,
}

impl Fields {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = self.swatches.poll(snapshot);
        found.extend(self.anchors.poll(snapshot));
        found.extend(self.icons.poll(snapshot));
        found.extend(self.ranges.poll(snapshot));
        found.extend(self.scrub_inputs.poll(snapshot));
        found
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.swatches.clear(commands);
        self.anchors.clear(commands);
        self.icons.clear(commands);
        self.ranges.clear(commands);
        self.scrub_inputs.clear(commands);
        self.scrub.clear();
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
        self.icons
            .thumbnails(canvas, snapshot, elements.get("inspector-fields"), project)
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
            .and_then(|record| record.rect.get().map(|rect| [record.scroll_y, rect.height.get()]));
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
        let rows = panel.rows.iter().filter(|row| cx.shows(row)).collect::<Vec<_>>();
        let slices = card_slices(&rows);
        let published_rows = rows
            .iter()
            .zip(slices)
            .map(|(row, slice)| field_row(row, feedback, cx, slice, self.scrub.preview_for(&row.key)))
            .collect();
        let changed = collections.publish(commands, document, "inspector-fields", published_rows);
        let refresh = changed || self.refresh;
        self.refresh = false;
        let view = elements.get("inspector-fields");
        let add = rows
            .iter()
            .find(|row| row.editor_kind == "inspector-actions")
            .filter(|_| cx.node && !cx.multi);
        if let (Some(view), Some(row)) = (view, add) {
            self.anchors.request(commands, view, ADD.into(), &row.key, ADD, refresh);
        }
        self.anchors.retain(commands, |_, _, _| add.is_some() && view.is_some());
        self.icons.publish(
            commands,
            IconView {
                view,
                image: "field-icon-image",
                container: "field-icon",
            },
            rows.iter()
                .filter(|row| cx.node && row.editor_kind == "section-header")
                .map(|row| (row.key.as_str(), row.icon_path.as_str())),
            assets,
            refresh,
        );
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
                self.swatches
                    .request(commands, view, row.key.clone(), &row.key, "field-swatch", refresh);
            }
        }
        let scrub_range = self.scrub.preview_target().and_then(|(key, channel, _)| {
            channel.is_none().then_some(())?;
            let (_, number, _) = self.scrub.preview_for(key)?;
            let range = rows.iter().find(|row| row.key == key)?.hints.range?;
            Some((
                key,
                acacia_ui_controls::fraction_of_value(range.min as f32, range.max as f32, number as f32),
            ))
        });
        if let (Some(view), Some((key, channel, text))) = (view, self.scrub.preview_target()) {
            let local_id = match channel {
                None => Some("field-value"),
                Some(0) => Some("field-channel-0"),
                Some(1) => Some("field-channel-1"),
                Some(2) => Some("field-channel-2"),
                Some(3) => Some("field-channel-3"),
                _ => None,
            };
            if let Some(local_id) = local_id {
                let slot = format!("{local_id}:{key}");
                self.scrub_inputs
                    .request(commands, view, slot.clone(), key, local_id, refresh);
                if let Some(element) = self.scrub_inputs.get(&slot) {
                    commands.set_text(element, text);
                }
                self.scrub_inputs.retain(commands, |held, _, _| held == slot);
            } else {
                self.scrub_inputs.retain(commands, |_, _, _| false);
            }
        } else {
            self.scrub_inputs.retain(commands, |_, _, _| false);
        }
        self.ranges.publish(commands, view, &shown, refresh, scrub_range);
        self.swatches.retain(commands, |key, element, commands| {
            let Some(row) = visible.iter().find(|row| row.key == key) else {
                return false;
            };
            let color = row.swatch_color;
            commands.set(
                element,
                acacia_ui_style::longhand_id("background-color").unwrap(),
                UiPropertyValue::new(UiPropertyValueData::Color(
                    [color.red, color.green, color.blue, color.alpha].map(|channel| f32::from(channel) / 255.0),
                )),
            );
            true
        });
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
