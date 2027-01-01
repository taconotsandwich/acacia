//! The authored worlds the scene and game views show, so an edit that only
//! changes values of nodes changes them there instead of loading the world
//! again.

use acacia_editor::session::EditorSession;
use acacia_editor::state::{AuthoredWorld, EditorStateError};

use super::{RenderCoordinator, RenderState, VIEWPORT_SETTLE_FRAME_REQUESTS, request_frames};
use crate::world_view::{WorldView, WorldViewError};

/// The world each view was last given, while it still shows that one. A view
/// given any other world, or one whose contents changed apart from the
/// authored nodes, is forgotten here and next loads the world.
#[derive(Default)]
pub(super) struct ShownWorlds {
    pub viewport: Option<AuthoredWorld>,
    pub game_view: Option<AuthoredWorld>,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ShowWorldError {
    #[error("serialize failed: {0}")]
    Serialize(#[from] EditorStateError),
    #[error("reload failed: {0}")]
    Reload(#[from] WorldViewError),
}

impl RenderCoordinator {
    /// Show the nodes that `authored` edited in both views. False when either
    /// needs the world loaded again: it shows another world, more than the
    /// transforms and component values of nodes changed, nothing did and the
    /// edit was to something the nodes only name, or the view keeps something
    /// only a load restarts.
    pub(super) fn edit_shown_nodes(&self, authored: &AuthoredWorld) -> bool {
        let mut state = self.state_mut();
        let RenderState {
            views: Some(views),
            shown,
            viewport_requests,
            game_view_requests,
            ..
        } = &mut *state
        else {
            return false;
        };
        let edits = |shown: &Option<AuthoredWorld>| shown.as_ref().and_then(|shown| authored.edits_since(shown));
        let (Some(viewport_edits), Some(game_view_edits)) = (edits(&shown.viewport), edits(&shown.game_view)) else {
            return false;
        };
        if viewport_edits.is_empty()
            || !views.viewport.edit_nodes(&viewport_edits)
            || !views.game_view.edit_nodes(&game_view_edits)
        {
            *shown = ShownWorlds::default();
            return false;
        }
        shown.viewport = Some(authored.clone());
        shown.game_view = Some(authored.clone());
        request_frames(viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        true
    }

    /// Note that both views show the session's world.
    pub(super) fn note_shown_world(&self, session: &EditorSession) {
        let authored = session.authored_world();
        self.state_mut().shown = ShownWorlds {
            viewport: authored.clone(),
            game_view: authored,
        };
    }
}

/// Bring the game view to the session's world before it draws a frame: by the
/// nodes edited since it last did, or by loading the world.
pub(super) fn show_in_game_view(
    session: &EditorSession,
    renderer: &mut dyn WorldView,
    shown: &mut Option<AuthoredWorld>,
) -> Result<(), ShowWorldError> {
    let authored = session.authored_world();
    let worlds = authored.as_ref().zip(shown.as_ref());
    if worlds
        .and_then(|(authored, shown)| authored.edits_since(shown))
        .is_some_and(|edits| renderer.edit_nodes(&edits))
    {
        *shown = authored;
        return Ok(());
    }
    *shown = None;
    renderer.reload_runtime_world(&session.to_node_file()?)?;
    *shown = authored;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/shown_worlds.rs"]
mod tests;
