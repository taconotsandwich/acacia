//! The timeline's file fact and scene preview.

use crate::package::{
    FILE_FACTS, FileFact, FileFactsProvider, SCENE_PREVIEWS, ScenePreviewProvider,
};
use crate::project;
use crate::session::EditorSession;
use crate::state::{EditorPanelSnapshot, TimelinePanelView};

const PACKAGE: &str = "acacia-timeline";

/// The selected timeline, parsed from its source for the Timeline panel.
struct TimelinePanelFact(TimelinePanelView);

impl FileFact for TimelinePanelFact {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot) {
        snapshot.timeline_panel = Some(self.0);
    }
}

#[linkme::distributed_slice(FILE_FACTS)]
static TIMELINE_PANEL: FileFactsProvider = FileFactsProvider {
    package: PACKAGE,
    read: read_timeline_panel,
    of: published_timeline_panel,
};

fn read_timeline_panel(session: &EditorSession) -> Option<Box<dyn FileFact>> {
    let view = project::selected_timeline_view(&session.workspace.state)?;
    Some(Box::new(TimelinePanelFact(view)))
}

fn published_timeline_panel(snapshot: &EditorPanelSnapshot) -> Option<Box<dyn FileFact>> {
    let view = snapshot
        .timeline_panel
        .clone()
        .filter(|view| !view.is_tween)?;
    Some(Box::new(TimelinePanelFact(view)))
}

#[linkme::distributed_slice(SCENE_PREVIEWS)]
static TIMELINE_PREVIEW: ScenePreviewProvider = ScenePreviewProvider {
    package: PACKAGE,
    scene_at: EditorSession::preview_timeline_scene,
    scrub: scrub_timeline,
    stop: EditorSession::stop_timeline_preview,
    time: EditorSession::timeline_preview_time,
};

fn scrub_timeline(session: &mut EditorSession, time: f32) {
    session.scrub_timeline(time);
}
