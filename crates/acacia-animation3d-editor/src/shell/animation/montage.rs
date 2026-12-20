use acacia_curve::Ease;

use crate::{
    montage_authoring::{
        Montage, MontageEditorSnapshot, MontagePhase, MontagePreviewPlayback, MontageSectionDescriptor, PlaybackStop,
        SlotReplacement,
    },
    presentation::montage::{preview_status, stamp},
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UICollectionRows, UIEvent, UIPresentationCommands};

use acacia_editor_ui::presentation::{flag, text};

use super::{
    DraftFieldAction, DraftFieldTracker, asset_path_label, is_editable_acaciadata_selected, run_preview_action,
};

mod commands;

#[derive(Clone, Default)]
pub(super) struct MontagePanel {
    fields: DraftFieldTracker,
}

impl MontagePanel {
    pub(super) fn cancel(&mut self) {
        self.fields.cancel();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let view = snapshot.extensions.get::<MontageEditorSnapshot>();
        self.fields.set_stamp(view.map(stamp).unwrap_or_default());
        let selected = is_editable_acaciadata_selected::<Montage>(snapshot);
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
        text(commands, document, "montage-create-name", self.fields.name());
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
            ("montage-blend-out", descriptor.blend_out.duration.to_string()),
            ("montage-trigger", descriptor.blend_out_trigger.to_string()),
            ("montage-time", preview.map_or(0.0, |preview| preview.time).to_string()),
        ] {
            let value = self.fields.shown(key, value);
            text(commands, document, key, &value);
        }
        for (key, value) in [
            (
                "montage-root-motion",
                format!("Root motion: {}", if descriptor.root_motion { "on" } else { "off" }),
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
                    UICollectionRow::new(key.clone())
                        .text("owner", section.name.clone())
                        .text("kind", if event.start == event.end { "Marker" } else { "Event" })
                        .text(
                            "name",
                            self.fields.shown_row("montage-event-name", &key, event.name.clone()),
                        )
                        .text(
                            "start",
                            self.fields
                                .shown_row("montage-event-start", &key, event.start.to_string()),
                        )
                        .text(
                            "end",
                            self.fields.shown_row("montage-event-end", &key, event.end.to_string()),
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
    ) -> UICollectionRow {
        let key = index.to_string();
        UICollectionRow::new(key.clone())
            .text(
                "name",
                self.fields
                    .shown_row("montage-section-name", &key, section.name.clone()),
            )
            .text(
                "start",
                self.fields
                    .shown_row("montage-section-start", &key, section.clip_start.to_string()),
            )
            .text(
                "end",
                self.fields
                    .shown_row("montage-section-end", &key, section.clip_end.to_string()),
            )
            .text(
                "rate",
                self.fields
                    .shown_row("montage-section-rate", &key, section.speed.to_string()),
            )
            .text("clip", asset_path_label(snapshot, section.clip.clip_id))
            .text(
                "map",
                section.clip.retarget_map.map_or_else(
                    || "No retarget map".to_owned(),
                    |map| format!("Retarget: {}", asset_path_label(snapshot, map)),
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

    pub(super) fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let id = event.authored_id();
        if !id.starts_with("montage-") {
            return None;
        }
        if id == "montage-create-name" {
            return self.fields.handle_create_name(event);
        }
        let row = acacia_editor_ui::ui_event::item_text_key(event).map(str::to_owned);
        let field = row.as_ref().map_or_else(|| id.to_owned(), |row| format!("{id}#{row}"));
        let (value, expected) = match self.fields.handle_field_event(event, &field, false)? {
            DraftFieldAction::Pending => return Some(Ok(())),
            DraftFieldAction::Commit { value, expected } => (value, expected),
        };
        let id = id.to_owned();
        let name = self.fields.name().to_owned();
        run_preview_action(session, "montage", false, move |session| {
            commands::command(session, &expected, &id, row.as_deref(), &value, &name)
        })
    }
}

fn curve_label(curve: Ease) -> &'static str {
    match curve {
        Ease::Linear => "Linear",
        Ease::InQuad => "Ease in",
        Ease::OutQuad => "Ease out",
        Ease::InOutQuad => "Ease in and out",
        other => other.built_in_name().unwrap_or("Custom"),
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
