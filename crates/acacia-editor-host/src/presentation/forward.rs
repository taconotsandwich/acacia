//! Owning-thread forwarder sending mounted editor canvas metadata, where each
//! element is, and UI events across to the editor session thread.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_ui_api::event_codec::decode_ui_event;
use acacia_ui_api::{UICodecError, UIDocumentInstanceId, UIEvent};
use acacia_ui_mount::action_events::UIActionQueueExt;
use acacia_ui_mount::presentation::{
    UIElementPlacement, UIPlacementMark, presentation_placement_mark, presentation_placements,
};
use acacia_ui_mount::{MountedUIInstance, UIDeclarations, UIDocumentStore};

/// One wire-encoded UI event forwarded across threads for a presented canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardedUIEvent {
    pub canvas: Entity,
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

impl ForwardedUIEvent {
    /// Decode the canonical `[FfiUIEvent][tail]` bytes into an owned [`UIEvent`].
    pub fn decode(&self) -> Result<UIEvent, UICodecError> {
        decode_ui_event(&self.wire, Some(self.canvas), Some(self.frame), Some(self.sequence))
    }
}

/// One canvas the owning thread presents, and the document mounted on it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PresentedCanvas {
    pub(super) canvas: Entity,
    pub(super) document: Option<PresentedDocument>,
}

/// Lookup metadata for one mounted document forwarded to the session thread.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PresentedDocument {
    pub(super) instance: UIDocumentInstanceId,
    pub(super) generation: u32,
    pub(super) root: Entity,
    pub(super) elements: Arc<HashMap<String, Entity>>,
    /// Every live node of the document, with where it is.
    pub(super) placements: Arc<HashMap<Entity, UIElementPlacement>>,
    /// The names scripts may write to, and what each takes.
    pub(super) declarations: Arc<UIDeclarations>,
}

impl PresentedDocument {
    /// The document `state` mounts, sharing the element names of `sent` while
    /// that is the same mount.
    fn of(world: &World, state: &MountedUIInstance, sent: Option<&Self>) -> Self {
        let (instance, generation) = (state.document_instance(), state.generation());
        let elements = sent
            .filter(|sent| (sent.instance, sent.generation) == (instance, generation))
            .map_or_else(|| Arc::new(state.authored_handles(world)), |sent| sent.elements.clone());
        Self {
            instance,
            generation,
            root: state.root(),
            elements,
            placements: Arc::new(presentation_placements(world, state)),
            declarations: state.declarations.clone(),
        }
    }
}

/// One delivery from the owning thread to an [`super::EditorDomProxy`]: the
/// canvases it presents (when changed) and the UI events raised since the last
/// delivery.
#[derive(Clone, Debug)]
pub struct EditorDomForward {
    canvases: Option<Vec<PresentedCanvas>>,
    mounts_changed: bool,
    events: Vec<ForwardedUIEvent>,
}

impl EditorDomForward {
    /// The UI events this delivery carries, oldest first.
    pub fn events(&self) -> &[ForwardedUIEvent] {
        &self.events
    }

    /// Whether any presented canvas gained, lost or switched its mounted document.
    pub fn mounts_changed(&self) -> bool {
        self.mounts_changed
    }

    pub(super) fn into_parts(self) -> (Option<Vec<PresentedCanvas>>, Vec<ForwardedUIEvent>) {
        (self.canvases, self.events)
    }
}

/// Tracks which editor canvases are presented to the session thread, what was
/// last sent of each, and how far into [`EngineEventQueue`] events have been
/// forwarded.
#[derive(Debug, Default)]
pub struct EditorDomForwarder {
    presented: Vec<Entity>,
    cursor: u64,
    sent: Option<Vec<PresentedCanvas>>,
    /// The live presented canvases `sent` was compared with last, each with
    /// the mark of its mounted document.
    marks: Vec<(Entity, Option<UIPlacementMark>)>,
}

impl Resource for EditorDomForwarder {}

impl EditorDomForwarder {
    /// Present `canvas` to the session thread from the next delivery on.
    pub fn present(&mut self, canvas: Entity) {
        if !self.presented.contains(&canvas) {
            self.presented.push(canvas);
        }
    }

    /// Stop presenting `canvas`.
    pub fn withdraw(&mut self, canvas: Entity) {
        self.presented.retain(|presented| *presented != canvas);
    }

    /// Build the delivery that brings the proxy up to date with `world`, or
    /// `None` when nothing changed and no new UI events arrived.
    pub fn forward(&mut self, world: &World) -> Option<EditorDomForward> {
        let (canvases, mounts_changed) = self.canvases(world);
        let events = match world.resources().borrow::<EngineEventQueue>() {
            Some(queue) => self.events(&queue),
            None => Vec::new(),
        };
        (canvases.is_some() || !events.is_empty()).then_some(EditorDomForward {
            canvases,
            mounts_changed,
            events,
        })
    }

    /// Build the delivery of the canvases and element positions alone, or
    /// `None` when none changed. UI events wait for [`Self::forward`].
    pub fn forward_canvases(&mut self, world: &World) -> Option<EditorDomForward> {
        let (canvases, mounts_changed) = self.canvases(world);
        canvases.map(|canvases| EditorDomForward {
            canvases: Some(canvases),
            mounts_changed,
            events: Vec::new(),
        })
    }

    /// The presented canvases, or `None` while they are what was sent last,
    /// together with whether any canvas's mounted document instance changed.
    ///
    /// Only a canvas whose mark differs is read, and what it reads is sent
    /// only when it differs from what the session thread already holds.
    fn canvases(&mut self, world: &World) -> (Option<Vec<PresentedCanvas>>, bool) {
        let store = world.resources().borrow::<UIDocumentStore>();
        let mounted = |canvas| store.as_deref().and_then(|store| store.get(canvas));
        let marks: Vec<_> = self
            .presented
            .iter()
            .copied()
            .filter(|&canvas| world.is_alive(canvas))
            .map(|canvas| {
                let mark = mounted(canvas).map(|state| presentation_placement_mark(world, state));
                (canvas, mark)
            })
            .collect();
        if self.sent.is_some() && self.marks == marks {
            return (None, false);
        }
        let sent = self.sent.as_deref();
        let mut changed = sent.is_none_or(|sent| {
            !sent
                .iter()
                .map(|presented| presented.canvas)
                .eq(marks.iter().map(|&(canvas, _)| canvas))
        });
        let mut mounts_changed = sent.is_some_and(|sent| {
            sent.iter()
                .any(|presented| presented.document.is_some() && !marks.iter().any(|&(c, _)| c == presented.canvas))
        });
        let canvases: Vec<_> = marks
            .iter()
            .map(|mark @ &(canvas, _)| {
                let before = sent.and_then(|sent| sent.iter().find(|presented| presented.canvas == canvas));
                if let Some(before) = before
                    && self.marks.contains(mark)
                {
                    return before.clone();
                }
                let sent_doc = before.and_then(|presented| presented.document.as_ref());
                let document = mounted(canvas).map(|state| PresentedDocument::of(world, state, sent_doc));
                changed |= sent_doc != document.as_ref();
                mounts_changed |= sent_doc.map(|doc| doc.instance) != document.as_ref().map(|doc| doc.instance);
                PresentedCanvas { canvas, document }
            })
            .collect();
        drop(store);
        self.marks = marks;
        if !changed {
            return (None, false);
        }
        self.sent = Some(canvases.clone());
        (Some(canvases), mounts_changed)
    }

    fn events(&mut self, queue: &EngineEventQueue) -> Vec<ForwardedUIEvent> {
        let oldest = queue.oldest_cursor();
        if self.cursor < oldest {
            tracing::warn!(
                cursor = self.cursor,
                oldest,
                "UI events retired before they were forwarded to the editor session thread"
            );
        }
        let (next, wire) = queue.ui_event_wire_since(self.cursor, None);
        self.cursor = next;
        wire.into_iter()
            .filter(|record| self.presented.contains(&record.canvas))
            .map(|record| ForwardedUIEvent {
                canvas: record.canvas,
                frame: record.frame,
                sequence: record.sequence,
                wire: record.wire,
            })
            .collect()
    }
}
