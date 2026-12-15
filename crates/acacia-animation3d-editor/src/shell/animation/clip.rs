use std::sync::Arc;

use crate::{
    presentation::clip_preview::{clip_output_rows, clip_preview_stale, clip_skeleton_label, selected_clip_preview},
    retarget_authoring::AnimationClip,
    session::ClipPreviewing,
};
use acacia_core::Asset;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIDocumentInstanceId, UIElementId, UIEventId, UIEventPhase};
use acacia_ui_script::{UIActionEvent, UICollectionRow, UICollectionRows, UIPresentationCommands};

use acacia_editor_ui::{
    presentation::{flag, text},
    reference_field::{ReferenceField, ReferenceTarget},
};

/// One frame's worth of a running clock.
const TICK: f64 = 1.0 / 60.0;

/// What runs the clip preview's clock: this script's, and only while the panel
/// that can stop it is showing.
#[derive(Clone, Default)]
pub(super) struct ClipPlayback {
    last: Option<f64>,
}

impl ClipPlayback {
    pub(super) fn update(&mut self, visible: bool, now: f64, session: &SessionHandle) -> bool {
        let snapshot = session.read().snapshot;
        if clip_preview_stale(&snapshot) {
            self.last = None;
            session.with_session(|session| session.sync_clip_preview());
            return true;
        }
        if !selected_clip_preview(&snapshot).is_some_and(|preview| preview.playing) {
            self.last = None;
            return false;
        }
        if !visible {
            self.last = None;
            session.with_session(|session| session.pause_clip_preview());
            return true;
        }
        let Some(last) = self.last.replace(now) else {
            return false;
        };
        let seconds = (now - last) as f32;
        session.with_session(move |session| session.advance_clip_preview(seconds));
        true
    }

    pub(super) fn next_expiry(session: &SessionHandle) -> Option<f64> {
        let snapshot = session.read().snapshot;
        selected_clip_preview(&snapshot)
            .is_some_and(|preview| preview.playing)
            .then_some(TICK)
    }

    pub(super) fn handle(
        event: &UIActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if event.what() != (UIEventId::Command, UIEventPhase::End) {
            return None;
        }
        match event.authored_id() {
            "animation-play" => {
                let snapshot = session.read().snapshot;
                let playing = selected_clip_preview(&snapshot).is_some_and(|preview| preview.playing);
                session.with_session(move |session| {
                    if playing {
                        session.pause_clip_preview();
                    } else {
                        session.play_clip_preview();
                    }
                });
            }
            "animation-stop" => {
                session.with_session(|session| session.stop_clip_preview());
            }
            "animation-preview-skeleton" => {
                session.with_session(|session| session.cycle_clip_preview_skeleton());
            }
            _ => return None,
        }
        Some(Ok(()))
    }
}

/// The clip the panel shows is the selected asset. A glTF's clips have no row
/// in the asset browser, so the panel lists every clip the project holds.
struct SelectedClip;

impl ReferenceTarget for SelectedClip {
    fn current(&self, _snapshot: &EditorPanelSnapshot) -> bool {
        true
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
        let value = value.to_owned();
        session
            .command(move |session| {
                if value.is_empty() {
                    session.clear_selection()
                } else {
                    session.select_asset(&value)
                }
            })
            .map(acacia_editor_ui::actions::result)
            .unwrap_or_else(|| {
                Err(acacia_editor_ui::actions::ShellActionError::refused(
                    "Editor session has stopped.",
                ))
            })
    }
}

/// The clip picker a press on the panel's clip button asks to open.
pub(super) fn reference_field(event: &UIActionEvent, session: &SessionHandle) -> Option<(ReferenceField, UIElementId)> {
    if event.authored_id() != "animation-clip-choice" || event.what() != (UIEventId::Command, UIEventPhase::End) {
        return None;
    }
    let field = ReferenceField {
        kind: "asset".into(),
        filter: AnimationClip::TYPE_NAME.into(),
        value: session.read().snapshot.selected_asset_id.clone(),
        target: Arc::new(SelectedClip),
    };
    Some((field, event.source()))
}

/// The selected clip's name, for the button that changes it.
fn selected_clip_label(snapshot: &EditorPanelSnapshot) -> &str {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id && asset.kind == AnimationClip::TYPE_NAME)
        .map_or("Choose clip", |asset| asset.name.as_str())
}

pub(super) fn publish(
    commands: &mut UIPresentationCommands,
    document: UIDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    collections: &mut UICollectionRows,
) {
    flag(commands, document, "animation-clip-choosable", true);
    text(
        commands,
        document,
        "animation-clip-label",
        selected_clip_label(snapshot),
    );
    let preview = selected_clip_preview(snapshot);
    flag(commands, document, "animation-clip-preview", preview.is_some());
    let play = preview.is_some_and(|preview| preview.playing);
    text(
        commands,
        document,
        "animation-play-label",
        if play { "Pause" } else { "Play" },
    );
    let time = preview.map_or(String::new(), |preview| {
        format!("{:.3} / {:.3} s", preview.frame.time, preview.facts.duration)
    });
    text(commands, document, "animation-preview-time", &time);
    let skeleton = preview.map_or(String::new(), |preview| clip_skeleton_label(snapshot, preview));
    text(commands, document, "animation-preview-skeleton", &skeleton);
    collections.publish(
        commands,
        document,
        "animation-outputs",
        clip_output_rows(snapshot)
            .iter()
            .map(|row| {
                UICollectionRow::new(&row.id)
                    .text("label", &row.label)
                    .text("value", &row.value)
            })
            .collect(),
    );
}
