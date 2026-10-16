use super::rows::{field_row, RowContext};
use crate::{
    collection_elements::{CollectionElements, SetStyle},
    elements::Elements,
};
use acacia_editor::presentation::inspector::{FieldFeedback, InspectorPanel};
use acacia_ui::script::{UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiStyleValue, UiStyleValueData};

/// The in-list Add Component button, which the component picker opens over.
const ADD: &str = "inspector-add";

#[derive(Clone, Default)]
pub struct Fields {
    swatches: CollectionElements,
    anchors: CollectionElements,
    viewport: Option<[f32; 2]>,
    refresh: bool,
}

impl Fields {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = self.swatches.poll(snapshot);
        found.extend(self.anchors.poll(snapshot));
        found
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.swatches.clear(commands);
        self.anchors.clear(commands);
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
                .request(commands, view, ADD.into(), &row.stamp, ADD, refresh);
        }
        self.anchors
            .retain(commands, |_, _, _| add.is_some() && view.is_some());
        let mut visible = Vec::new();
        if let (Some(view), Some([scroll, height])) = (view, self.viewport) {
            // Unmeasured rows use the 26px estimate; rows measure 24 to 34px.
            // Cover either bound while virtualization settles its cache.
            let first = (scroll.max(0.0) / 34.0).floor() as usize;
            let end = ((scroll.max(0.0) + height) / 24.0).ceil() as usize + 3;
            for row in rows
                .iter()
                .take(end)
                .skip(first.saturating_sub(3))
                .filter(|row| matches!(row.editor_kind.as_str(), "rgba" | "ui-style-color"))
            {
                visible.push(*row);
                self.swatches.request(
                    commands,
                    view,
                    row.stamp.clone(),
                    &row.stamp,
                    "field-swatch",
                    refresh,
                );
            }
        }
        self.swatches.retain(commands, |key, element, commands| {
            let Some(row) = visible.iter().find(|row| row.stamp == key) else {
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
