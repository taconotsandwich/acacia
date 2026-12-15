//! The semantic action stream, as a script reads it.

use acacia_core::Entity;
use acacia_ecs::{Event, Resource};
use acacia_ui_api::{
    UIActionCommand, UIActionCursor, UIActionCursorOverrun, UIActionDrag, UIActionEvent as CanonicalAction,
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UICollectionKey, UIElementId, UIEventId, UIEventPhase,
    UIOptionValue, UIPropertyId, UISliceRef, UIStringRef, UIValue, UIValueData,
};

use super::arena::{UIMessageArena, arena_slice, arena_str};
use acacia_ui_mount::action_events::UIActionRecord;

/// One semantic UI action, delivered to a script as an ECS event.
///
/// The canonical record is carried whole, so what a script reads and what a
/// managed caller reads are the same fact in the same shape. What the wrapper
/// adds is the canvas that produced the action and an arena of its own: the
/// stream's retention is bounded, so a payload that names the producing frame's
/// bytes would stop resolving the moment that frame was retired. The bytes this
/// action names are copied here and belong to it for as long as it exists.
///
/// The wrapper is also what makes the record an [`Event`] at all: the canonical
/// record lives in the language-surface crate, which has no dependency on the
/// ECS and so cannot implement the trait itself.
#[derive(Clone, Debug, PartialEq)]
pub struct UIActionEvent {
    /// Canvas that produced the action.
    pub canvas: Entity,
    /// The canonical action record. Every reference its payload carries names
    /// this action's own [`arena`](Self::arena).
    pub action: CanonicalAction,
    arena: UIMessageArena,
}

impl Event for UIActionEvent {}

impl UIActionEvent {
    /// Copy `record` and everything its payload names out of `source`.
    pub(super) fn copied(record: &UIActionRecord, source: &[u8]) -> Self {
        let mut arena = UIMessageArena::new();
        let payload = copy_payload(record.event.payload, source, &mut arena);
        Self {
            canvas: record.canvas,
            action: CanonicalAction {
                payload,
                authored_id: copy_str(record.event.authored_id, source, &mut arena),
                collection_key: record
                    .event
                    .collection_key
                    .get()
                    .map_or_else(acacia_ui_api::UIOptionCollectionKey::none, |key| {
                        acacia_ui_api::UIOptionCollectionKey::some(copy_key(key, source, &mut arena))
                    }),
                ..record.event
            },
            arena,
        }
    }

    /// The bytes every reference in this action's payload names.
    pub fn arena(&self) -> &[u8] {
        self.arena.bytes()
    }

    /// What happened: the event and the stage of it.
    pub fn what(&self) -> (UIEventId, UIEventPhase) {
        self.action.what()
    }

    /// Whether a listener can cancel what the action goes on to do.
    pub fn cancelable(&self) -> bool {
        self.action.event.cancelable(self.action.phase)
    }

    /// How the action reached its source during dispatch.
    pub fn dispatch_phase(&self) -> acacia_ui_api::UIDispatchPhase {
        self.action.dispatch_phase
    }

    /// The property edited by an input or a change action.
    pub fn edited(&self) -> Option<UIPropertyId> {
        self.action.edited()
    }

    /// The property that changed, when the action reports a change.
    pub fn changed(&self) -> Option<UIPropertyId> {
        self.action.changed()
    }

    /// What the event names, or zero when it names nothing.
    pub fn subject(&self) -> u32 {
        self.action.subject
    }

    /// The element the action is addressed to.
    pub fn source(&self) -> UIElementId {
        self.action.source
    }

    /// The frame that produced the action.
    pub fn frame(&self) -> u64 {
        self.action.frame
    }

    /// Where the action sits in the stream's total order.
    pub fn sequence(&self) -> u64 {
        self.action.sequence
    }

    /// The window the action happened on.
    pub fn window(&self) -> u64 {
        self.action.window
    }

    /// The modifier keys held while it happened.
    pub fn modifiers(&self) -> UIActionModifiers {
        self.action.modifiers
    }

    /// The decoded payload, when it decodes.
    pub fn payload(&self) -> Option<UIActionPayloadData> {
        self.action.payload.data().ok()
    }

    /// The text a change carries, when the property that changed holds text.
    pub fn text(&self) -> Option<&str> {
        let UIActionPayloadData::Value(value) = self.payload()? else {
            return None;
        };
        match value.data().ok()? {
            UIValueData::Text(text) => arena_str(self.arena.bytes(), text),
            _ => None,
        }
    }

    /// The keys a change carries, when the property that changed holds a key
    /// list.
    pub fn keys(&self) -> Option<Vec<UICollectionKey>> {
        let UIActionPayloadData::Value(value) = self.payload()? else {
            return None;
        };
        match value.data().ok()? {
            UIValueData::CollectionKeys(keys) => arena_slice(self.arena.bytes(), keys),
            _ => None,
        }
    }

    /// Authored control id, independent of a virtual row's current mount.
    pub fn authored_id(&self) -> &str {
        arena_str(self.arena(), self.action.authored_id).unwrap_or_default()
    }

    /// Stable text row key captured with this action.
    pub fn item_text_key(&self) -> Option<&str> {
        let key = self.action.collection_key.get()?;
        (key.kind == acacia_ui_api::UICollectionKeyKind::Text)
            .then(|| arena_str(self.arena(), key.text))
            .flatten()
    }
}

/// Copy everything `payload` names out of `source` and into `out`, answering
/// the payload that names the copies.
///
/// A payload that does not decode is carried unchanged: it names nothing this
/// can copy, and refusing to publish the action would lose the fact that it
/// happened.
fn copy_payload(payload: UIActionPayload, source: &[u8], out: &mut UIMessageArena) -> UIActionPayload {
    let Ok(data) = payload.data() else {
        return payload;
    };
    let copied = match data {
        UIActionPayloadData::Value(value) => UIActionPayloadData::Value(copy_value(value, source, out)),
        UIActionPayloadData::Command(command) => UIActionPayloadData::Command(UIActionCommand {
            action: command.action,
            argument: copy_option_value(command.argument, source, out),
        }),
        UIActionPayloadData::Drag(drag) => UIActionPayloadData::Drag(UIActionDrag {
            value: copy_value(drag.value, source, out),
            ..drag
        }),
        // Every remaining payload is inline: it names no bytes at all, so it
        // already travels whole.
        _ => return payload,
    };
    UIActionPayload::new(copied)
}

fn copy_str(text: UIStringRef, source: &[u8], out: &mut UIMessageArena) -> UIStringRef {
    arena_str(source, text).map_or(UIStringRef::EMPTY, |text| out.push_str(text))
}

fn copy_value(value: UIValue, source: &[u8], out: &mut UIMessageArena) -> UIValue {
    match value.data() {
        Ok(UIValueData::Text(text)) => UIValue::text(copy_str(text, source, out)),
        Ok(UIValueData::CollectionKey(key)) => UIValue::new(UIValueData::CollectionKey(copy_key(key, source, out))),
        Ok(UIValueData::CollectionKeys(keys)) => {
            UIValue::new(UIValueData::CollectionKeys(copy_keys(keys, source, out)))
        }
        _ => value,
    }
}

fn copy_option_value(value: UIOptionValue, source: &[u8], out: &mut UIMessageArena) -> UIOptionValue {
    match value.get() {
        Some(value) => UIOptionValue::some(copy_value(value, source, out)),
        None => UIOptionValue::none(),
    }
}

fn copy_key(key: UICollectionKey, source: &[u8], out: &mut UIMessageArena) -> UICollectionKey {
    UICollectionKey {
        text: copy_str(key.text, source, out),
        ..key
    }
}

fn copy_keys(
    keys: UISliceRef<UICollectionKey>,
    source: &[u8],
    out: &mut UIMessageArena,
) -> UISliceRef<UICollectionKey> {
    let copied: Vec<UICollectionKey> = arena_slice(source, keys)
        .unwrap_or_default()
        .into_iter()
        .map(|key| copy_key(key, source, out))
        .collect();
    out.push_slice(&copied)
}

/// Where the script-facing projection has read the action stream up to.
///
/// The stream itself is never drained: this is one consumer's position in it,
/// held beside the stream so that managed callers, direct Rust systems and
/// scripts each keep their own. Retention is bounded, so a cursor can fall out
/// of the retained window -- after a stall, or a host that skipped frames. That
/// is reported here as [`overrun`](Self::overrun) and the projection restarts
/// from the oldest action the stream can still serve, so actions are never
/// dropped without the host being able to say that they were.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct UIScriptActionCursor {
    cursor: u64,
    overrun: Option<UIActionCursorOverrun>,
}

impl Resource for UIScriptActionCursor {}

impl UIScriptActionCursor {
    /// A cursor at the start of the stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the next read starts.
    pub fn cursor(&self) -> UIActionCursor {
        UIActionCursor::new(self.cursor)
    }

    /// The overrun the last read reported, if it reported one.
    ///
    /// Cleared by the first read that does not overrun, so this describes the
    /// most recent read rather than the history of the process.
    pub fn overrun(&self) -> Option<UIActionCursorOverrun> {
        self.overrun
    }

    /// Record one read: it ran up to `next`, and `overrun` says whether the
    /// cursor had fallen out of the retained window before it started.
    ///
    /// The two are recorded together because they describe the same read. A
    /// read that reports an overrun still advances -- it served what the stream
    /// could still serve -- so clearing the report as part of advancing would
    /// leave a host no frame in which to observe it.
    pub(crate) fn read(&mut self, next: u64, overrun: Option<UIActionCursorOverrun>) {
        self.cursor = next;
        self.overrun = overrun;
    }
}
