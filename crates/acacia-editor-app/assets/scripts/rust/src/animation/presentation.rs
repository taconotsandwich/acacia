use super::{Animation, GUTTER};
use acacia_editor::{presentation::animation::animation_keys, state::EditorPanelSnapshot};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{
    UiDocumentInstanceId, UiElementId, UiLengthPercentage, UiStyleValue, UiStyleValueData,
};
use std::collections::BTreeMap;

use crate::{
    elements::Elements,
    presentation::{flag, text},
};

impl Animation {
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.editing = Default::default();
            self.document = Some((document, generation));
        }
        let view = snapshot.animation_panel.as_ref();
        let selection = &snapshot.animation_selection;
        self.context = selection.context.clone();
        let lanes = view.map(|view| view.lanes.as_slice()).unwrap_or_default();
        let keys: Vec<_> = view
            .map(|view| animation_keys(view).collect())
            .unwrap_or_default();
        let key = selection.selected.as_ref();
        for (name, value) in [
            ("animation-selected", view.is_some()),
            ("animation-empty", view.is_none()),
            ("animation-has-lanes", !lanes.is_empty()),
            ("animation-no-lanes", view.is_some() && lanes.is_empty()),
            ("animation-has-key", key.is_some()),
            ("animation-no-keys", keys.is_empty()),
            (
                "animation-duration-readonly",
                !selection.key_duration_editable,
            ),
        ] {
            flag(commands, document, name, value);
        }
        for (name, value) in [
            (
                "animation-title",
                view.map_or("Animation", |view| &view.asset_name),
            ),
            (
                "animation-context",
                view.map_or("Clip keys and property lanes", |view| &view.context_label),
            ),
            (
                "animation-status",
                view.map_or("", |view| &view.status_label),
            ),
            ("animation-key-label", key.map_or("", |key| &key.label)),
        ] {
            text(commands, document, name, value);
        }
        let duration = view.map_or(0.0, |view| view.duration);
        for (name, value) in [
            ("animation-key-count", format!("{} keys", keys.len())),
            ("animation-middle", format!("{}s", duration / 2.0)),
            ("animation-duration", format!("{duration}s")),
            (
                "animation-key-time",
                format!("{}s", key.map_or(0.0, |key| key.time)),
            ),
            (
                "animation-key-duration-label",
                format!("{}s", key.map_or(0.0, |key| key.duration)),
            ),
            (
                "animation-key-value",
                key.map_or(String::new(), |key| {
                    format!("{}  |  {}", key.value, key.source)
                }),
            ),
            (
                "animation-footer",
                format!(
                    "{} lanes · {}",
                    lanes.len(),
                    view.map_or("", |view| &view.status_label)
                ),
            ),
        ] {
            text(commands, document, name, &value);
        }
        self.editing.publish(commands, document, snapshot);

        let scale = self.scale(snapshot);
        let lane_height = acacia_editor_theme::LANE_HEIGHT;
        let mut geometry = BTreeMap::<String, Vec<(&str, f32)>>::new();
        let changed = collections.publish(
            commands,
            document,
            "animation-lanes",
            lanes
                .iter()
                .enumerate()
                .map(|(index, lane)| {
                    geometry.insert(
                        format!("lane:{}", lane.id),
                        vec![("top", index as f32 * lane_height)],
                    );
                    UiCollectionRow::new(&lane.id)
                        .text("group", &lane.group)
                        .text("name", &lane.name)
                        .text("summary", &lane.summary)
                })
                .collect(),
        );
        if let Some(element) = elements.get("animation-lanes") {
            for lane in lanes {
                self.items.request(
                    commands,
                    element,
                    format!("lane:{}", lane.id),
                    &lane.id,
                    "animation-lane",
                    changed,
                );
            }
        }
        let changed = collections.publish(
            commands,
            document,
            "animation-keys",
            keys.iter()
                .filter_map(|key| {
                    let lane = lanes.iter().position(|lane| lane.index == key.lane_index)?;
                    let id = key.index.to_string();
                    let selected = selection
                        .selected
                        .as_ref()
                        .is_some_and(|selected| selected.index == key.index);
                    geometry.insert(
                        format!("key:{id}"),
                        vec![
                            ("left", GUTTER + key.time * scale),
                            ("top", lane as f32 * lane_height + lane_height / 2.0 - 1.0),
                            ("width", (key.duration * scale).max(8.0)),
                        ],
                    );
                    geometry.insert(
                        format!("hit:{id}"),
                        vec![("width", (key.duration * scale).max(22.0))],
                    );
                    Some(
                        UiCollectionRow::new(id)
                            .text("value", &key.value)
                            .text("label", &key.label)
                            .text("class", if selected { "selected" } else { "" })
                            .flag("selected", selected),
                    )
                })
                .collect(),
        );
        if let Some(element) = elements.get("animation-keys") {
            for key in &keys {
                let id = key.index.to_string();
                for (slot, local) in [("key", "animation-key-span"), ("hit", "animation-key")] {
                    self.items.request(
                        commands,
                        element,
                        format!("{slot}:{id}"),
                        &id,
                        local,
                        changed,
                    );
                }
            }
        }
        self.items
            .retain(commands, |slot, _, _| geometry.contains_key(slot));
        for (slot, element) in self.items.iter() {
            if let Some(properties) = geometry.get(slot) {
                for (name, value) in properties {
                    style(commands, element, name, *value);
                }
            }
        }
        let playhead = GUTTER + selection.playhead * scale;
        for (id, left) in [
            ("animation-marker", playhead - 4.5),
            ("animation-playhead-line", playhead),
            ("animation-middle-tick", GUTTER + duration * scale / 2.0),
            ("animation-middle-line", GUTTER + duration * scale / 2.0),
        ] {
            if let Some(element) = elements.get(id) {
                style(commands, element, "left", left);
            }
        }
    }
}

fn style(commands: &mut UiPresentationCommands, element: UiElementId, name: &str, value: f32) {
    commands.set_style(
        element,
        acacia_ui::longhand_id(name).unwrap(),
        UiStyleValue::new(UiStyleValueData::LengthPercentage(UiLengthPercentage::px(
            value,
        ))),
    );
}
