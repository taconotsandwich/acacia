//! What the thread owning a world sends the proxies presenting into it.

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use super::{PresentedCanvas, PresentedDocument};
use crate::script::action::UiActionEvent;
use acacia_ui_mount::action_stream::read::UiActionWindow;
use acacia_ui_mount::{UiActionStream, UiDocumentStore};

/// One delivery from the owning thread to a proxy: the canvases it presents,
/// when they changed, and the actions they raised since the last delivery.
///
/// It owns everything it names, so it can cross to the proxy's thread.
#[derive(Clone, Debug)]
pub struct UiPresentationForward {
    canvases: Option<Vec<PresentedCanvas>>,
    window: UiActionWindow,
    actions: Vec<UiActionEvent>,
}

impl UiPresentationForward {
    /// The actions this delivery carries, oldest first.
    pub fn actions(&self) -> &[UiActionEvent] {
        &self.actions
    }

    pub(super) fn into_parts(
        self,
    ) -> (
        Option<Vec<PresentedCanvas>>,
        UiActionWindow,
        Vec<UiActionEvent>,
    ) {
        (self.canvases, self.window, self.actions)
    }
}

/// The owning thread's side of a proxy: which canvases it presents to the
/// other thread, and how far into the action stream it has forwarded.
///
/// A host that presents canvases to another thread keeps one as a resource
/// and calls [`Self::forward`] once a frame, after input has published its
/// actions and before the other thread reads them.
#[derive(Debug, Default)]
pub struct UiPresentationForwarder {
    presented: Vec<Entity>,
    cursor: Option<u64>,
    sent: Option<Vec<PresentedCanvas>>,
}

impl Resource for UiPresentationForwarder {}

impl UiPresentationForwarder {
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
    ///
    /// A canvas that is no longer alive is not presented. A document is
    /// described again only when its canvas mounts a different instance or
    /// remounts it; otherwise the facts already sent stand. A stream that moved
    /// on is news even when none of its actions are presented: the proxy's
    /// readers follow the window, and one left behind would read as overrun.
    pub fn forward(&mut self, world: &World) -> Option<UiPresentationForward> {
        let resources = world.resources();
        let canvases = {
            let store = resources.borrow::<UiDocumentStore>();
            self.canvases(world, store.as_deref())
        };
        let canvases = (self.sent.as_ref() != Some(&canvases)).then(|| {
            self.sent = Some(canvases.clone());
            canvases
        });
        let forwarded = self.cursor;
        let (window, actions) = match resources.borrow::<UiActionStream>() {
            Some(stream) => self.actions(&stream),
            None => (UiActionWindow::default(), Vec::new()),
        };
        (canvases.is_some() || self.cursor != forwarded).then_some(UiPresentationForward {
            canvases,
            window,
            actions,
        })
    }

    /// The facts describing every presented canvas still alive, reusing the
    /// ones already sent for a mount that has not changed.
    fn canvases(&self, world: &World, store: Option<&UiDocumentStore>) -> Vec<PresentedCanvas> {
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
                        elements: state.authored_handles(),
                    }),
                })
            })
            .collect()
    }

    /// The presented canvases' actions since the last delivery, each owning
    /// its bytes, and the window `stream` holds now.
    fn actions(&mut self, stream: &UiActionStream) -> (UiActionWindow, Vec<UiActionEvent>) {
        let window = stream.window();
        let from = match self.cursor {
            Some(cursor) if cursor < window.oldest => {
                tracing::warn!(
                    cursor,
                    oldest = window.oldest,
                    "actions retired before they were forwarded to another thread"
                );
                window.oldest
            }
            Some(cursor) => cursor,
            None => window.oldest,
        };
        self.cursor = Some(window.next);
        let actions = stream
            .iter_with_arena()
            .filter(|(record, _)| {
                record.event.sequence >= from && self.presented.contains(&record.canvas)
            })
            .map(|(record, arena)| UiActionEvent::copied(record, arena))
            .collect();
        (window, actions)
    }
}
