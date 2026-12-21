//! What the thread owning a world sends the proxies presenting into it.

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{AbiDecodeError, UIEvent};
use acacia_ui_mount::UIDocumentStore;
use acacia_ui_mount::action_events::UIActionQueueExt;

use super::{PresentedCanvas, PresentedDocument};

/// One wire-encoded UI event forwarded across threads for a presented canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardedUIEvent {
    pub canvas: Entity,
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

impl ForwardedUIEvent {
    /// Decode the wire payload into an owned [`UIEvent`].
    pub fn decode(&self) -> Result<UIEvent, AbiDecodeError> {
        UIEvent::from_wire_bytes(self.canvas, &self.wire, self.sequence, self.frame)
    }
}

/// One delivery from the owning thread to a proxy: the canvases it presents,
/// when they changed, and the UI events they raised since the last delivery.
///
/// It owns everything it names, so it can cross to the proxy's thread.
#[derive(Clone, Debug)]
pub struct UIPresentationForward {
    canvases: Option<Vec<PresentedCanvas>>,
    events: Vec<ForwardedUIEvent>,
}

impl UIPresentationForward {
    /// The UI events this delivery carries, oldest first.
    pub fn events(&self) -> &[ForwardedUIEvent] {
        &self.events
    }

    pub(super) fn into_parts(self) -> (Option<Vec<PresentedCanvas>>, Vec<ForwardedUIEvent>) {
        (self.canvases, self.events)
    }
}

/// The owning thread's side of a proxy: which canvases it presents to the
/// other thread, and how far into the engine event queue it has forwarded.
///
/// A host that presents canvases to another thread keeps one as a resource
/// and calls [`Self::forward`] once a frame, after input has published its
/// events and before the other thread reads them.
#[derive(Debug, Default)]
pub struct UIPresentationForwarder {
    presented: Vec<Entity>,
    cursor: u64,
    sent: Option<Vec<PresentedCanvas>>,
}

impl Resource for UIPresentationForwarder {}

impl UIPresentationForwarder {
    /// Present `canvas` to the other thread from the next delivery on.
    pub fn present(&mut self, canvas: Entity) {
        if !self.presented.contains(&canvas) {
            self.presented.push(canvas);
        }
    }

    /// Stop presenting `canvas`.
    pub fn withdraw(&mut self, canvas: Entity) {
        self.presented.retain(|presented| *presented != canvas);
    }

    /// The delivery that brings a proxy up to date with `world`, or `None`
    /// when it already is.
    pub fn forward(&mut self, world: &World) -> Option<UIPresentationForward> {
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
        (canvases.is_some() || !events.is_empty()).then_some(UIPresentationForward { canvases, events })
    }

    /// The facts describing every presented canvas still alive, reusing the
    /// ones already sent for a mount that has not changed.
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
                    document: mounted.map(|state| PresentedDocument {
                        instance: state.document_instance(),
                        generation: state.generation(),
                        elements: state.authored_handles(world),
                    }),
                })
            })
            .collect()
    }

    /// The presented canvases' UI events since the last delivery, oldest first.
    fn events(&mut self, queue: &EngineEventQueue) -> Vec<ForwardedUIEvent> {
        let oldest = queue.oldest_cursor();
        if self.cursor < oldest {
            tracing::warn!(
                cursor = self.cursor,
                oldest,
                "UI events retired before they were forwarded to another thread"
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
