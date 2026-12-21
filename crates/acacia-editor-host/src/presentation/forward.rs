//! Owning-thread forwarder sending mounted editor canvas metadata and UI events
//! across to the editor session thread.

use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_ui_api::event_codec::decode_ui_event;
use acacia_ui_api::{UICodecError, UIDocumentInstanceId, UIEvent};
use acacia_ui_mount::action_events::UIActionQueueExt;
use acacia_ui_mount::{UIDocumentStore, UIWorldViews};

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
    pub(super) elements: HashMap<String, Entity>,
    pub(super) live_entities: HashSet<Entity>,
}

/// One delivery from the owning thread to an [`super::EditorDomProxy`]: the
/// canvases it presents (when changed) and the UI events raised since the last
/// delivery.
#[derive(Clone, Debug)]
pub struct EditorDomForward {
    canvases: Option<Vec<PresentedCanvas>>,
    events: Vec<ForwardedUIEvent>,
}

impl EditorDomForward {
    /// The UI events this delivery carries, oldest first.
    pub fn events(&self) -> &[ForwardedUIEvent] {
        &self.events
    }

    pub(super) fn into_parts(self) -> (Option<Vec<PresentedCanvas>>, Vec<ForwardedUIEvent>) {
        (self.canvases, self.events)
    }
}

/// Tracks which editor canvases are presented to the session thread and how far
/// into [`EngineEventQueue`] events have been forwarded.
#[derive(Debug, Default)]
pub struct EditorDomForwarder {
    presented: Vec<Entity>,
    cursor: u64,
    sent: Option<Vec<PresentedCanvas>>,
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
        let resources = world.resources();
        let canvases = {
            let store = resources.borrow::<UIDocumentStore>();
            self.canvases(world, store.as_deref())
        };
        let canvases = (self.sent.as_ref() != Some(&canvases)).then(|| {
            self.sent = Some(canvases.clone());
            canvases
        });
        let events = match resources.borrow::<EngineEventQueue>() {
            Some(queue) => self.events(&queue),
            None => Vec::new(),
        };
        (canvases.is_some() || !events.is_empty()).then_some(EditorDomForward { canvases, events })
    }

    fn canvases(&self, world: &World, store: Option<&UIDocumentStore>) -> Vec<PresentedCanvas> {
        let sent = self.sent.as_deref().unwrap_or_default();
        self.presented
            .iter()
            .filter(|canvas| world.is_alive(**canvas))
            .map(|&canvas| {
                let mounted = store.and_then(|store| store.get(canvas));
                let unchanged = sent.iter().find(|presented| {
                    presented.canvas == canvas
                        && presented
                            .document
                            .as_ref()
                            .map(|document| (document.instance, document.generation))
                            == mounted.map(|state| (state.document_instance(), state.generation()))
                });
                unchanged.cloned().unwrap_or_else(|| PresentedCanvas {
                    canvas,
                    document: mounted.map(|state| {
                        let views = UIWorldViews::new(world);
                        let live_entities: HashSet<Entity> = views.tree(state).pre_order().collect();
                        PresentedDocument {
                            instance: state.document_instance(),
                            generation: state.generation(),
                            root: state.root(),
                            elements: state.authored_handles(world),
                            live_entities,
                        }
                    }),
                })
            })
            .collect()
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
