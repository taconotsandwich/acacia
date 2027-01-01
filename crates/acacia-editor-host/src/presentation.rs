use std::{any::Any, cell::RefCell, rc::Rc};

use acacia_core::Entity;
use acacia_ui_api::{UICommandError, UIDocumentInstanceId};

mod apply;
mod check;
mod forward;
mod proxy;

pub use acacia_editor_rs::native::{EditorDomOp, EditorDrawItem, EditorElementImage, EditorTextUnit};
pub use apply::apply_editor_dom_ops;
pub use forward::{EditorDomForward, EditorDomForwarder, ForwardedUIEvent};
pub use proxy::EditorDomProxy;

pub type PresentationPayload = Box<dyn Any + Send>;

#[derive(Debug, thiserror::Error)]
pub enum PresentationError {
    #[error("{0}")]
    Endpoint(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl PresentationError {
    pub fn endpoint(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Endpoint(Box::new(error))
    }
}

/// One wire-encoded UI event drained from the frontend presentation endpoint.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PresentationUIEvent {
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

/// The frontend's thread-confined endpoint bridging the editor session thread
/// and the main-thread ECS UI world.
pub trait PresentationEndpoint {
    fn bind(&self) -> Box<dyn Any>;
    fn receive(&self, payload: PresentationPayload);
    fn take(&self) -> Vec<EditorDomOp>;
    fn presents(&self, canvas: Entity) -> bool;
    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId>;
    fn root(&self, canvas: Entity) -> Option<Entity>;
    fn get_element(&self, canvas: Entity, element: Entity) -> bool;
    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity>;
    /// Queue `op` for the main thread, or answer why it is certain to be
    /// refused there.
    fn record_op(&self, op: EditorDomOp) -> Result<(), UICommandError>;
    fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent>;
}

pub struct PresentationProvider {
    pub create: fn() -> Rc<dyn PresentationEndpoint>,
}

#[derive(Default)]
pub(crate) struct SessionPresentation(RefCell<Option<Rc<dyn PresentationEndpoint>>>);

impl SessionPresentation {
    pub(crate) fn new() -> Self {
        assert!(
            acacia_editor_protocol::editor_registry()
                .entries::<PresentationProvider>()
                .len()
                <= 1,
            "one editor frontend owns presentation"
        );
        Self(RefCell::new(
            acacia_editor_protocol::editor_registry()
                .entries::<PresentationProvider>()
                .first()
                .map(|provider| (provider.create)()),
        ))
    }

    fn endpoint(&self) -> Option<Rc<dyn PresentationEndpoint>> {
        self.0.borrow().clone()
    }

    #[cfg(any(test, feature = "benchmarks"))]
    pub(crate) fn set_endpoint(&self, endpoint: Option<Rc<dyn PresentationEndpoint>>) {
        *self.0.borrow_mut() = endpoint;
    }

    pub(crate) fn bind(&self) -> PresentationBinding {
        let endpoint = self.endpoint();
        let frontend = endpoint.as_ref().map(|endpoint| endpoint.bind());
        let previous = BOUND.with(|bound| bound.replace(endpoint));
        PresentationBinding {
            previous,
            _frontend: frontend,
        }
    }

    pub(crate) fn receive(&self, payload: PresentationPayload) {
        if let Some(endpoint) = self.endpoint() {
            endpoint.receive(payload);
        }
    }

    pub(crate) fn record_op(&self, op: EditorDomOp) -> Option<Result<(), UICommandError>> {
        self.endpoint().map(|endpoint| endpoint.record_op(op))
    }

    pub(crate) fn take(&self) -> Vec<EditorDomOp> {
        self.endpoint().map_or_else(Vec::new, |endpoint| endpoint.take())
    }
}

thread_local! {
    static BOUND: RefCell<Option<Rc<dyn PresentationEndpoint>>> = const { RefCell::new(None) };
}

/// The presentation endpoint currently bound on this thread, if any.
pub fn bound() -> Option<Rc<dyn PresentationEndpoint>> {
    BOUND.with(|bound| bound.borrow().clone())
}

pub(crate) struct PresentationBinding {
    previous: Option<Rc<dyn PresentationEndpoint>>,
    _frontend: Option<Box<dyn Any>>,
}

impl Drop for PresentationBinding {
    fn drop(&mut self) {
        BOUND.with(|bound| bound.replace(self.previous.take()));
    }
}

#[cfg(test)]
#[path = "tests/presentation.rs"]
mod tests;
