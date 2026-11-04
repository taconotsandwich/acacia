//! A graph previewed through the runtime that plays it, from the project's
//! imported assets. The preview owns a world of its own, with its own clock, and
//! ends on anything that would make it out of date: its graph being replaced, a
//! project switch, or Play starting or stopping.

use std::path::Path;
use std::sync::Arc;

use acacia_animation3d::components::Animator3D;
use acacia_animation3d::inspection::AnimationPreview;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;

use crate::session::{
    EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks, PreviewOwnerId, PreviewSubject,
};

use super::inspection::{
    AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedAnimator,
};

pub(super) struct AnimationPreviewSession(AnimationPreview);

impl std::fmt::Debug for AnimationPreviewSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AnimationPreviewSession")
            .field("graph", &self.0.graph())
            .field("revision", &self.0.revision())
            .field("frame", &self.0.frame())
            .finish()
    }
}

/// The preview runs in a world of its own, so the document closing around it takes
/// nothing from it, and following one of its rows to an asset does just that.
impl PreviewHooks for AnimationPreviewSession {
    fn on_event(
        &mut self,
        event: PreviewEvent,
        _session: &mut EditorSession,
    ) -> PreviewDisposition {
        if event == PreviewEvent::DocumentClosed {
            return PreviewDisposition::Keep;
        }
        PreviewDisposition::TearDown
    }
}

impl EditorSession {
    /// Preview `graph`, replacing any preview already open. If the graph cannot run
    /// the open preview stays.
    pub fn open_animator_preview(
        &mut self,
        graph: AssetId,
    ) -> Result<PreviewOwnerId, AnimationInspectionError> {
        if self.play_inspection_session().is_some() {
            return Err(AnimationInspectionError::PlayRunning);
        }
        let project = self.project_path().to_owned();
        let preview = AnimationPreview::open(graph, |server| {
            if project.is_empty() {
                return Err("no project is open".to_owned());
            }
            let store =
                ProjectImportStore::open(Path::new(&project)).map_err(|error| error.to_string())?;
            acacia_loader::development::mount_project_imports(
                server,
                Arc::new(store),
                ImportTarget::editor(),
            )
            .map_err(|error| error.to_string())
        })?;
        if let Some((replaced, _)) = self.preview::<AnimationPreviewSession>() {
            self.close_preview(replaced);
        }
        Ok(self.open_preview(
            "animation",
            PreviewSubject::Asset(graph),
            Box::new(AnimationPreviewSession(preview)),
        ))
    }

    /// Run the open preview one frame, `delta` seconds after the last.
    pub fn step_animator_preview(&mut self, delta: f32) -> Result<(), AnimationInspectionError> {
        let (_, preview) = self
            .preview_mut::<AnimationPreviewSession>()
            .ok_or(AnimationInspectionError::NoPreview)?;
        preview.0.step(delta);
        Ok(())
    }

    /// End the open preview. Without one there is nothing to end.
    pub fn close_animator_preview(&mut self) {
        if let Some((owner, _)) = self.preview::<AnimationPreviewSession>() {
            self.close_preview(owner);
        }
    }

    /// Reach the open preview's animator, to play what it should show.
    pub fn drive_animator_preview<R>(
        &mut self,
        drive: impl FnOnce(&mut Animator3D) -> R,
    ) -> Result<R, AnimationInspectionError> {
        let (_, preview) = self
            .preview_mut::<AnimationPreviewSession>()
            .ok_or(AnimationInspectionError::NoPreview)?;
        Ok(drive(preview.0.animator_mut()))
    }

    /// A reading of the open preview, while it still runs the graph as authored.
    pub(super) fn inspect_animator_preview(
        &self,
        owner: PreviewOwnerId,
    ) -> Result<AnimationInspection, AnimationInspectionError> {
        let (_, preview) = self
            .preview::<AnimationPreviewSession>()
            .ok_or(AnimationInspectionError::NoPreview)?;
        let preview = &preview.0;
        self.authored_animation_graph(preview.graph(), preview.revision())?;
        Ok(AnimationInspection {
            source: AnimationInspectionSource::Preview(owner),
            frame: preview.frame(),
            animators: preview
                .inspection()
                .map(|inspection| InspectedAnimator {
                    entity: preview.entity(),
                    inspection,
                })
                .into_iter()
                .collect(),
            sprites: Vec::new(),
            history: preview.history(),
        })
    }
}
