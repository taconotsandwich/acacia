//! The tween's file fact, new asset and preview rows.

use acacia_editor::package::{FileFact, FileFactsProvider, NewAssetProvider, SessionFieldProvider};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::{EditorPanelSnapshot, InspectorField, TimelinePanelView};

use crate::project;

use super::TweenEditing;
use super::preview::{read_tween_motion, read_tween_preview, set_tween_preview_field};
use crate::motion_paths::TweenMotionView;

const PACKAGE: &str = "acacia-tweening";

/// The prefix of the preview rows' field keys.
const PREVIEW_FIELDS: &str = "tween-preview:";

/// The selected tween, parsed from its source for the Timeline panel, with
/// the inspector rows of its preview bindings.
struct TweenPanelFact {
    view: TimelinePanelView,
    preview_fields: Vec<InspectorField>,
    motion: Option<TweenMotionView>,
}

impl FileFact for TweenPanelFact {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot) {
        let Self {
            view,
            preview_fields,
            motion,
        } = *self;
        if snapshot.inspector_target_type == "asset" && view.is_tween && view.asset_id == snapshot.inspector_target_id {
            snapshot.inspector_fields.extend(preview_fields.iter().cloned());
            if let Some(section) = snapshot
                .inspector_sections
                .iter_mut()
                .find(|section| section.title == "Tween")
            {
                section.fields.extend(preview_fields);
            }
        }
        snapshot.timeline_panel = Some(view);
        match motion {
            Some(motion) => snapshot.extensions.insert(motion),
            None => snapshot.extensions.remove::<TweenMotionView>(),
        }
    }
}

const TWEEN_PANEL: FileFactsProvider = FileFactsProvider {
    package: PACKAGE,
    read: read_tween_panel,
    of: published_tween_panel,
};

fn read_tween_panel(session: &EditorSession) -> Option<Box<dyn FileFact>> {
    let mut view = project::selected_tween_view(session.editor_state())?;
    let preview_fields = if view.is_tween {
        read_tween_preview(session, &mut view)
    } else {
        Vec::new()
    };
    let motion = view.is_tween.then(|| read_tween_motion(session)).flatten();
    Some(Box::new(TweenPanelFact {
        view,
        preview_fields,
        motion,
    }))
}

fn published_tween_panel(snapshot: &EditorPanelSnapshot) -> Option<Box<dyn FileFact>> {
    let view = snapshot.timeline_panel.clone().filter(|view| view.is_tween)?;
    let preview_fields = snapshot
        .inspector_fields
        .iter()
        .filter(|field| field.field_key.starts_with(PREVIEW_FIELDS))
        .cloned()
        .collect();
    let motion = snapshot.extensions.get::<TweenMotionView>().cloned();
    Some(Box::new(TweenPanelFact {
        view,
        preview_fields,
        motion,
    }))
}

/// A tween from the asset browser; tweens have no create route.
const NEW_TWEEN: NewAssetProvider = NewAssetProvider {
    package: PACKAGE,
    kind: "tween",
    create: create_tween,
    create_route: None,
};

fn create_tween(session: &mut EditorSession, name: &str) -> (EditorCommandResult, Option<String>) {
    session.create_tween(name)
}

/// The preview bindings' rows, kept in the session.
const TWEEN_PREVIEW_FIELDS: SessionFieldProvider = SessionFieldProvider {
    package: PACKAGE,
    prefix: PREVIEW_FIELDS,
    set: set_tween_preview_field,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TWEEN_PANEL);
    registry.add(NEW_TWEEN);
    registry.add(TWEEN_PREVIEW_FIELDS);
}
