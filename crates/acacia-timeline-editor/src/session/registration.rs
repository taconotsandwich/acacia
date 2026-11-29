//! The timeline's file fact, new asset and scene preview.

use acacia_editor::host::command_response;
use acacia_editor::host::route_args::{request_number, string_arg};
use acacia_editor::package::{FileFact, FileFactsProvider, NewAssetProvider, ScenePreviewProvider};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::{EditorPanelSnapshot, TimelinePanelView};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

use crate::project;

use super::{TimelineEditing, TimelineScrub};

const PACKAGE: &str = "acacia-timeline";

/// The selected timeline, parsed from its source for the Timeline panel.
struct TimelinePanelFact(TimelinePanelView);

impl FileFact for TimelinePanelFact {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot) {
        snapshot.timeline_panel = Some(self.0);
    }
}

const TIMELINE_PANEL: FileFactsProvider = FileFactsProvider {
    package: PACKAGE,
    read: read_timeline_panel,
    of: published_timeline_panel,
};

fn read_timeline_panel(session: &EditorSession) -> Option<Box<dyn FileFact>> {
    let view = project::selected_timeline_view(session.editor_state())?;
    Some(Box::new(TimelinePanelFact(view)))
}

fn published_timeline_panel(snapshot: &EditorPanelSnapshot) -> Option<Box<dyn FileFact>> {
    let view = snapshot
        .timeline_panel
        .clone()
        .filter(|view| !view.is_tween)?;
    Some(Box::new(TimelinePanelFact(view)))
}

/// A timeline from the asset browser, or from its create route.
const NEW_TIMELINE: NewAssetProvider = NewAssetProvider {
    package: PACKAGE,
    kind: "timeline",
    create: create_timeline,
    create_route: Some(create_timeline_route),
};

fn create_timeline(
    session: &mut EditorSession,
    name: &str,
) -> (EditorCommandResult, Option<String>) {
    session.create_timeline(name, 5.0)
}

fn create_timeline_route(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let name = match string_arg(request, "name") {
        Ok(name) => name,
        Err(response) => return response,
    };
    let duration = request_number(request, "duration").unwrap_or(5.0) as f32;
    let (result, path) = session.create_timeline(&name, duration);
    command_response(result, path.map(EditorHostValue::String))
}

const TIMELINE_PREVIEW: ScenePreviewProvider = ScenePreviewProvider {
    package: PACKAGE,
    scene_at: <EditorSession as TimelineEditing>::preview_timeline_scene,
    scrub: scrub_timeline,
    stop: <EditorSession as TimelineScrub>::stop_timeline_preview,
    time: <EditorSession as TimelineScrub>::timeline_preview_time,
};

fn scrub_timeline(session: &mut EditorSession, time: f32) {
    session.scrub_timeline(time);
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TIMELINE_PANEL);
    registry.add(NEW_TIMELINE);
    registry.add(TIMELINE_PREVIEW);
}
