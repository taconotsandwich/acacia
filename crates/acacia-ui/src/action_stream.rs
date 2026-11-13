//! The retained semantic action stream.
//!
//! One canonical [`UiActionEvent`] record is published for every semantic UI
//! action, and every language surface reads the same records. Reads are
//! non-draining: a consumer names the cursor it left off at and the stream
//! answers with the actions from there, so C#, direct Rust systems, and Rust
//! scripts observe the same frame independently.
//!
//! Retention is bounded and explicit. Each frame owns its own byte arena for
//! the variable UTF-8 a payload carries, the stream keeps a fixed number of
//! those frames, and a cursor that has fallen out of the retained window is
//! answered with [`UiActionReadErrorData::CursorOverrun`], never with silence.

pub(crate) mod read;

use std::collections::VecDeque;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_ui_api::{
    AbiType, UI_ABI_MAX_ACTION_COUNT, UiActionEvent, UiActionModifiers, UiActionPayload,
    UiElementId, UiEventKey, UiStringRef,
};

/// How many frames of semantic actions the stream retains.
///
/// Input publishes in `EarlyUpdate` and the mount pass publishes in
/// `LateUpdate`, so a consumer reading once per frame is always at least one
/// frame behind the newest mount action. Retaining several frames leaves that
/// consumer a cursor read that succeeds rather than one that overruns.
pub const UI_RETAINED_ACTION_FRAMES: usize = 4;

/// Largest byte arena one frame's payload text may occupy.
pub const UI_ACTION_FRAME_ARENA_BYTES: usize = 1024 * 1024;

/// One retained action, with the runtime coordinates a direct in-process
/// consumer addresses it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiActionRecord {
    /// Canvas that produced the action.
    pub canvas: Entity,
    /// DOM node the action is addressed to.
    pub node: u32,
    /// The canonical record every language surface reads. Payload references
    /// name bytes in the producing frame's arena.
    pub event: UiActionEvent,
}

/// The element one action is addressed to: the node a direct in-process
/// consumer reads, and the handle every language surface reads.
#[derive(Clone, Debug)]
pub struct UiActionSource {
    pub node: u32,
    pub element: UiElementId,
    pub authored_id: String,
    pub collection: Option<(UiElementId, crate::UiSelectionKey)>,
    /// The events that go no further up than this element, one bit per event
    /// id.
    pub stop: u32,
    /// The ancestors that hear this element's events or end their way up,
    /// nearest first.
    pub listeners: Vec<UiActionListener>,
}

/// An ancestor on the way up from the element an action happened at.
#[derive(Clone, Debug)]
pub struct UiActionListener {
    /// The events this ancestor asked to hear, one bit per event id.
    pub hears: u32,
    /// The ancestor, as the source its copy of an action is addressed to.
    pub source: UiActionSource,
}

impl Default for UiActionSource {
    fn default() -> Self {
        Self {
            node: 0,
            element: UiElementId::NONE,
            authored_id: String::new(),
            collection: None,
            stop: 0,
            listeners: Vec::new(),
        }
    }
}

/// One frame's actions and the arena their payload text lives in.
struct UiActionFrame {
    frame: u64,
    first_sequence: u64,
    arena: Vec<u8>,
    records: Vec<UiActionRecord>,
}

impl UiActionFrame {
    fn new(frame: u64, first_sequence: u64) -> Self {
        Self {
            frame,
            first_sequence,
            arena: Vec::new(),
            records: Vec::new(),
        }
    }
}

/// The bounded, non-draining store of published semantic actions.
pub struct UiActionStream {
    frames: VecDeque<UiActionFrame>,
    frame: u64,
    next_sequence: u64,
}

impl Resource for UiActionStream {}

impl Default for UiActionStream {
    fn default() -> Self {
        Self::new()
    }
}

impl UiActionStream {
    /// An empty stream positioned on frame zero.
    pub fn new() -> Self {
        let mut frames = VecDeque::with_capacity(UI_RETAINED_ACTION_FRAMES);
        frames.push_back(UiActionFrame::new(0, 0));
        Self {
            frames,
            frame: 0,
            next_sequence: 0,
        }
    }

    /// Open the next frame, retiring the oldest retained one when the window
    /// is full. A cursor into a retired frame overruns on its next read.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.frames
            .push_back(UiActionFrame::new(self.frame, self.next_sequence));
        while self.frames.len() > UI_RETAINED_ACTION_FRAMES {
            self.frames.pop_front();
        }
    }

    /// The frame actions are currently published into.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Cursor the next read that wants only new actions starts at.
    pub fn next_cursor(&self) -> u64 {
        self.next_sequence
    }

    /// Actions published into the frame currently open, in publication order.
    pub fn current_frame_actions(&self) -> &[UiActionRecord] {
        self.frames
            .back()
            .map(|frame| frame.records.as_slice())
            .unwrap_or(&[])
    }

    /// Every retained action, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &UiActionRecord> {
        self.frames.iter().flat_map(|frame| frame.records.iter())
    }

    /// Every retained action, oldest first, paired with the arena its payload
    /// names.
    ///
    /// A payload reference is an offset into the arena of the frame that
    /// published it, so an action and its bytes are only meaningful together.
    /// Pairing them is what lets a consumer copy what it needs out before
    /// retention retires the frame underneath it.
    pub(crate) fn iter_with_arena(&self) -> impl Iterator<Item = (&UiActionRecord, &[u8])> {
        self.frames.iter().flat_map(|frame| {
            frame
                .records
                .iter()
                .map(|record| (record, frame.arena.as_slice()))
        })
    }

    /// Copy payload text into the open frame's arena.
    ///
    /// Returns `None` when the frame's arena is full; the caller must then
    /// not publish the action the text belongs to, because a payload that
    /// names bytes the arena does not hold is not a decodable record.
    pub fn push_text(&mut self, text: &str) -> Option<UiStringRef> {
        if text.is_empty() {
            return Some(UiStringRef::EMPTY);
        }
        let arena = &mut self.frames.back_mut()?.arena;
        if arena.len() + text.len() > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = arena.len() as u32;
        arena.extend_from_slice(text.as_bytes());
        Some(UiStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    pub(crate) fn push_slice<T: AbiType>(
        &mut self,
        values: &[T],
    ) -> Option<acacia_ui_api::UiSliceRef<T>> {
        if values.is_empty() {
            return Some(acacia_ui_api::UiSliceRef::EMPTY);
        }
        let arena = &mut self.frames.back_mut()?.arena;
        let align = T::ABI_ALIGN as usize;
        let start = arena.len().div_ceil(align) * align;
        let size = T::ABI_SIZE as usize;
        let end = start.checked_add(values.len().checked_mul(size)?)?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        arena.resize(end, 0);
        for (value, bytes) in values.iter().zip(arena[start..].chunks_exact_mut(size)) {
            value.abi_write(bytes);
        }
        Some(acacia_ui_api::UiSliceRef::new(
            start as u32,
            values.len() as u32,
        ))
    }

    /// Publish one action.
    ///
    /// `source` is the identity the mounted instance gave the element the
    /// action happened at, and the ancestors on its way up. The stream
    /// retains what it is handed: who a handle names is the instance's to
    /// say, not the stream's.
    ///
    /// The element the action happened at always receives it. Each ancestor
    /// that asked to hear the event then receives a copy addressed to itself,
    /// nearest first, until an element the event stops at.
    ///
    /// Returns whether the element the action happened at received it. A
    /// malformed record is refused rather than retained: a payload that does
    /// not belong to the event, a payload that breaks a field constraint (a
    /// non-finite coordinate, a pressure outside `[0, 1]`, a still pan
    /// carrying movement), and a frame already holding the ABI's per-frame
    /// maximum. Everything the stream retains therefore decodes, so a later
    /// read can never fail on data this runtime produced.
    pub fn push(
        &mut self,
        canvas: Entity,
        source: UiActionSource,
        window: u64,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> bool {
        let action = UiAction {
            canvas,
            window,
            key,
            modifiers,
            payload,
            origin: source.element,
        };
        if !self.deliver(&source, &action) {
            return false;
        }
        let bit = key.id.bit();
        if source.stop & bit != 0 {
            return true;
        }
        for listener in &source.listeners {
            if listener.hears & bit != 0 && !self.deliver(&listener.source, &action) {
                break;
            }
            if listener.source.stop & bit != 0 {
                break;
            }
        }
        true
    }

    /// Retain one record of `action`, addressed to `source`.
    fn deliver(&mut self, source: &UiActionSource, action: &UiAction) -> bool {
        let Some(authored_id) = self.push_text(&source.authored_id) else {
            return false;
        };
        let (collection_view, collection_key) = match &source.collection {
            Some((view, key)) => {
                let key = match key {
                    crate::UiSelectionKey::Integer(value) => {
                        acacia_ui_api::UiCollectionKey::integer(*value)
                    }
                    crate::UiSelectionKey::Text(value) => {
                        let Some(text) = self.push_text(value) else {
                            return false;
                        };
                        acacia_ui_api::UiCollectionKey::text(text)
                    }
                };
                (
                    acacia_ui_api::UiOptionElementId::some(*view),
                    acacia_ui_api::UiOptionCollectionKey::some(key),
                )
            }
            None => (
                acacia_ui_api::UiOptionElementId::none(),
                acacia_ui_api::UiOptionCollectionKey::none(),
            ),
        };
        let sequence = self.next_sequence;
        let Some(frame) = self.frames.back_mut() else {
            return false;
        };
        if frame.records.len() >= UI_ABI_MAX_ACTION_COUNT as usize {
            return false;
        }
        let Some(mut event) = UiActionEvent::new(
            frame.frame,
            sequence,
            action.window,
            source.element,
            action.key,
            action.modifiers,
            action.payload,
        ) else {
            return false;
        };
        event.origin = action.origin;
        event.authored_id = authored_id;
        event.collection_view = collection_view;
        event.collection_key = collection_key;
        if !encodes(&event) {
            return false;
        }
        frame.records.push(UiActionRecord {
            canvas: action.canvas,
            node: source.node,
            event,
        });
        self.next_sequence += 1;
        true
    }
}

/// What one publish reports, whichever element a record of it is addressed
/// to.
struct UiAction {
    canvas: Entity,
    window: u64,
    key: UiEventKey,
    modifiers: UiActionModifiers,
    payload: UiActionPayload,
    /// The element the action happened at.
    origin: UiElementId,
}

/// Whether one action survives a round trip through its own wire encoding.
///
/// This is the production-side rejection of a malformed payload. It runs every
/// constraint the ABI declares -- the record's own `validate`, and each
/// field's -- against the exact bytes a reader will decode.
fn encodes(event: &UiActionEvent) -> bool {
    const SIZE: usize = <UiActionEvent as AbiType>::ABI_SIZE as usize;
    let mut bytes = [0u8; SIZE];
    event.abi_write(&mut bytes);
    UiActionEvent::abi_read(&bytes).is_ok()
}

#[cfg(test)]
#[path = "tests/action_stream/mod.rs"]
mod tests;
