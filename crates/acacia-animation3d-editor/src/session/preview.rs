//! A graph previewed through the runtime that plays it, from the project's
//! imported assets. The preview owns a world of its own, with its own clock, and
//! ends on anything that would make it out of date: its graph being replaced, a
//! project switch, or Play starting or stopping.
//!
//! The inspector's commands reach whichever preview it reads, so stepping, closing,
//! interrupting and reading fall through to the sprite clip's when no graph runs.

#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
#[cfg(feature = "graph")]
use std::path::Path;
#[cfg(feature = "graph")]
use std::sync::Arc;

use acacia_animation3d::components::Animator3D;
#[cfg(feature = "graph")]
use acacia_animation3d::inspection::{AnimationPreview, AnimationPreviewError};
#[cfg(feature = "graph")]
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
#[cfg(feature = "graph")]
use acacia_core::playback::PlaybackStop;
#[cfg(feature = "graph")]
use acacia_editor::state::EditorState;
#[cfg(feature = "graph")]
use acacia_loader::AssetEvent;
#[cfg(feature = "graph")]
use acacia_loader::development::decode_failures;

use acacia_editor::session::{EditorSession, PreviewOwnerId};
#[cfg(feature = "graph")]
use acacia_editor::session::{PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject};

use super::inspection::{AnimationInspection, AnimationInspectionError};
#[cfg(feature = "graph")]
use super::inspection::{AnimationInspectionSource, InspectedAnimator, authored_animation_graph};
#[cfg(feature = "animation2d")]
use super::sprite_inspection::{inspect_sprite_preview, interrupt_sprite_preview, sprite_preview_owner};
#[cfg(feature = "animation2d")]
use super::sprite_preview::SpritePreviewing;
#[cfg(feature = "graph")]
use crate::project::draft::report_undecodable;

/// A behavior graph's leaves are managed code. A preview has no managed runtime, and
/// embedding one would run gameplay outside Play.
#[cfg(feature = "graph")]
const BEHAVIOR_GRAPH_DOMAIN: &str = "acacia.behavior";

/// A running graph preview and the import snapshot its assets load from.
#[cfg(feature = "graph")]
pub(super) struct AnimationPreviewSession(AnimationPreview, Arc<ProjectImportStore>);

#[cfg(feature = "graph")]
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

/// Hand the editor each imported output among `events` that did not decode,
/// so it is imported again from source.
#[cfg(feature = "graph")]
fn report_decode_failures(state: &EditorState, events: &[AssetEvent], store: &ProjectImportStore) {
    for failed in decode_failures(events, store, &ImportTarget::editor()) {
        state.report_failed_load(failed);
    }
}

/// The preview runs in a world of its own, so the document closing around it takes
/// nothing from it, and following one of its rows to an asset does just that.
#[cfg(feature = "graph")]
impl PreviewHooks for AnimationPreviewSession {
    fn on_event(&mut self, event: PreviewEvent, _session: &mut EditorSession) -> PreviewDisposition {
        if event == PreviewEvent::DocumentClosed {
            return PreviewDisposition::Keep;
        }
        PreviewDisposition::TearDown
    }
}

/// The animator preview of the open animation graph, run one frame at a time.
pub trait AnimatorPreviewing {
    /// Preview `graph`, replacing any graph preview already open. If the graph cannot
    /// run the open preview stays.
    fn open_animator_preview(&mut self, graph: AssetId) -> Result<PreviewOwnerId, AnimationInspectionError>;

    /// Run the open preview one frame, `delta` seconds after the last.
    fn step_animator_preview(&mut self, delta: f32) -> Result<(), AnimationInspectionError>;

    /// End the open preview. Without one there is nothing to end.
    fn close_animator_preview(&mut self);

    /// End what the open preview plays, which then reads `Cancelled`. The preview stays
    /// open, so the result can be read.
    fn interrupt_animator_preview(&mut self) -> Result<(), AnimationInspectionError>;

    /// Reach the open preview's animator, to play what it should show.
    fn drive_animator_preview<R>(
        &mut self,
        drive: impl FnOnce(&mut Animator3D) -> R,
    ) -> Result<R, AnimationInspectionError>;
}

impl AnimatorPreviewing for EditorSession {
    fn open_animator_preview(&mut self, graph: AssetId) -> Result<PreviewOwnerId, AnimationInspectionError> {
        #[cfg(feature = "graph")]
        {
            if self.play_inspection_session().is_some() {
                return Err(AnimationInspectionError::PlayRunning);
            }
            if graph_domain(self, graph).as_deref() == Some(BEHAVIOR_GRAPH_DOMAIN) {
                return Err(AnimationInspectionError::RunsInPlay { graph });
            }
            let project = self.project_path().to_owned();
            let store: Result<Arc<ProjectImportStore>, Arc<dyn std::error::Error + Send + Sync>> = if project.is_empty()
            {
                Err(Arc::from(Box::<dyn std::error::Error + Send + Sync>::from(
                    "no project is open",
                )))
            } else {
                ProjectImportStore::open(Path::new(&project))
                    .map(Arc::new)
                    .map_err(|error| Arc::new(error) as Arc<dyn std::error::Error + Send + Sync>)
            };
            let preview = AnimationPreview::open(graph, |server| {
                let store = store
                    .as_ref()
                    .map(Arc::clone)
                    .map_err(|error| Box::<dyn std::error::Error + Send + Sync>::from(error.to_string()))?;
                acacia_loader::development::mount_project_imports(server, store, ImportTarget::editor())?;
                Ok(())
            })
            .inspect_err(|error| {
                if let (AnimationPreviewError::Undecodable { asset, detail }, Ok(store)) = (error, &store) {
                    report_undecodable(self.editor_state(), store, &ImportTarget::editor(), *asset, detail);
                }
            })?;
            let store = store.map_err(AnimationPreviewError::Mount)?;
            report_decode_failures(self.editor_state(), &preview.drain_asset_events(), &store);
            if let Some((replaced, _)) = self.preview::<AnimationPreviewSession>() {
                self.close_preview(replaced);
            }
            Ok(self.open_preview(
                "animation",
                PreviewSubject::Asset(graph),
                Box::new(AnimationPreviewSession(preview, store)),
            ))
        }
        #[cfg(not(feature = "graph"))]
        {
            let _ = graph;
            Err(AnimationInspectionError::Graph(
                "animation graphs are not enabled".to_owned(),
            ))
        }
    }

    fn step_animator_preview(&mut self, delta: f32) -> Result<(), AnimationInspectionError> {
        #[cfg(feature = "graph")]
        if let Some((_, preview)) = self.preview_mut::<AnimationPreviewSession>() {
            preview.0.step(delta);
            let events = preview.0.drain_asset_events();
            let store = Arc::clone(&preview.1);
            report_decode_failures(self.editor_state(), &events, &store);
            return Ok(());
        }
        #[cfg(feature = "animation2d")]
        if sprite_preview_owner(self).is_some() {
            self.advance_animation_preview(delta);
            return Ok(());
        }
        #[cfg(not(feature = "animation2d"))]
        let _ = delta;
        Err(AnimationInspectionError::NoPreview)
    }

    fn close_animator_preview(&mut self) {
        #[cfg(feature = "graph")]
        let preview = self.preview::<AnimationPreviewSession>().map(|(owner, _)| owner);
        #[cfg(not(feature = "graph"))]
        let preview: Option<PreviewOwnerId> = None;
        if let Some(owner) = preview {
            self.close_preview(owner);
        }
        #[cfg(feature = "animation2d")]
        if preview.is_none()
            && let Some(owner) = sprite_preview_owner(self)
        {
            self.close_preview(owner);
        }
    }

    fn interrupt_animator_preview(&mut self) -> Result<(), AnimationInspectionError> {
        #[cfg(feature = "graph")]
        if let Some((_, preview)) = self.preview_mut::<AnimationPreviewSession>() {
            let mut animator = preview.0.animator_mut();
            let running: Vec<_> = acacia_animation3d::engine::animator_playbacks(&animator)
                .entries()
                .map(|entry| entry.handle)
                .filter(|handle| acacia_animation3d::engine::animator_playbacks(&animator).is_running(*handle))
                .collect();
            for handle in running {
                animator.stop_playback(handle, PlaybackStop::default());
            }
            preview.0.step(0.0);
            return Ok(());
        }
        #[cfg(feature = "animation2d")]
        if interrupt_sprite_preview(self) {
            return Ok(());
        }
        Err(AnimationInspectionError::NoPreview)
    }

    fn drive_animator_preview<R>(
        &mut self,
        drive: impl FnOnce(&mut Animator3D) -> R,
    ) -> Result<R, AnimationInspectionError> {
        #[cfg(feature = "graph")]
        {
            let (_, preview) = self
                .preview_mut::<AnimationPreviewSession>()
                .ok_or(AnimationInspectionError::NoPreview)?;
            Ok(drive(&mut preview.0.animator_mut()))
        }
        #[cfg(not(feature = "graph"))]
        {
            let _ = drive;
            Err(AnimationInspectionError::NoPreview)
        }
    }
}

/// What domain `graph` is authored in, when it can be read. One that cannot is the
/// runtime's to refuse, which says why better.
#[cfg(feature = "graph")]
fn graph_domain(session: &EditorSession, graph: AssetId) -> Option<String> {
    let graphs = session.graphs();
    if let Some(document) = graphs.open_graph_document(graph) {
        return Some(document.domain.key.to_string());
    }
    let (_, _, source) =
        acacia_graph_editor::project::open_graph_asset_source(session.editor_state(), &graph.to_string()).ok()?;
    Some(source.graph().domain.key.to_string())
}

/// A reading of the open preview, while it still runs the graph as authored.
pub(super) fn inspect_animator_preview(
    session: &EditorSession,
    owner: PreviewOwnerId,
) -> Result<AnimationInspection, AnimationInspectionError> {
    #[cfg(feature = "graph")]
    {
        let Some((_, preview)) = session.preview::<AnimationPreviewSession>() else {
            #[cfg(feature = "animation2d")]
            return inspect_sprite_preview(session, owner);
            #[cfg(not(feature = "animation2d"))]
            return Err(AnimationInspectionError::NoPreview);
        };
        let preview = &preview.0;
        authored_animation_graph(session, preview.graph(), preview.revision())?;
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
    #[cfg(not(feature = "graph"))]
    {
        #[cfg(feature = "animation2d")]
        return inspect_sprite_preview(session, owner);
        #[cfg(not(feature = "animation2d"))]
        {
            let _ = (session, owner);
            Err(AnimationInspectionError::NoPreview)
        }
    }
}
