use std::{any::Any, cell::RefCell, rc::Rc};

use acacia_core::Entity;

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

/// The frontend's thread-confined endpoint. The host orders deliveries and
/// batches without interpreting their contents.
pub trait PresentationEndpoint {
    fn bind(&self) -> Box<dyn Any>;
    fn receive(&self, payload: PresentationPayload);
    fn take(&self) -> Vec<Vec<u8>>;
    fn presents(&self, canvas: Entity) -> bool;
    fn execute(&self, message: &[u8]) -> Result<Vec<u8>, PresentationError>;
    fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent>;
}

pub struct PresentationProvider {
    pub create: fn() -> Rc<dyn PresentationEndpoint>,
}

#[derive(Default)]
pub(crate) struct SessionPresentation(Option<Rc<dyn PresentationEndpoint>>);

impl SessionPresentation {
    pub(crate) fn new() -> Self {
        assert!(
            acacia_editor_protocol::editor_registry()
                .entries::<PresentationProvider>()
                .len()
                <= 1,
            "one editor frontend owns presentation"
        );
        Self(
            acacia_editor_protocol::editor_registry()
                .entries::<PresentationProvider>()
                .first()
                .map(|provider| (provider.create)()),
        )
    }

    pub(crate) fn bind(&self) -> PresentationBinding {
        let frontend = self.0.as_ref().map(|endpoint| endpoint.bind());
        let previous = BOUND.with(|bound| bound.replace(self.0.clone()));
        PresentationBinding {
            previous,
            _frontend: frontend,
        }
    }

    pub(crate) fn receive(&self, payload: PresentationPayload) {
        if let Some(endpoint) = &self.0 {
            endpoint.receive(payload);
        }
    }

    pub(crate) fn take(&self) -> Vec<Vec<u8>> {
        self.0.as_ref().map_or_else(Vec::new, |endpoint| endpoint.take())
    }
}

thread_local! {
    static BOUND: RefCell<Option<Rc<dyn PresentationEndpoint>>> = const { RefCell::new(None) };
}

pub(crate) fn bound() -> Option<Rc<dyn PresentationEndpoint>> {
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
