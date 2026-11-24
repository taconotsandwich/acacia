//! A graph previewed through the runtime that plays it, from the project's
//! imported assets. The preview owns a world of its own, with its own clock, and
//! ends on anything that would make it out of date: its graph being replaced, a
//! project switch, or Play starting or stopping.
//!
//! The inspector's commands reach whichever preview it reads, so stepping, closing,
//! interrupting and reading fall through to the sprite clip's when no graph runs.

use std::path::Path;
use std::sync::Arc;

use acacia_animation3d::components::Animator3D;
use acacia_animation3d::inspection::AnimationPreview;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;

use crate::project;
use crate::session::{
    EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks, PreviewOwnerId, PreviewSubject,
};

use super::inspection::{
    AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedAnimator,
};

/// A behavior graph's leaves are managed code. A preview has no managed runtime, and
/// embedding one would run gameplay outside Play.
const BEHAVIOR_GRAPH_DOMAIN: &str = "acacia.behavior";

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
    /// Preview `graph`, replacing any graph preview already open. If the graph cannot
    /// run the open preview stays.
    pub fn open_animator_preview(
        &mut self,
        graph: AssetId,
    ) -> Result<PreviewOwnerId, AnimationInspectionError> {
        if self.play_inspection_session().is_some() {
            return Err(AnimationInspectionError::PlayRunning);
        }
        if self.graph_domain(graph).as_deref() == Some(BEHAVIOR_GRAPH_DOMAIN) {
            return Err(AnimationInspectionError::RunsInPlay { graph });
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

    /// What domain `graph` is authored in, when it can be read. One that cannot is the
    /// runtime's to refuse, which says why better.
    fn graph_domain(&self, graph: AssetId) -> Option<String> {
        if let Some(document) = self.open_graph_document(graph) {
            return Some(document.domain.key.to_string());
        }
        let (_, _, source) =
            project::open_graph_asset_source(&self.workspace.state, &graph.to_string()).ok()?;
        Some(source.graph().domain.key.to_string())
    }

    /// Run the open preview one frame, `delta` seconds after the last.
    pub fn step_animator_preview(&mut self, delta: f32) -> Result<(), AnimationInspectionError> {
        if let Some((_, preview)) = self.preview_mut::<AnimationPreviewSession>() {
            preview.0.step(delta);
            return Ok(());
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        if self.sprite_preview_owner().is_some() {
            self.advance_animation_preview(delta);
            return Ok(());
        }
        Err(AnimationInspectionError::NoPreview)
    }

    /// End the open preview. Without one there is nothing to end.
    pub fn close_animator_preview(&mut self) {
        let preview = self
            .preview::<AnimationPreviewSession>()
            .map(|(owner, _)| owner);
        if let Some(owner) = preview {
            self.close_preview(owner);
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        if preview.is_none()
            && let Some(owner) = self.sprite_preview_owner()
        {
            self.close_preview(owner);
        }
    }

    /// End what the open preview plays, which then reads `Cancelled`. The preview stays
    /// open, so the result can be read.
    pub fn interrupt_animator_preview(&mut self) -> Result<(), AnimationInspectionError> {
        if let Some((_, preview)) = self.preview_mut::<AnimationPreviewSession>() {
            let animator = preview.0.animator_mut();
            let running: Vec<_> = animator
                .playbacks()
                .entries()
                .map(|entry| entry.handle)
                .filter(|handle| animator.playbacks().is_running(*handle))
                .collect();
            for handle in running {
                animator.stop_playback(handle, PlaybackStop::default());
            }
            preview.0.step(0.0);
            return Ok(());
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        if self.interrupt_sprite_preview() {
            return Ok(());
        }
        Err(AnimationInspectionError::NoPreview)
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
        let Some((_, preview)) = self.preview::<AnimationPreviewSession>() else {
            #[cfg(feature = "editor-package-acacia-animation2d")]
            return self.inspect_sprite_preview(owner);
            #[cfg(not(feature = "editor-package-acacia-animation2d"))]
            return Err(AnimationInspectionError::NoPreview);
        };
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
