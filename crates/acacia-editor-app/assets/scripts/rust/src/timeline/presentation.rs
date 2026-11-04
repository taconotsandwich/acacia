use super::{GUTTER, Timeline, clip_key};
use acacia_editor::state::EditorPanelSnapshot;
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

impl Timeline {
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        for (element, active) in self.access.drain(..) {
            if active {
                commands.declare_access(element);
            } else {
                commands.release_access(element);
            }
        }
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        let view = snapshot.timeline_panel.as_ref();
        let selection = &snapshot.timeline_selection;
        self.context = selection.context.clone();
        let editable = view.is_some_and(|view| view.editable);
        let playback = view.is_some_and(|view| view.playback_enabled)
            && !snapshot.play_session_state.is_active();
        for (name, value) in [
            ("timeline-selected", view.is_some()),
            ("timeline-empty", view.is_none()),
            ("timeline-editable", editable),
            ("timeline-playback", playback),
            ("timeline-can-add-clip", selection.can_add_clip),
            ("timeline-can-remove-clip", selection.can_remove_clip),
            (
                "timeline-no-tracks",
                view.is_some_and(|view| view.tracks.is_empty()),
            ),
        ] {
            flag(commands, document, name, value);
        }
        for (name, value) in [
            (
                "timeline-title",
                view.map_or("Timeline", |view| view.asset_name.as_str()),
            ),
            (
                "timeline-context",
                view.map_or("Timeline asset and bound player authoring", |view| {
                    view.context_label.as_str()
                }),
            ),
            (
                "timeline-status",
                view.map_or("", |view| view.status_label.as_str()),
            ),
            (
                "timeline-empty-tracks",
                if editable {
                    "No tracks yet - use + Track to add one."
                } else {
                    view.map_or("", |view| view.status_label.as_str())
                },
            ),
        ] {
            text(commands, document, name, value);
        }
        text(
            commands,
            document,
            "timeline-playhead",
            &if playback {
                format!("t = {} s", selection.playhead)
            } else {
                "asset-only".into()
            },
        );
        text(
            commands,
            document,
            "timeline-duration",
            &format!("/ {} s", view.map_or(0.0, |view| view.duration)),
        );
        text(
            commands,
            document,
            "timeline-counts",
            &view.map_or(String::new(), |view| {
                format!(
                    "{} tracks · {} clips · {}",
                    view.tracks.len(),
                    view.clips.len(),
                    view.status_label
                )
            }),
        );

        let offered = view
            .map(|view| view.track_types.as_slice())
            .unwrap_or_default();
        let picked = view.map_or("", |view| self.picked_type(view));
        text(commands, document, "timeline-track-type-label", picked);
        collections.publish(
            commands,
            document,
            "timeline-track-types",
            offered
                .iter()
                .map(|offer| {
                    UiCollectionRow::new(offer)
                        .text("label", offer)
                        .text("state", if offer == picked { "current" } else { "" })
                })
                .collect(),
        );
        if !editable {
            self.list.close();
        }
        self.list.show(
            commands,
            elements.get("timeline-track-type"),
            elements.get("timeline-track-type-popup"),
            offered.len(),
        );

        let scale = self.scale(snapshot);
        let lane_height = acacia_editor_theme::LANE_HEIGHT;
        let mut geometry = BTreeMap::<String, Vec<(&str, f32)>>::new();
        let tracks = view.map(|view| view.tracks.as_slice()).unwrap_or_default();
        let changed = collections.publish(
            commands,
            document,
            "timeline-tracks",
            tracks
                .iter()
                .enumerate()
                .map(|(index, track)| {
                    geometry.insert(
                        format!("track:{}", track.id),
                        vec![("top", index as f32 * lane_height)],
                    );
                    UiCollectionRow::new(&track.id)
                        .text(
                            "name",
                            if track.name.is_empty() {
                                &track.id
                            } else {
                                &track.name
                            },
                        )
                        .text("type", &track.type_name)
                        .text("binding", &track.binding_label)
                        .flag("muted", track.muted)
                        .flag("locked", track.locked)
                        .text("class", if track.muted { "muted" } else { "" })
                })
                .collect(),
        );
        if let Some(element) = elements.get("timeline-tracks") {
            for track in tracks {
                self.items.request(
                    commands,
                    element,
                    format!("track:{}", track.id),
                    &track.id,
                    "timeline-track-row",
                    changed,
                );
            }
        }
        let ticks = view
            .map(|view| acacia_ui_controls::ruler_ticks(view.duration))
            .unwrap_or_default();
        let changed = collections.publish(
            commands,
            document,
            "timeline-ticks",
            ticks
                .iter()
                .map(|tick| {
                    let key = tick.to_string();
                    geometry.insert(format!("tick:{key}"), vec![("left", GUTTER + tick * scale)]);
                    UiCollectionRow::new(key).text("label", format!("{tick}s"))
                })
                .collect(),
        );
        if let Some(element) = elements.get("timeline-ticks") {
            for tick in &ticks {
                let key = tick.to_string();
                self.items.request(
                    commands,
                    element,
                    format!("tick:{key}"),
                    &key,
                    "timeline-tick",
                    changed,
                );
            }
        }
        let clips = view.map(|view| view.clips.as_slice()).unwrap_or_default();
        let changed = collections.publish(
            commands,
            document,
            "timeline-clips",
            clips
                .iter()
                .filter_map(|clip| {
                    let lane = tracks.iter().position(|track| track.id == clip.track_id)?;
                    let preview = selection
                        .drag
                        .as_ref()
                        .filter(|drag| drag.clip == clip.id && drag.track == clip.track_id);
                    let start = preview.map_or(clip.start as f32, |drag| drag.range.start as f32);
                    let duration =
                        preview.map_or(clip.duration as f32, |drag| drag.range.duration as f32);
                    let key = clip_key(&clip.track_id, &clip.id);
                    geometry.insert(
                        format!("clip:{key}"),
                        vec![
                            ("left", GUTTER + start * scale),
                            ("top", lane as f32 * lane_height + 4.0),
                            ("width", (duration * scale).max(3.0)),
                        ],
                    );
                    let label = clip.payload.first().map_or(&clip.id, |row| &row.value);
                    Some(UiCollectionRow::new(key).text("label", label).text(
                        "class",
                        if selection.clip == clip.id && selection.track == clip.track_id {
                            "selected"
                        } else {
                            ""
                        },
                    ))
                })
                .collect(),
        );
        if let Some(element) = elements.get("timeline-clips") {
            for clip in clips {
                let key = clip_key(&clip.track_id, &clip.id);
                self.items.request(
                    commands,
                    element,
                    format!("clip:{key}"),
                    &key,
                    "timeline-clip",
                    changed,
                );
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
        for (id, offset) in [("timeline-marker", -4.5), ("timeline-playhead-line", 0.0)] {
            if let Some(element) = elements.get(id) {
                style(commands, element, "left", playhead + offset);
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
