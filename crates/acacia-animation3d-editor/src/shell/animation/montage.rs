use std::collections::BTreeMap;

use crate::{
    montage_authoring::{
        BlendCurve, Montage, MontageEditorSnapshot, MontagePhase, MontagePreviewPlayback,
        MontageSectionDescriptor, PlaybackStop, SlotReplacement,
    },
    presentation::montage::{preview_status, stamp},
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};

use acacia_editor_ui::presentation::{flag, text};

mod commands;

#[derive(Clone, Default)]
pub(super) struct MontagePanel {
    stamp: String,
    /// What each field holds while it is being typed in, and the draft it was
    /// typed against. A field in a row is named `id#row`.
    drafts: BTreeMap<String, (String, String)>,
    name: String,
}

impl MontagePanel {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        let view = snapshot.extensions.get::<MontageEditorSnapshot>();
        self.stamp = view.map(stamp).unwrap_or_default();
        let selected = snapshot.assets.iter().any(|asset| {
            asset.id == snapshot.selected_asset_id
                && asset.kind == Montage::TYPE_NAME
                && !asset.path.contains('#')
                && asset.path.ends_with(".acaciadata")
        });
        for (key, value) in [
            ("montage-open", view.is_some()),
            ("montage-closed", view.is_none()),
            ("montage-selected", selected),
            (
                "montage-apply",
                view.is_some_and(|view| view.dirty && view.validation.is_ok()),
            ),
            ("montage-undo", view.is_some_and(|view| view.can_undo)),
            ("montage-redo", view.is_some_and(|view| view.can_redo)),
        ] {
            flag(commands, document, key, value);
        }
        text(commands, document, "montage-create-name", &self.name);
        let Some(view) = view else {
            collections.publish(commands, document, "montage-sections", Vec::new());
            collections.publish(commands, document, "montage-events", Vec::new());
            return;
        };
        let descriptor = &view.descriptor;
        text(
            commands,
            document,
            "montage-name",
            &view.source_path.display().to_string(),
        );
        text(
            commands,
            document,
            "montage-status",
            match &view.validation {
                Ok(()) if view.dirty => "Valid draft. Apply saves one undoable asset edit.",
                Ok(()) => "Valid montage. The first section is where playback enters.",
                Err(error) => error,
            },
        );
        let preview = view.preview.as_ref().ok();
        for (key, value) in [
            ("montage-slot", descriptor.slot.clone()),
            ("montage-blend-in", descriptor.blend_in.duration.to_string()),
            (
                "montage-blend-out",
                descriptor.blend_out.duration.to_string(),
            ),
            ("montage-trigger", descriptor.blend_out_trigger.to_string()),
            (
                "montage-time",
                preview.map_or(0.0, |preview| preview.time).to_string(),
            ),
        ] {
            let value = self.shown(key, value);
            text(commands, document, key, &value);
        }
        for (key, value) in [
            (
                "montage-root-motion",
                format!(
                    "Root motion: {}",
                    if descriptor.root_motion { "on" } else { "off" }
                ),
            ),
            (
                "montage-blend-in-curve",
                curve_label(descriptor.blend_in.curve).to_owned(),
            ),
            (
                "montage-blend-out-curve",
                curve_label(descriptor.blend_out.curve).to_owned(),
            ),
            (
                "montage-replacement",
                format!(
                    "When the slot is held: {}",
                    match descriptor.interruption.replacement {
                        SlotReplacement::Reject => "keep it, refuse this one",
                        SlotReplacement::BlendOut => "blend it out",
                        SlotReplacement::Cut => "cut it",
                    }
                ),
            ),
            (
                "montage-owner-exit",
                format!(
                    "When the owner ends: {}",
                    stop_label(descriptor.interruption.on_owner_exit)
                ),
            ),
        ] {
            text(commands, document, key, &value);
        }
        let (status, active, outgoing) = match &view.preview {
            Ok(preview) => (
                format!(
                    "{} Playback: {:?}, contribution: {:?}. Refused interruptions: {}.",
                    preview_status(preview),
                    preview.result,
                    preview.contribution,
                    preview.refused
                ),
                preview
                    .active
                    .as_ref()
                    .map_or_else(|| "Nothing is playing.".to_owned(), active_label),
                preview
                    .outgoing
                    .iter()
                    .map(outgoing_label)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Err(error) => (error.clone(), String::new(), String::new()),
        };
        text(commands, document, "montage-preview-status", &status);
        text(commands, document, "montage-preview-active", &active);
        text(
            commands,
            document,
            "montage-preview-outgoing",
            &if outgoing.is_empty() {
                "Outgoing: none".to_owned()
            } else {
                format!("Outgoing: {outgoing}")
            },
        );
        collections.publish(
            commands,
            document,
            "montage-sections",
            descriptor
                .sections
                .iter()
                .enumerate()
                .map(|(index, section)| self.section_row(snapshot, index, section))
                .collect(),
        );
        collections.publish(
            commands,
            document,
            "montage-events",
            descriptor
                .sections
                .iter()
                .enumerate()
                .flat_map(|(index, section)| {
                    section
                        .events
                        .iter()
                        .enumerate()
                        .map(move |(event_index, event)| (index, section, event_index, event))
                })
                .map(|(section_index, section, index, event)| {
                    let key = format!("{section_index}:{index}");
                    UiCollectionRow::new(key.clone())
                        .text("owner", section.name.clone())
                        .text(
                            "kind",
                            if event.start == event.end {
                                "Marker"
                            } else {
                                "Event"
                            },
                        )
                        .text(
                            "name",
                            self.shown_row("montage-event-name", &key, event.name.clone()),
                        )
                        .text(
                            "start",
                            self.shown_row("montage-event-start", &key, event.start.to_string()),
                        )
                        .text(
                            "end",
                            self.shown_row("montage-event-end", &key, event.end.to_string()),
                        )
                })
                .collect(),
        );
    }

    fn section_row(
        &self,
        snapshot: &EditorPanelSnapshot,
        index: usize,
        section: &MontageSectionDescriptor,
    ) -> UiCollectionRow {
        let key = index.to_string();
        let asset_label = |id: AssetId| {
            let id = id.to_string();
            snapshot
                .assets
                .iter()
                .find(|asset| asset.id == id)
                .map_or(id.clone(), |asset| asset.path.clone())
        };
        UiCollectionRow::new(key.clone())
            .text(
                "name",
                self.shown_row("montage-section-name", &key, section.name.clone()),
            )
            .text(
                "start",
                self.shown_row(
                    "montage-section-start",
                    &key,
                    section.clip_start.to_string(),
                ),
            )
            .text(
                "end",
                self.shown_row("montage-section-end", &key, section.clip_end.to_string()),
            )
            .text(
                "rate",
                self.shown_row("montage-section-rate", &key, section.speed.to_string()),
            )
            .text("clip", asset_label(section.clip.clip_id))
            .text(
                "map",
                section.clip.retarget_map.map_or_else(
                    || "No retarget map".to_owned(),
                    |map| format!("Retarget: {}", asset_label(map)),
                ),
            )
            .text(
                "next",
                section
                    .next_section
                    .as_ref()
                    .map_or_else(|| "Then: end".to_owned(), |next| format!("Then: {next}")),
            )
    }

    fn shown(&self, key: &str, value: String) -> String {
        self.drafts.get(key).map_or(value, |draft| draft.0.clone())
    }

    fn shown_row(&self, id: &str, row: &str, value: String) -> String {
        self.shown(&format!("{id}#{row}"), value)
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if !id.starts_with("montage-") {
            return None;
        }
        if id == "montage-create-name" {
            if event.what() == (UiEventId::Change, UiEventPhase::End) {
                self.name = event.text()?.to_owned();
            }
            return Some(Ok(()));
        }
        let row = event.item_text_key().map(str::to_owned);
        let field = row
            .as_ref()
            .map_or_else(|| id.to_owned(), |row| format!("{id}#{row}"));
        // A field holds a draft from the first keystroke, so one only visited edits nothing.
        if event.what() == (UiEventId::Focus, UiEventPhase::Start) {
            return Some(Ok(()));
        }
        if event.what() == (UiEventId::Change, UiEventPhase::End) {
            if let Some(value) = event.text() {
                let draft = self
                    .drafts
                    .entry(field)
                    .or_insert_with(|| (String::new(), self.stamp.clone()));
                draft.0 = value.to_owned();
            }
            return Some(Ok(()));
        }
        if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            self.drafts.remove(&field);
            return Some(Ok(()));
        }
        let (value, expected) = if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End)
        ) {
            self.drafts.remove(&field)?
        } else if event.what() == (UiEventId::Command, UiEventPhase::End) {
            (String::new(), self.stamp.clone())
        } else {
            return None;
        };
        let id = id.to_owned();
        let name = self.name.clone();
        let result = session.command(move |session| {
            match commands::command(session, &expected, &id, row.as_deref(), &value, &name) {
                Ok(result) => result,
                Err(message) => EditorCommandResult::failed(
                    message,
                    "montage",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Inspector],
                ),
            }
        })?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(acacia_editor_ui::actions::result(result))
    }
}

fn curve_label(curve: BlendCurve) -> &'static str {
    match curve {
        BlendCurve::Linear => "Linear",
        BlendCurve::EaseIn => "Ease in",
        BlendCurve::EaseOut => "Ease out",
        BlendCurve::EaseInOut => "Ease in and out",
    }
}

fn stop_label(stop: PlaybackStop) -> &'static str {
    match stop {
        PlaybackStop::BlendOut => "blend out",
        PlaybackStop::Immediate => "stop at once",
    }
}

fn phase_label(phase: MontagePhase) -> &'static str {
    match phase {
        MontagePhase::BlendIn => "blending in",
        MontagePhase::Playing => "playing",
        MontagePhase::BlendOut => "blending out",
        MontagePhase::Finished => "finished",
    }
}

fn active_label(playback: &MontagePreviewPlayback) -> String {
    format!(
        "Current: {}. Queued: {}. Weight: {:.2}, {}.",
        playback.section,
        playback.queued.as_deref().unwrap_or("none"),
        playback.weight,
        phase_label(playback.phase)
    )
}

fn outgoing_label(playback: &MontagePreviewPlayback) -> String {
    format!(
        "{} at weight {:.2}, {}",
        playback.section,
        playback.weight,
        phase_label(playback.phase)
    )
}
