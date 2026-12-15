//! The Animation panel's side of the sprite clip preview: telling the session what
//! the panel shows, moving the preview on as frames pass, and the buttons around
//! it. The animator itself, and everything about how a clip plays, is the session's.

use std::sync::Arc;

use crate::session::{SpriteFrames, SpritePreviewing};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiElementId, UiEventId, UiEventPhase};
use acacia_ui_script::{UiActionEvent, UiPresentationSnapshot};

use acacia_editor_ui::{
    elements::Elements,
    reference_field::{ReferenceField, ReferenceTarget},
    thumbnails::{ThumbnailTarget, clip, shown},
};

/// How often a playing preview asks for a frame. A clip's frame shorter than this
/// can pass without showing, though the animator still lands where it should.
const FRAME_SECONDS: f64 = 1.0 / 30.0;

const SPRITE_ASSET_KIND: &str = "acacia.render2d.sprite";

#[derive(Clone, Default)]
pub(super) struct Preview {
    /// Whether the panel shows, what it showed, and whether Play ran, when the session
    /// last heard. Play ends the preview, so the session hears again when it stops.
    following: (bool, String, bool),
    /// When a playing preview was last moved on.
    clock: Option<f64>,
}

impl Preview {
    /// Keep the session's preview on what the panel shows and move it on by the
    /// time since the last frame. Returns whether that changed anything shown.
    pub(super) fn drive(&mut self, now: f64, visible: bool, session: &SessionHandle) -> bool {
        let snapshot = session.read().snapshot;
        let following = (
            visible,
            snapshot.animation_selection.context.clone(),
            snapshot.play_session_state.is_active(),
        );
        let changed = self.following != following;
        if changed {
            self.following = following;
            session.with_session(move |session| session.sync_animation_preview(visible));
        }
        if !self.playing(session) {
            self.clock = None;
            return changed;
        }
        let seconds = (now - self.clock.replace(now).unwrap_or(now)) as f32;
        session.update_session(move |session| session.advance_animation_preview(seconds)) || changed
    }

    fn playing(&self, session: &SessionHandle) -> bool {
        self.following.0
            && session
                .read()
                .snapshot
                .animation_preview
                .as_ref()
                .is_some_and(|preview| preview.playing)
    }

    /// Nothing else asks for frames while only time is passing.
    pub(super) fn next_expiry(&self, session: &SessionHandle) -> Option<f64> {
        self.playing(session).then_some(FRAME_SECONDS)
    }
}

/// Run what a transport or clip button stands for.
pub(super) fn command(
    id: &str,
    session: &SessionHandle,
) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
    match id {
        "animation-preview-play" => {
            session.with_session(|session| session.play_animation_preview())?;
            return Some(Ok(()));
        }
        "animation-preview-pause" => {
            session.with_session(|session| session.pause_animation_preview())?;
            return Some(Ok(()));
        }
        "animation-preview-restart" => {
            session.with_session(|session| session.restart_animation_preview())?;
            return Some(Ok(()));
        }
        _ => {}
    }
    let snapshot = session.read().snapshot;
    let frame = snapshot.animation_selection.duration_stamp.clone();
    let clip = snapshot.animation_selection.clip_stamp.clone();
    let result = match id {
        "animation-frame-earlier" => session.command(move |session| session.move_animation_frame(&frame, -1)),
        "animation-frame-later" => session.command(move |session| session.move_animation_frame(&frame, 1)),
        "animation-frame-add" => session.command(move |session| session.add_animation_frame(&clip)),
        "animation-frame-remove" => session.command(move |session| session.remove_animation_frame(&frame)),
        _ => {
            let direction = id.strip_prefix("animation-direction-")?.to_owned();
            session.command(move |session| session.set_animation_direction(&clip, &direction))
        }
    }?;
    Some(acacia_editor_ui::actions::result(result))
}

/// The selected frame's sprite, as the frame the picker opened on left it.
struct FrameSprite {
    stamp: String,
}

impl ReferenceTarget for FrameSprite {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        let selection = &snapshot.animation_selection;
        selection.key_duration_editable && selection.duration_stamp == self.stamp
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
        let stamp = self.stamp.clone();
        let value = value.to_owned();
        let result = session
            .command(move |session| session.set_animation_frame_sprite(&stamp, &value))
            .ok_or_else(|| acacia_editor_ui::actions::ShellActionError::message("The editor session stopped."))?;
        acacia_editor_ui::actions::result(result)
    }
}

/// The picker a press on the frame's sprite button asks to open, and its anchor.
pub(super) fn reference_field(event: &UiActionEvent, session: &SessionHandle) -> Option<(ReferenceField, UiElementId)> {
    if event.authored_id() != "animation-frame-sprite" || event.what() != (UiEventId::Command, UiEventPhase::End) {
        return None;
    }
    let snapshot = session.read().snapshot;
    let selection = &snapshot.animation_selection;
    let field = ReferenceField {
        kind: "asset".into(),
        filter: SPRITE_ASSET_KIND.into(),
        value: selection
            .selected
            .as_ref()
            .map_or(String::new(), |key| key.sprite_asset.clone()),
        target: Arc::new(FrameSprite {
            stamp: selection.duration_stamp.clone(),
        }),
    };
    Some((field, event.source()))
}

/// The image of the frame the preview is on.
pub(super) fn thumbnails(
    canvas: acacia_core::Entity,
    snapshot: &UiPresentationSnapshot,
    editor: &EditorPanelSnapshot,
    elements: &Elements,
) -> Vec<ThumbnailTarget> {
    let (Some(image), Some(container)) = (
        elements.get("animation-preview-image"),
        elements.get("animation-preview-sprite"),
    ) else {
        return Vec::new();
    };
    let Some(asset) = editor
        .animation_preview
        .as_ref()
        .map(|preview| preview.frame_asset.as_str())
        .filter(|asset| !asset.is_empty())
    else {
        return Vec::new();
    };
    let Some(area) = clip(snapshot, Some(container)) else {
        return Vec::new();
    };
    if !shown(snapshot, &area, container) {
        return Vec::new();
    }
    vec![ThumbnailTarget {
        canvas,
        image,
        container,
        project: editor.project_path.clone(),
        asset: asset.to_owned(),
    }]
}
