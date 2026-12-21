//! Presenting from a thread that holds no UI world.
//!
//! A canvas lives in one world, on the thread that runs that world's frames.
//! Code on another thread -- an editor window's managed code on the editor
//! session thread, presenting into the shell's world on the main thread --
//! still speaks the one presentation surface every caller speaks: the same
//! command batches and handles. What it reaches instead of the world is a
//! [`UIPresentationProxy`] bound to its thread.
//!
//! The proxy answers only what it can answer without the world, and is
//! explicit about the rest:
//!
//! - A write is recorded whole, as the batch it came in, and answered as
//!   taken. The batches travel to the owning thread, which applies them with
//!   [`super::apply_presentation_messages`] before its next layout. That
//!   thread is where a write is decided, so a write the world refuses is
//!   reported there.
//! - Finding a canvas's document instance and an authored element is answered
//!   from the facts the owning thread forwarded with
//!   [`UIPresentationForwarder`]; resolving a custom state needs no mount.
//! - Every other read -- text, rectangles, bindings, collection records -- is
//!   the live presentation, which only the owning world holds. A batch that
//!   reads one is refused whole with [`UIProxyError::NeedsWorld`], so nothing
//!   in it is recorded and the caller is never answered with a guess.
//!
//! UI events travel the other way. The owning thread forwards every UI event
//! its presented canvases raised, and the proxy buffers them per canvas until
//! taken with [`UIPresentationProxy::take_events`] or
//! [`UIPresentationProxy::take_event_wire`].

#[path = "proxy/forward.rs"]
mod forward;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_events::{entity_to_u64, u64_to_entity};
use acacia_ui_api::{
    AbiDecodeError, UICommandError, UICommandFindElement, UICommandResult, UICommandResultValue,
    UICommandResultValueData, UIDocumentInstanceId, UIEvent, UIMessage, UIPresentationCommandData,
    UIPresentationCommandKind,
};

pub use forward::{ForwardedUIEvent, UIPresentationForward, UIPresentationForwarder};

use super::arena::UIMessageArena;
use super::value::arena_text;

/// Maximum buffered forwarded UI events before dropping oldest entries.
const MAX_FORWARDED_EVENTS: usize = 4096;

/// The presentation surface of canvases whose world runs on another thread.
///
/// Cheap to clone; every clone is the same proxy. It is confined to the thread
/// that made it, which is the thread that binds it.
#[derive(Clone, Default)]
pub struct UIPresentationProxy(Rc<RefCell<Proxy>>);

#[derive(Default)]
struct Proxy {
    canvases: Vec<PresentedCanvas>,
    recorded: Vec<Vec<u8>>,
    events: VecDeque<ForwardedUIEvent>,
}

/// One canvas the owning thread presents, and the document mounted on it.
#[derive(Clone, Debug, PartialEq)]
struct PresentedCanvas {
    canvas: Entity,
    document: Option<PresentedDocument>,
}

/// What a lookup needs of one mounted document: which instance and mount it
/// is, and the handle of every element it authors an id for.
#[derive(Clone, Debug, PartialEq)]
struct PresentedDocument {
    instance: UIDocumentInstanceId,
    generation: u32,
    elements: HashMap<String, Entity>,
}

/// Why a proxy did not answer a batch.
#[derive(Debug, Clone, PartialEq)]
pub enum UIProxyError {
    /// The batch does not decode.
    Decode(AbiDecodeError),
    /// The batch reads the live presentation, which only the thread holding
    /// the canvas's world can answer.
    NeedsWorld(UIPresentationCommandKind),
}

impl fmt::Display for UIProxyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => write!(formatter, "invalid UI command message: {error}"),
            Self::NeedsWorld(kind) => write!(
                formatter,
                "{kind:?} reads the live presentation, which only the thread holding the \
                 canvas's world can answer"
            ),
        }
    }
}

impl std::error::Error for UIProxyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            Self::NeedsWorld(_) => None,
        }
    }
}

impl From<AbiDecodeError> for UIProxyError {
    fn from(error: AbiDecodeError) -> Self {
        Self::Decode(error)
    }
}

thread_local! {
    static BOUND: RefCell<Option<UIPresentationProxy>> = const { RefCell::new(None) };
}

/// Keeps a proxy bound to the current thread; dropping it restores whatever
/// was bound before.
pub struct UIPresentationProxyBinding {
    previous_proxy: Option<UIPresentationProxy>,
}

impl Drop for UIPresentationProxyBinding {
    fn drop(&mut self) {
        let previous = self.previous_proxy.take();
        BOUND.with(|bound| *bound.borrow_mut() = previous);
    }
}

impl UIPresentationProxy {
    /// Have the presentation surface reach this proxy from the current thread
    /// for as long as the binding lives, wherever no world is entered.
    pub fn bind(&self) -> UIPresentationProxyBinding {
        let previous_proxy = BOUND.with(|bound| bound.replace(Some(self.clone())));
        UIPresentationProxyBinding { previous_proxy }
    }

    /// The proxy bound to the current thread, if any.
    pub fn bound() -> Option<Self> {
        BOUND.with(|bound| bound.borrow().clone())
    }

    /// Whether the owning thread presents `canvas` and it is still alive there.
    pub fn presents(&self, canvas: Entity) -> bool {
        self.0
            .borrow()
            .canvases
            .iter()
            .any(|presented| presented.canvas == canvas)
    }

    /// Answer one canonical command batch with a `DirectResult` message, the
    /// way executing it against the world would, or say why it cannot.
    pub fn execute(&self, input: &[u8]) -> Result<Vec<u8>, UIProxyError> {
        let message = UIMessage::parse(input)?;
        let commands = message.presentation_commands()?;
        let mut proxy = self.0.borrow_mut();
        let mut results = Vec::with_capacity(commands.len());
        let mut writes = false;
        for command in &commands {
            let Ok(id) = command.command() else {
                continue;
            };
            let outcome = match command.data() {
                Ok(data) => match proxy.answer(input, data) {
                    Reach::Answered(outcome) => outcome,
                    Reach::Recorded => {
                        writes = true;
                        Ok(UICommandResultValue::none())
                    }
                    Reach::Live => return Err(UIProxyError::NeedsWorld(data.kind())),
                },
                Err(_) => Err(UICommandError::WrongValueKind),
            };
            results.push(match outcome {
                Ok(value) => UICommandResult::served(id, value),
                Err(error) => UICommandResult::refused(id, error),
            });
        }
        if writes {
            proxy.recorded.push(input.to_vec());
        }
        Ok(super::direct::direct_result(results, &UIMessageArena::new())?)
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

    /// The batches recorded since this was last called, oldest first, for the
    /// owning thread to apply.
    pub fn take_recorded(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.0.borrow_mut().recorded)
    }

    /// Take in what the owning thread forwarded.
    pub fn receive(&self, forward: UIPresentationForward) {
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

impl Proxy {
    /// How far this proxy can take `data`.
    fn answer(&self, arena: &[u8], data: UIPresentationCommandData) -> Reach {
        use UIPresentationCommandData as Command;
        match data {
            Command::TryGetDocumentInstance(args) => Reach::Answered(self.document_instance(args.canvas)),
            Command::TryFindElement(args) => Reach::Answered(self.find_element(args, arena)),
            Command::ResolveState(args) => Reach::Answered(super::query::resolve_state(arena, args)),
            Command::WriteControlProperty(_)
            | Command::ClearControlProperty(_)
            | Command::TrySetState(_)
            | Command::TrySetClass(_)
            | Command::TryFocus(_)
            | Command::ClearFocus(_)
            | Command::TryScrollIntoView(_)
            | Command::TryOpenPopup(_)
            | Command::TryOpenModal(_)
            | Command::TryClosePopup(_)
            | Command::TrySetBinding(_)
            | Command::ApplyBindings(_)
            | Command::ReplaceCollection(_)
            | Command::ApplyCollectionDiff(_)
            | Command::TrySetTreeExpanded(_)
            | Command::ReplaceDrawList(_)
            | Command::TryReplaceSelection(_) => Reach::Recorded,
            Command::ReadControlProperty(_)
            | Command::TryGetState(_)
            | Command::MoveFocus(_)
            | Command::TryGetBinding(_)
            | Command::HitTestWindow(_)
            | Command::TryFindCollectionItem(_)
            | Command::TryGetCollectionCount(_)
            | Command::TryGetTreeExpanded(_)
            | Command::TryFocusCollectionItem(_)
            | Command::FindAll(_)
            | Command::AddEventListener(_)
            | Command::RemoveEventListener(_) => Reach::Live,
        }
    }

    fn document(&self, canvas: Entity) -> Option<&PresentedDocument> {
        self.canvases
            .iter()
            .find(|presented| presented.canvas == canvas)?
            .document
            .as_ref()
    }

    fn document_instance(&self, canvas: u64) -> Result<UICommandResultValue, UICommandError> {
        let canvas = u64_to_entity(canvas);
        let document = self.document(canvas).ok_or(UICommandError::UnknownElement)?;
        Ok(UICommandResultValue::new(UICommandResultValueData::DocumentInstance(
            document.instance,
        )))
    }

    fn find_element(&self, args: UICommandFindElement, arena: &[u8]) -> Result<UICommandResultValue, UICommandError> {
        let document = self
            .canvases
            .iter()
            .filter_map(|presented| presented.document.as_ref())
            .find(|document| document.instance == args.document_instance)
            .ok_or(UICommandError::UnknownElement)?;
        let id = arena_text(arena, args.authored_id)?;
        let element = document.elements.get(id).ok_or(UICommandError::UnknownElement)?;
        Ok(UICommandResultValue::new(UICommandResultValueData::Element(
            entity_to_u64(*element),
        )))
    }
}

/// How far a proxy can take one command.
enum Reach {
    /// Answered here, from forwarded facts or from the command alone.
    Answered(Result<UICommandResultValue, UICommandError>),
    /// A write: answered as taken and recorded for the owning thread.
    Recorded,
    /// A read of the live presentation, which only the owning world holds.
    Live,
}
