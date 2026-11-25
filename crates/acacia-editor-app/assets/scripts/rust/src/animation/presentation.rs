use super::{Animation, GUTTER};
use acacia_editor::{
    presentation::animation::animation_keys,
    state::{AnimationPanelView, AnimationPreviewView, EditorPanelSnapshot},
};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{
    UiDocumentInstanceId, UiElementId, UiLengthPercentage, UiPropertyValue, UiPropertyValueData,
};
use std::collections::BTreeMap;

use crate::{
    collection_elements::SetStyle,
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
            #[cfg(feature = "editor-package-acacia-animation3d")]
            {
                self.retarget.cancel();
                self.montage.cancel();
                self.motion_database.cancel();
                self.ik.cancel();
            }
            self.document = Some((document, generation));
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            self.retarget
                .publish(commands, document, snapshot, collections);
            self.montage
                .publish(commands, document, snapshot, collections);
            self.motion_database
                .publish(commands, document, snapshot, collections);
            super::ik::publish(commands, document, snapshot, collections);
            super::clip::publish(commands, document, snapshot, collections);
            self.pose_preview
                .publish(commands, document, snapshot, collections);
        }
        let view = snapshot.animation_panel.as_ref();
        let selection = &snapshot.animation_selection;
        self.context = selection.context.clone();
        let lanes = view.map(|view| view.lanes.as_slice()).unwrap_or_default();
        let keys: Vec<_> = view
            .map(|view| animation_keys(view).collect())
            .unwrap_or_default();
        let key = selection.selected.as_ref();
        let source_action = snapshot.clip_source.as_ref().map(|source| source.action);
        let preview = snapshot.animation_preview.as_ref();
        let frame_editable = selection.key_duration_editable;
        let problems = problems_label(view, preview);
        for (name, value) in [
            ("animation-preview-shown", preview.is_some()),
            (
                "animation-preview-can-play",
                preview.is_some_and(|preview| preview.playable),
            ),
            (
                "animation-preview-stopped",
                preview.is_some_and(|preview| !preview.playing),
            ),
            (
                "animation-preview-playing",
                preview.is_some_and(|preview| preview.playing),
            ),
            ("animation-clip-tools-shown", selection.clip_editable),
            ("animation-frame-editable", frame_editable),
            (
                "animation-frame-can-move-earlier",
                frame_editable && key.is_some_and(|key| key.index > 0),
            ),
            (
                "animation-frame-can-move-later",
                frame_editable && key.is_some_and(|key| key.index + 1 < keys.len()),
            ),
            (
                "animation-frame-can-remove",
                frame_editable && keys.len() > 1,
            ),
            ("animation-has-problems", !problems.is_empty()),
            (
                "animation-status-shown",
                preview.is_none() && problems.is_empty(),
            ),
            (
                "animation-preview-frame-shown",
                preview.is_some() && problems.is_empty(),
            ),
            (
                "animation-key-has-problem",
                key.is_some_and(|key| !key.problem.is_empty()),
            ),
            ("animation-selected", view.is_some()),
            (
                "animation-empty",
                view.is_none() && !authoring_open(snapshot),
            ),
            ("animation-has-lanes", !lanes.is_empty()),
            ("animation-no-lanes", view.is_some() && lanes.is_empty()),
            ("animation-has-key", key.is_some()),
            (
                "animation-footer-shown",
                key.is_some() || selection.clip_editable,
            ),
            ("animation-new-open", self.new_open),
            ("animation-keys-editable", selection.keys_editable),
            ("animation-keys-readonly", !selection.keys_editable),
            (
                "animation-source-can-copy",
                source_action == Some(acacia_editor::state::ClipSourceAction::MakeEditableCopy),
            ),
            (
                "animation-source-can-refresh",
                source_action == Some(acacia_editor::state::ClipSourceAction::RefreshFromSource),
            ),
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
                snapshot
                    .clip_source
                    .as_ref()
                    .map(|source| source.status.as_str())
                    .or(view.map(|view| view.status_label.as_str()))
                    .unwrap_or_default(),
            ),
            ("animation-key-label", key.map_or("", |key| &key.label)),
            ("animation-key-interpolation", &selection.interpolation),
            ("animation-key-problem", key.map_or("", |key| &key.problem)),
            (
                "animation-preview-frame",
                preview.map_or("", |preview| &preview.frame_label),
            ),
            (
                "animation-preview-total",
                preview.map_or("", |preview| &preview.total_label),
            ),
            ("animation-problems", &problems),
            (
                "animation-footer-class",
                if selection.clip_editable {
                    "clip-tools"
                } else {
                    ""
                },
            ),
        ] {
            text(commands, document, name, value);
        }
        for direction in ["forward", "ping_pong", "reverse", "ping_pong_reverse"] {
            let active = view.is_some_and(|view| view.direction == direction);
            text(
                commands,
                document,
                &format!("animation-direction-{direction}-class"),
                if active { "active" } else { "" },
            );
        }
        let duration = view.map_or(0.0, |view| view.duration);
        for (name, value) in [
            (
                "animation-sprite-time",
                format!("{:.3}s", preview.map_or(0.0, |preview| preview.time)),
            ),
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
                            .text(
                                "problem-class",
                                if key.problem.is_empty() {
                                    ""
                                } else {
                                    "missing"
                                },
                            )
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
        self.items.retain(commands, |slot, element, commands| {
            let Some(properties) = geometry.get(slot) else {
                return false;
            };
            for (name, value) in properties {
                style(commands, element, name, *value);
            }
            true
        });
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

fn style(commands: &mut impl SetStyle, element: UiElementId, name: &str, value: f32) {
    commands.set(
        element,
        acacia_ui::longhand_id(name).unwrap(),
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::px(value),
        )),
    );
}

/// What keeps the clip from importing or playing, the first of it if there is more.
fn problems_label(
    view: Option<&AnimationPanelView>,
    preview: Option<&AnimationPreviewView>,
) -> String {
    match view
        .map(|view| view.problems.as_slice())
        .unwrap_or_default()
    {
        [] => preview.map_or(String::new(), |preview| preview.problem.clone()),
        [only] => only.clone(),
        [first, rest @ ..] => format!("{first} (+{} more)", rest.len()),
    }
}

fn authoring_open(snapshot: &EditorPanelSnapshot) -> bool {
    #[cfg(feature = "editor-package-acacia-animation3d")]
    {
        use acacia_animation3d_editor::montage_authoring::MontageEditorSnapshot;
        use acacia_animation3d_editor::motion_database_authoring::MotionDatabaseEditorSnapshot;
        use acacia_animation3d_editor::retarget_authoring::RetargetEditorSnapshot;
        snapshot
            .extensions
            .get::<RetargetEditorSnapshot>()
            .is_some()
            || snapshot.extensions.get::<MontageEditorSnapshot>().is_some()
            || snapshot
                .extensions
                .get::<MotionDatabaseEditorSnapshot>()
                .is_some()
            || super::ik::in_view(snapshot)
    }
    #[cfg(not(feature = "editor-package-acacia-animation3d"))]
    {
        let _ = snapshot;
        false
    }
}
