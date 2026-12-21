//! Thread-confined DOM proxy held on the editor session thread.
//!
//! Answers mount-snapshot lookups (`document_instance`, `root`, `get_element`,
//! `get_element_by_id`), records typed [`EditorDomOp`] writes for replay on the
//! main thread, and buffers forwarded UI events per canvas.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_editor_rs::native::EditorDomOp;
use acacia_ui_api::{UIDocumentInstanceId, UIEvent};

use super::forward::{EditorDomForward, ForwardedUIEvent, PresentedCanvas, PresentedDocument};

/// Maximum buffered forwarded UI events before dropping oldest entries.
const MAX_FORWARDED_EVENTS: usize = 4096;

/// Session-thread DOM proxy for editor canvases whose ECS UI world runs on the
/// main thread.
#[derive(Clone, Default)]
pub struct EditorDomProxy(Rc<RefCell<ProxyState>>);

#[derive(Default)]
struct ProxyState {
    canvases: Vec<PresentedCanvas>,
    recorded: Vec<EditorDomOp>,
    events: VecDeque<ForwardedUIEvent>,
}

impl ProxyState {
    fn document(&self, canvas: Entity) -> Option<&PresentedDocument> {
        self.canvases
            .iter()
            .find(|presented| presented.canvas == canvas)?
            .document
            .as_ref()
    }
}

impl EditorDomProxy {
    /// Whether the main thread currently presents `canvas`.
    pub fn presents(&self, canvas: Entity) -> bool {
        self.0
            .borrow()
            .canvases
            .iter()
            .any(|presented| presented.canvas == canvas)
    }

    /// Whether `canvas` has a mounted UI document.
    pub fn is_mounted(&self, canvas: Entity) -> bool {
        self.document_instance(canvas).is_some()
    }

    /// Mounted document instance identifier of `canvas`, when mounted.
    pub fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        self.0.borrow().document(canvas).map(|doc| doc.instance)
    }

    /// Root element entity of `canvas`, when mounted.
    pub fn root(&self, canvas: Entity) -> Option<Entity> {
        self.0.borrow().document(canvas).map(|doc| doc.root)
    }

    /// Whether `element` is known to belong to `canvas` (or any presented
    /// canvas when `canvas == Entity::PLACEHOLDER`).
    pub fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        let state = self.0.borrow();
        if canvas == Entity::PLACEHOLDER {
            return state
                .canvases
                .iter()
                .filter_map(|presented| presented.document.as_ref())
                .any(|doc| doc.live_entities.contains(&element));
        }
        state
            .document(canvas)
            .is_some_and(|doc| doc.live_entities.contains(&element))
    }

    /// Find an element by authored `id` on `canvas`.
    pub fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.0.borrow().document(canvas)?.elements.get(id).copied()
    }

    /// Record one typed DOM write operation for replay on the main thread.
    pub fn record(&self, op: EditorDomOp) -> bool {
        self.0.borrow_mut().recorded.push(op);
        true
    }

    /// Drain all recorded DOM operations oldest first.
    pub fn take_recorded(&self) -> Vec<EditorDomOp> {
        std::mem::take(&mut self.0.borrow_mut().recorded)
    }

    /// Drain forwarded wire events for `canvas` in arrival order.
    pub fn take_event_wire(&self, canvas: Entity) -> Vec<ForwardedUIEvent> {
        let mut proxy = self.0.borrow_mut();
        let mut matched = Vec::new();
        let mut remaining = VecDeque::with_capacity(proxy.events.len());
        while let Some(event) = proxy.events.pop_front() {
            if event.canvas == canvas {
                matched.push(event);
            } else {
                remaining.push_back(event);
            }
        }
        proxy.events = remaining;
        matched
    }

    /// Drain and decode forwarded UI events for `canvas` in arrival order.
    pub fn take_events(&self, canvas: Entity) -> Vec<UIEvent> {
        self.take_event_wire(canvas)
            .into_iter()
            .filter_map(|event| event.decode().ok())
            .collect()
    }

    /// Apply a forwarded snapshot and event batch from the owning thread.
    pub fn receive(&self, forward: EditorDomForward) {
        let mut proxy = self.0.borrow_mut();
        let (canvases, events) = forward.into_parts();
        if let Some(canvases) = canvases {
            proxy.canvases = canvases;
        }
        proxy.events.extend(events);
        while proxy.events.len() > MAX_FORWARDED_EVENTS {
            proxy.events.pop_front();
        }
    }
}
