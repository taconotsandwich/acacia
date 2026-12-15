//! Presenting from a thread that holds no UI world.
//!
//! A canvas lives in one world, on the thread that runs that world's frames.
//! Code on another thread -- an editor window's managed code on the editor
//! session thread, presenting into the shell's world on the main thread --
//! still speaks the one presentation surface every caller speaks: the same
//! command batches, the same handles, the same action reads. What it reaches
//! instead of the world is a [`UiPresentationProxy`] bound to its thread.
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
//!   [`UiPresentationForwarder`]; resolving a custom state needs no mount.
//! - Every other read -- text, rectangles, bindings, collection records -- is
//!   the live presentation, which only the owning world holds. A batch that
//!   reads one is refused whole with [`UiProxyError::NeedsWorld`], so nothing
//!   in it is recorded and the caller is never answered with a guess.
//!
//! Actions travel the other way. The owning thread forwards every action its
//! presented canvases raised, and the proxy retains them under the owner's own
//! sequence numbers, so a cursor means the same action on both threads and a
//! read here answers the bytes a read there would.

#[path = "proxy/forward.rs"]
mod forward;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::mem::MaybeUninit;
use std::rc::Rc;

use acacia_events::{
    BATCH_STATUS_CURSOR_OVERRUN, BATCH_STATUS_INSUFFICIENT_BUFFER, BATCH_STATUS_INVALID_CURSOR, EventBlock,
    EventDrainQuery, FfiEngineEvent, FfiEngineEventBatchInfo, entity_to_u64,
};
use acacia_events::{ThreadEventProxyReader, set_thread_event_proxy};

use acacia_core::Entity;
use acacia_ui_api::{
    AbiDecodeError, UiActionCursor, UiCommandError, UiCommandFindElement, UiCommandResult, UiCommandResultValue,
    UiCommandResultValueData, UiDocumentInstanceId, UiElementId, UiMessage, UiPresentationCommandData,
    UiPresentationCommandKind,
};

pub use forward::{UiPresentationForward, UiPresentationForwarder};

use super::action::UiActionEvent;
use super::arena::UiMessageArena;
use super::value::arena_text;
use acacia_ui_mount::action_events::{UiActionWindow, action_batch, encode_ui_event_for_engine_arena};

/// The presentation surface of canvases whose world runs on another thread.
///
/// Cheap to clone; every clone is the same proxy. It is confined to the thread
/// that made it, which is the thread that binds it.
#[derive(Clone, Default)]
pub struct UiPresentationProxy(Rc<RefCell<Proxy>>);

#[derive(Default)]
struct Proxy {
    canvases: Vec<PresentedCanvas>,
    recorded: Vec<Vec<u8>>,
    actions: ForwardedActions,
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
    instance: UiDocumentInstanceId,
    generation: u32,
    elements: HashMap<String, UiElementId>,
}

/// Why a proxy did not answer a batch.
#[derive(Debug, Clone, PartialEq)]
pub enum UiProxyError {
    /// The batch does not decode.
    Decode(AbiDecodeError),
    /// The batch reads the live presentation, which only the thread holding
    /// the canvas's world can answer.
    NeedsWorld(UiPresentationCommandKind),
}

impl fmt::Display for UiProxyError {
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

impl std::error::Error for UiProxyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            Self::NeedsWorld(_) => None,
        }
    }
}

impl From<AbiDecodeError> for UiProxyError {
    fn from(error: AbiDecodeError) -> Self {
        Self::Decode(error)
    }
}

thread_local! {
    static BOUND: RefCell<Option<UiPresentationProxy>> = const { RefCell::new(None) };
}

/// Keeps a proxy bound to the current thread; dropping it restores whatever
/// was bound before.
pub struct UiPresentationProxyBinding {
    previous_proxy: Option<UiPresentationProxy>,
    previous_event_reader: Option<ThreadEventProxyReader>,
}

impl Drop for UiPresentationProxyBinding {
    fn drop(&mut self) {
        let previous = self.previous_proxy.take();
        BOUND.with(|bound| *bound.borrow_mut() = previous);
        set_thread_event_proxy(self.previous_event_reader.take());
    }
}

fn read_bound_proxy_events(
    query: EventDrainQuery,
    out_events: &mut [MaybeUninit<FfiEngineEvent>],
    out_arena: &mut [MaybeUninit<u8>],
) -> Option<FfiEngineEventBatchInfo> {
    UiPresentationProxy::bound().map(|proxy| {
        proxy
            .0
            .borrow()
            .actions
            .read_engine_events(query, out_events, out_arena)
    })
}

impl UiPresentationProxy {
    /// Have the presentation surface reach this proxy from the current thread
    /// for as long as the binding lives, wherever no world is entered.
    pub fn bind(&self) -> UiPresentationProxyBinding {
        let previous_proxy = BOUND.with(|bound| bound.replace(Some(self.clone())));
        let previous_event_reader = set_thread_event_proxy(Some(read_bound_proxy_events));
        UiPresentationProxyBinding {
            previous_proxy,
            previous_event_reader,
        }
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
    pub fn execute(&self, input: &[u8]) -> Result<Vec<u8>, UiProxyError> {
        let message = UiMessage::parse(input)?;
        let commands = message.presentation_commands()?;
        let mut proxy = self.0.borrow_mut();
        let mut results = Vec::with_capacity(commands.len());
        let mut writes = false;
        for command in &commands {
            // As on the owning thread: a command whose identity cannot be
            // read has no result to name it.
            let Ok(id) = command.command() else {
                continue;
            };
            let outcome = match command.data() {
                Ok(data) => match proxy.answer(input, data) {
                    Reach::Answered(outcome) => outcome,
                    Reach::Recorded => {
                        writes = true;
                        Ok(UiCommandResultValue::none())
                    }
                    Reach::Live => return Err(UiProxyError::NeedsWorld(data.kind())),
                },
                Err(_) => Err(UiCommandError::WrongValueKind),
            };
            results.push(match outcome {
                Ok(value) => UiCommandResult::served(id, value),
                Err(error) => UiCommandResult::refused(id, error),
            });
        }
        if writes {
            proxy.recorded.push(input.to_vec());
        }
        Ok(super::direct::direct_result(results, &UiMessageArena::new())?)
    }

    /// Read the forwarded actions of `canvas` from `cursor` as one
    /// `ActionBatch` message, as the owning world's stream would answer it.
    pub fn read_actions(&self, cursor: UiActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiDecodeError> {
        self.0.borrow().actions.read(cursor, canvas)
    }

    /// The batches recorded since this was last called, oldest first, for the
    /// owning thread to apply.
    pub fn take_recorded(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.0.borrow_mut().recorded)
    }

    /// Take in what the owning thread forwarded.
    pub fn receive(&self, forward: UiPresentationForward) {
        let mut proxy = self.0.borrow_mut();
        let (canvases, window, actions) = forward.into_parts();
        if let Some(canvases) = canvases {
            proxy.canvases = canvases;
        }
        proxy.actions.receive(window, actions);
    }
}

impl Proxy {
    /// How far this proxy can take `data`.
    fn answer(&self, arena: &[u8], data: UiPresentationCommandData) -> Reach {
        use UiPresentationCommandData as Command;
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

    fn document_instance(&self, canvas: u64) -> Result<UiCommandResultValue, UiCommandError> {
        let canvas = Entity::new(canvas as u32, (canvas >> 32) as u32);
        let document = self.document(canvas).ok_or(UiCommandError::UnknownElement)?;
        Ok(UiCommandResultValue::new(UiCommandResultValueData::DocumentInstance(
            document.instance,
        )))
    }

    fn find_element(&self, args: UiCommandFindElement, arena: &[u8]) -> Result<UiCommandResultValue, UiCommandError> {
        let document = self
            .canvases
            .iter()
            .filter_map(|presented| presented.document.as_ref())
            .find(|document| document.instance == args.document_instance)
            .ok_or(UiCommandError::UnknownElement)?;
        let id = arena_text(arena, args.authored_id)?;
        let element = document.elements.get(id).ok_or(UiCommandError::UnknownElement)?;
        Ok(UiCommandResultValue::new(UiCommandResultValueData::Element(*element)))
    }
}

/// How far a proxy can take one command.
enum Reach {
    /// Answered here, from forwarded facts or from the command alone.
    Answered(Result<UiCommandResultValue, UiCommandError>),
    /// A write: answered as taken and recorded for the owning thread.
    Recorded,
    /// A read of the live presentation, which only the owning world holds.
    Live,
}

/// The owning world's actions on the presented canvases, retained the way its
/// stream retains them.
#[derive(Default)]
struct ForwardedActions {
    window: UiActionWindow,
    events: VecDeque<UiActionEvent>,
}

impl ForwardedActions {
    /// Take in one forward: its actions, and the window the owning stream
    /// held when it was made. Whatever that stream no longer serves, this does
    /// not serve either.
    fn receive(&mut self, window: UiActionWindow, actions: Vec<UiActionEvent>) {
        self.events.extend(actions);
        self.window.next = self.window.next.max(window.next);
        if window.oldest > self.window.oldest {
            self.window.oldest = window.oldest;
            self.window.oldest_frame = window.oldest_frame;
        }
        while self
            .events
            .front()
            .is_some_and(|event| event.sequence() < self.window.oldest)
        {
            self.events.pop_front();
        }
    }

    fn read(&self, cursor: UiActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiDecodeError> {
        action_batch(
            self.window,
            cursor,
            canvas,
            self.events
                .iter()
                .map(|event| (event.canvas, &event.action, event.arena())),
        )
    }

    fn read_engine_events(
        &self,
        query: EventDrainQuery,
        out_events: &mut [MaybeUninit<FfiEngineEvent>],
        out_arena: &mut [MaybeUninit<u8>],
    ) -> FfiEngineEventBatchInfo {
        if query.cursor > self.window.next {
            return FfiEngineEventBatchInfo {
                first_cursor: self.window.next,
                next_cursor: self.window.next,
                oldest_available: self.window.oldest,
                oldest_frame: self.window.oldest_frame,
                read_count: 0,
                total_available: 0,
                arena_written: 0,
                status_flags: BATCH_STATUS_INVALID_CURSOR,
            };
        }
        if query.cursor < self.window.oldest {
            return FfiEngineEventBatchInfo {
                first_cursor: self.window.oldest,
                next_cursor: self.window.next,
                oldest_available: self.window.oldest,
                oldest_frame: self.window.oldest_frame,
                read_count: 0,
                total_available: 0,
                arena_written: 0,
                status_flags: BATCH_STATUS_CURSOR_OVERRUN,
            };
        }

        let mut total_available = 0u32;
        let mut total_arena_needed = 0u32;
        let mut read_count = 0usize;
        let mut arena_written = 0usize;
        let mut first_cursor = query.cursor;
        let mut last_seq = None;
        let mut blocked = false;

        if (query.domain_mask & EventBlock::UI_MASK) != 0 {
            for event in &self.events {
                if event.sequence() < query.cursor {
                    continue;
                }
                let entity_bits = entity_to_u64(event.canvas);
                if query.entity_filter != 0 && entity_bits != query.entity_filter {
                    continue;
                }
                let Some((draft, payload)) =
                    encode_ui_event_for_engine_arena(event.canvas, 0, &event.action, event.arena())
                else {
                    continue;
                };
                total_available = total_available.saturating_add(1);
                total_arena_needed = total_arena_needed.saturating_add(payload.len() as u32);
                if blocked {
                    continue;
                }
                let can_fit_event = read_count < out_events.len();
                let can_fit_arena = arena_written
                    .checked_add(payload.len())
                    .is_some_and(|end| end <= out_arena.len());
                if !can_fit_event || !can_fit_arena {
                    blocked = true;
                    continue;
                }
                for (dst, &byte) in out_arena[arena_written..arena_written + payload.len()]
                    .iter_mut()
                    .zip(&payload)
                {
                    dst.write(byte);
                }
                let shape = acacia_events::lookup_event_row(draft.id, draft.phase)
                    .map_or(acacia_events::ValueShape::List as u8, |row| row.shape as u8);
                let out_record = FfiEngineEvent {
                    source_entity: entity_bits,
                    target_entity: 0,
                    sequence: event.sequence(),
                    frame: event.frame(),
                    source_id: draft.source_id,
                    target_id: draft.target_id,
                    subject_u64: draft.subject_u64,
                    u64_aux: draft.u64_aux,
                    f64_0: draft.f64_0,
                    flags: draft.flags,
                    u32_0: draft.u32_0,
                    u32_1: draft.u32_1,
                    u32_2: draft.u32_2,
                    u32_3: draft.u32_3,
                    f32_0: draft.f32_0,
                    f32_1: draft.f32_1,
                    f32_2: draft.f32_2,
                    f32_3: draft.f32_3,
                    f32_4: draft.f32_4,
                    f32_5: draft.f32_5,
                    f32_6: draft.f32_6,
                    f32_7: draft.f32_7,
                    payload_offset: arena_written as u32,
                    payload_len: payload.len() as u32,
                    event_id: draft.id.0,
                    phase: draft.phase as u8,
                    value_shape: shape,
                };
                if read_count == 0 {
                    first_cursor = event.sequence();
                }
                out_events[read_count].write(out_record);
                read_count += 1;
                arena_written += payload.len();
                last_seq = Some(event.sequence());
            }
        }

        let next_cursor = match (blocked, last_seq) {
            (false, _) => self.window.next,
            (true, Some(seq)) => seq.saturating_add(1),
            (true, None) => first_cursor,
        };
        let status_flags = if blocked { BATCH_STATUS_INSUFFICIENT_BUFFER } else { 0 };
        let reported_arena = if blocked && read_count == 0 {
            total_arena_needed
        } else {
            arena_written as u32
        };

        FfiEngineEventBatchInfo {
            first_cursor,
            next_cursor,
            oldest_available: self.window.oldest,
            oldest_frame: self.window.oldest_frame,
            read_count: read_count as u32,
            total_available,
            arena_written: reported_arena,
            status_flags,
        }
    }
}
