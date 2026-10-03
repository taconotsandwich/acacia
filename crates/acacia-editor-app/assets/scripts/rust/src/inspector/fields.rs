use crate::{collection_elements::CollectionElements, elements::Elements};
use acacia_editor::presentation::inspector::{FieldFeedback, InspectorPanel, InspectorRow};
use acacia_ui::script::{
    UiCollectionRow, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiStyleValue, UiStyleValueData};

#[derive(Clone, Default)]
pub struct Fields {
    swatches: CollectionElements,
    viewport: Option<[f32; 2]>,
    refresh: bool,
}

impl Fields {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.swatches.poll(snapshot)
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.swatches.clear(commands);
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

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        panel: &InspectorPanel,
        feedback: &FieldFeedback,
        collections: &mut UiCollectionRows,
        elements: &Elements,
        single_selection: bool,
    ) {
        let rows = panel
            .rows
            .iter()
            .filter(|row| row.editor_kind != "inspector-actions")
            .collect::<Vec<_>>();
        let changed = collections.publish(
            commands,
            document,
            "inspector-fields",
            rows.iter()
                .map(|row| {
                    field_row(
                        row,
                        feedback,
                        panel.target.target_type == "node" && single_selection,
                    )
                })
                .collect(),
        );
        let mut visible = Vec::new();
        if let (Some(view), Some([scroll, height])) =
            (elements.get("inspector-fields"), self.viewport)
        {
            // Unmeasured rows use the 26px estimate; section headers measure
            // 34px. Cover either bound while virtualization settles its cache.
            let first = (scroll.max(0.0) / 34.0).floor() as usize;
            let end = ((scroll.max(0.0) + height) / 26.0).ceil() as usize + 3;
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
                    changed || self.refresh,
                );
            }
        }
        self.refresh = false;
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

fn field_row(row: &InspectorRow, feedback: &FieldFeedback, editable_node: bool) -> UiCollectionRow {
    let kind = row.editor_kind.as_str();
    let channels = match kind {
        "vec2" => 2,
        "vec3" | "euler" => 3,
        "vec4" | "quat" | "rgba" => 4,
        _ => 0,
    };
    let section = matches!(kind, "section-header" | "ui-section-header");
    let prepare = kind == "ui-authoring-action-row";
    let ui_element = kind == "ui-element";
    let array = kind == "array-header";
    let toggle = matches!(kind, "bool" | "toggle" | "node-asset-bool");
    let picker = matches!(
        kind,
        "enum" | "asset" | "node" | "flags" | "reference-type" | "ui-style-enum"
    );
    UiCollectionRow::new(&row.stamp)
        .text("name", &row.name)
        .text(
            "class",
            [
                (kind == "section-header", "section"),
                (row.is_modified, "modified"),
                (row.is_overridden, "overridden"),
                (
                    feedback.stamp == row.stamp && !feedback.message.is_empty(),
                    "invalid",
                ),
            ]
            .into_iter()
            .filter_map(|(enabled, class)| enabled.then_some(class))
            .collect::<Vec<_>>()
            .join(" "),
        )
        .text("axis-x", if kind == "rgba" { "R" } else { "X" })
        .text("axis-y", if kind == "rgba" { "G" } else { "Y" })
        .text("axis-z", if kind == "rgba" { "B" } else { "Z" })
        .text("axis-w", if kind == "rgba" { "A" } else { "W" })
        .flag("color", matches!(kind, "rgba" | "ui-style-color"))
        .text(
            "swatch-class",
            if kind == "ui-style-color" {
                "css-color"
            } else {
                ""
            },
        )
        .text("value", &row.value)
        .text("section-title", &row.group)
        .text(
            "fold-tooltip",
            if row.collapsed {
                "Expand section"
            } else {
                "Collapse section"
            },
        )
        .text("tooltip", field_tooltip(kind, row))
        .flag("collapsed", row.collapsed)
        .flag("expanded", !row.collapsed)
        .text("x", &row.value_x)
        .text("y", &row.value_y)
        .text("z", &row.value_z)
        .text("w", &row.value_w)
        .flag("editable", row.editable)
        .flag("readonly", !row.editable)
        .flag("digits-only", kind == "int")
        .flag("section", section)
        .flag("script", row.script && section)
        .flag("script-toggle", row.script && section && editable_node)
        .flag("script-enabled", row.enabled)
        .flag("modified", row.is_modified && !row.script)
        .flag("field", !section)
        .flag(
            "scalar",
            !section && !array && !toggle && !picker && !prepare && !ui_element && channels == 0,
        )
        .flag("ui-prepare", prepare)
        .flag("ui-element", ui_element)
        .flag("ui-selectable", !row.field_key.is_empty())
        .flag("toggle", toggle)
        .flag("checked", row.value == "true")
        .flag("picker", picker)
        .flag("vector", channels > 0)
        .flag("z-visible", channels >= 3)
        .flag("w-visible", channels == 4)
        .flag("revert", row.is_overridden)
        .flag("removable", row.is_removable && editable_node)
        .flag("array-add", array && !row.fixed_size)
        .flag("array-element", row.array_index >= 0 && !row.fixed_size)
}

/// What hovering a field's control says, as Slint's field editors do: what
/// pressing it does to the field, or only the field's name where the field
/// cannot be changed.
fn field_tooltip(kind: &str, row: &InspectorRow) -> String {
    let verb = match kind {
        "bool" | "toggle" | "node-asset-bool" => "Toggle",
        "flags" => "Edit",
        _ => "Choose",
    };
    if row.editable {
        format!("{verb} {}", row.name)
    } else {
        row.name.clone()
    }
}
