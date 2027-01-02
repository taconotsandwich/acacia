//! Thread-confined DOM proxy held on the editor session thread.
//!
//! Answers mount-snapshot lookups (`document_instance`, `root`, `get_element`,
//! `get_element_by_id`) and where an element is (`get_bounding_client_rect`,
//! `scroll_offset`), records typed [`EditorDomOp`] writes for replay on the
//! main thread, and buffers forwarded UI events per canvas.

use acacia_core::engine::EntityBits;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_editor_rs::native::EditorDomOp;
use acacia_ui_api::{DomRect, UICommandError, UIDocumentInstanceId, UIEvent};
use acacia_ui_mount::presentation::UIElementPlacement;

use super::apply::wire_to_entity;
use super::check::{check_names, check_values};
use super::forward::{EditorDomForward, ForwardedUIEvent, PresentedCanvas, PresentedDocument};

/// Maximum buffered forwarded UI events before dropping oldest entries.
pub(super) const MAX_FORWARDED_EVENTS: usize = 4096;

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

    /// Where `element` of `canvas` is (or of any presented canvas when
    /// `canvas == Entity::PLACEHOLDER`), or `None` when none holds it.
    fn placement(&self, canvas: Entity, element: Entity) -> Option<UIElementPlacement> {
        if canvas == Entity::PLACEHOLDER {
            return self
                .canvases
                .iter()
                .filter_map(|presented| presented.document.as_ref())
                .find_map(|document| document.placements.get(&element))
                .copied();
        }
        self.document(canvas)?.placements.get(&element).copied()
    }

    fn check(&self, op: &EditorDomOp) -> Result<(), UICommandError> {
        check_values(op)?;
        let canvas = wire_to_entity(op.canvas());
        let document = self.document(canvas);
        if let Some(element) = op.element()
            && (document.is_some() || canvas == Entity::PLACEHOLDER)
            && self.placement(canvas, wire_to_entity(element)).is_none()
        {
            return Err(UICommandError::UnknownElement);
        }
        document.map_or(Ok(()), |document| check_names(&document.declarations, op))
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
        self.0.borrow().placement(canvas, element).is_some()
    }

    /// The box `element` had on its window when the main thread last settled
    /// it, in logical window coordinates.
    pub fn get_bounding_client_rect(&self, canvas: Entity, element: Entity) -> Result<DomRect, UICommandError> {
        self.0
            .borrow()
            .placement(canvas, element)
            .ok_or(UICommandError::UnknownElement)?
            .rect
            .ok_or(UICommandError::WrongValueKind)
    }

    /// How far `element` had scrolled what it holds when the main thread last
    /// settled it, in logical pixels.
    pub fn scroll_offset(&self, canvas: Entity, element: Entity) -> Result<[f32; 2], UICommandError> {
        self.0
            .borrow()
            .placement(canvas, element)
            .map(|placement| placement.scroll_offset)
            .ok_or(UICommandError::UnknownElement)
    }

    /// Find an element by authored `id` on `canvas`.
    pub fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.0.borrow().document(canvas)?.elements.get(id).copied()
    }

    /// Record one typed DOM write operation for replay on the main thread, or
    /// answer why it is certain to be refused there. A write to a canvas whose
    /// document this thread has yet to be told of is recorded, for the main
    /// thread to judge.
    pub fn record(&self, op: EditorDomOp) -> Result<(), UICommandError> {
        let mut proxy = self.0.borrow_mut();
        proxy.check(&op)?;
        proxy.recorded.push(op);
        Ok(())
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

    /// Drain and decode forwarded UI events for `canvas` in arrival order. The
    /// events that cannot be decoded are left out, with one warning that
    /// counts them and gives the first one's error.
    pub fn take_events(&self, canvas: Entity) -> Vec<UIEvent> {
        let mut events = Vec::new();
        let mut undecodable = 0_usize;
        let mut first_error = None;
        for event in self.take_event_wire(canvas) {
            match event.decode() {
                Ok(event) => events.push(event),
                Err(error) => {
                    undecodable += 1;
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Some(error) = first_error {
            tracing::warn!(
                "{undecodable} UI events of canvas {canvas:?} were dropped: they could not be decoded (the first: \
                 {error})"
            );
        }
        events
    }

    /// Apply a forwarded snapshot and event batch from the owning thread.
    /// Past [`MAX_FORWARDED_EVENTS`] undelivered events the oldest are
    /// dropped, with a warning that counts them.
    pub fn receive(&self, forward: EditorDomForward) {
        let mut proxy = self.0.borrow_mut();
        let (canvases, events) = forward.into_parts();
        if let Some(canvases) = canvases {
            proxy.canvases = canvases;
        }
        proxy.events.extend(events);
        let dropped = proxy.events.len().saturating_sub(MAX_FORWARDED_EVENTS);
        if dropped > 0 {
            proxy.events.drain(..dropped);
            tracing::warn!(
                "{dropped} UI events were dropped, oldest first: the editor session thread holds at most \
                 {MAX_FORWARDED_EVENTS} undelivered"
            );
        }
    }
}
