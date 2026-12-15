//! The fields of whatever the Timeline panel has selected. They are drawn from
//! the panel's view, which reads them from the track type's schema, so a new
//! field needs nothing here.

use std::collections::BTreeMap;

use acacia_editor::{
    presentation::timeline::{TimelinePoint, TimelineSelection},
    state::{EditorPanelSnapshot, TimelineFieldView},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::presentation::{flag, text};
use acacia_ui_api::{UIDocumentInstanceId, UIEventId, UIEventPhase};
use acacia_ui_script::{UIActionEvent, UICollectionRow, UICollectionRows, UIPresentationCommands};

use crate::{project::BUILTIN_TRACK_TYPES, session::TimelineKeys};

#[derive(Clone, Default)]
pub(super) struct Details {
    /// What the fields belong to.
    stamp: String,
    /// What each field holds while it is being typed in, and the selection it
    /// was typed against.
    drafts: BTreeMap<String, (String, String)>,
    track_type: String,
    /// The value a clip's first key is added with. A curve whose kind nothing
    /// declares takes its kind from this value, so it has no other source.
    first_key: String,
    clear_focus: Option<u64>,
    /// The window the last typed draft came from.
    window: Option<u64>,
}

fn stamp(selection: &TimelineSelection) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        selection.context, selection.track, selection.clip, selection.marker
    )
}

fn field_rows(
    rows: &mut Vec<UICollectionRow>,
    drafts: &Details,
    scope: &str,
    title: &str,
    fields: &[TimelineFieldView],
) {
    for field in fields {
        let key = format!("{scope}.{}", field.key);
        let value = drafts.shown("timeline-field-value", &key, field.value.clone());
        rows.push(
            UICollectionRow::new(key)
                .text("label", format!("{title} · {}", field.label))
                .text("value", value)
                .flag("has-choices", !field.choices.is_empty()),
        );
    }
}

impl Details {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn forget(&mut self, event: &UIActionEvent) {
        if let Some(row) = event.item_text_key() {
            self.drafts.remove(&format!("{}#{row}", event.authored_id()));
        }
    }

    /// The type of track the panel adds next.
    pub(super) fn track_type(&self) -> &str {
        if self.track_type.trim().is_empty() {
            BUILTIN_TRACK_TYPES[0]
        } else {
            self.track_type.trim()
        }
    }

    fn shown(&self, id: &str, row: &str, value: String) -> String {
        self.drafts
            .get(&format!("{id}#{row}"))
            .map_or(value, |draft| draft.0.clone())
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let selection = &snapshot.timeline_selection;
        let current = stamp(selection);
        if self.stamp != current {
            // A field being typed in belongs to what was selected. It is
            // dropped, and leaves focus so it shows what is selected now.
            let typing = !self.drafts.is_empty() || !self.first_key.is_empty();
            if let (true, Some(window)) = (typing, self.window) {
                self.clear_focus = Some(window);
            }
            self.drafts.clear();
            self.first_key.clear();
            self.stamp = current;
        }
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
        text(commands, document, "timeline-track-type", self.track_type());
        let view = snapshot.timeline_panel.as_ref();
        let track = view.and_then(|view| view.tracks.iter().find(|row| row.id == selection.track));
        let clip = view.and_then(|view| {
            view.clips
                .iter()
                .find(|row| row.track_id == selection.track && row.id == selection.clip)
        });
        let marker = view.and_then(|view| view.markers.iter().find(|row| row.id == selection.marker));
        let mut rows = Vec::new();
        if let Some(marker) = marker {
            field_rows(&mut rows, self, "marker", "Marker", &marker.fields);
        }
        if let Some(clip) = clip {
            field_rows(&mut rows, self, "clip", "Clip", &clip.fields);
        }
        if let Some(track) = track {
            field_rows(&mut rows, self, "track", "Track", &track.fields);
        }
        collections.publish(commands, document, "timeline-fields", rows);
        let keyed = clip.filter(|clip| clip.curve);
        flag(commands, document, "timeline-keyed", keyed.is_some());
        flag(
            commands,
            document,
            "timeline-first-key",
            keyed.is_some_and(|clip| clip.keys.is_empty()),
        );
        text(commands, document, "timeline-first-key-value", &self.first_key);
        text(
            commands,
            document,
            "timeline-key-kind",
            match keyed {
                Some(clip) if clip.discrete => "Keys · discrete: each holds until the next",
                Some(clip) if !clip.keys.is_empty() => "Keys · continuous",
                _ => "Keys · none yet",
            },
        );
        let dragged = selection.point.as_ref().and_then(|preview| match preview.point {
            TimelinePoint::Key { index, .. } => Some((index, preview.time)),
            TimelinePoint::Marker { .. } => None,
        });
        let rows = keyed
            .map(|clip| clip.keys.as_slice())
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let row = index.to_string();
                let time = match dragged {
                    Some((dragging, time)) if dragging == index => time,
                    _ => key.time,
                };
                let time = self.shown("timeline-key-time", &row, time.to_string());
                let value = self.shown("timeline-key-value", &row, key.value.clone());
                UICollectionRow::new(row)
                    .text("time", time)
                    .text("value", value)
                    .text("class", if selection.key == Some(index) { "selected" } else { "" })
            })
            .collect();
        collections.publish(commands, document, "timeline-keys", rows);
    }

    pub(super) fn handle(
        &mut self,
        event: &UIActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let id = event.authored_id();
        match id {
            "timeline-track-type" => {
                if event.what() == (UIEventId::Input, UIEventPhase::End) {
                    self.track_type = event.text()?.to_owned();
                }
                return Some(Ok(()));
            }
            "timeline-track-type-next" => {
                if event.what() == (UIEventId::Command, UIEventPhase::End) {
                    // The panel offers the built-in tracks, then the registered.
                    let snapshot = session.read().snapshot;
                    let offered = snapshot
                        .timeline_panel
                        .as_ref()
                        .map(|view| view.track_types.as_slice())
                        .unwrap_or_default();
                    if let Some(next) = offered
                        .iter()
                        .position(|name| name == self.track_type())
                        .map_or(offered.first(), |at| offered.get((at + 1) % offered.len()))
                    {
                        self.track_type = next.clone();
                    }
                }
                return Some(Ok(()));
            }
            "timeline-first-key-value" => {
                match event.what() {
                    (UIEventId::Input, UIEventPhase::End) => {
                        self.first_key = event.text()?.to_owned();
                        self.window = Some(event.window());
                    }
                    (UIEventId::Submit, UIEventPhase::End) => {
                        let value = self.first_key.clone();
                        let result = session.command(move |session| session.timeline_add_key_at_playhead(&value))?;
                        let result = acacia_editor_ui::actions::result(result);
                        if result.is_ok() {
                            self.first_key.clear();
                        }
                        return Some(result);
                    }
                    _ => {}
                }
                return Some(Ok(()));
            }
            "timeline-field-value"
            | "timeline-field-next"
            | "timeline-key-time"
            | "timeline-key-value"
            | "timeline-key-remove" => {}
            _ => return None,
        }
        let row = event.item_text_key()?.to_owned();
        let field = format!("{id}#{row}");
        let value = match event.what() {
            // A field holds a draft from the first keystroke, so one only
            // visited edits nothing.
            (UIEventId::Focus, UIEventPhase::Start) => return Some(Ok(())),
            (UIEventId::Input, UIEventPhase::End) => {
                let value = event.text()?.to_owned();
                let stamp = self.stamp.clone();
                self.drafts.entry(field).or_insert_with(|| (String::new(), stamp)).0 = value;
                self.window = Some(event.window());
                return Some(Ok(()));
            }
            (UIEventId::Submit, UIEventPhase::Cancel) => {
                self.drafts.remove(&field);
                return Some(Ok(()));
            }
            (UIEventId::Submit, UIEventPhase::End) | (UIEventId::Focus, UIEventPhase::End) => {
                let (value, stamp) = self.drafts.remove(&field)?;
                if stamp != self.stamp {
                    return Some(Ok(()));
                }
                value
            }
            (UIEventId::Command, UIEventPhase::End) => String::new(),
            _ => return None,
        };
        let id = id.to_owned();
        let result = session.command(move |session| {
            let index = row.parse().unwrap_or(usize::MAX);
            match id.as_str() {
                "timeline-field-value" => session.timeline_edit_field(&row, &value),
                "timeline-field-next" => session.timeline_cycle_field(&row),
                "timeline-key-time" => session.timeline_set_key_time(index, &value),
                "timeline-key-value" => session.timeline_set_key_value(index, &value),
                _ => session.timeline_remove_key(index),
            }
        })?;
        Some(acacia_editor_ui::actions::result(result))
    }
}
