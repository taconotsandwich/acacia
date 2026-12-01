//! Unified engine event table, coalescing stream, and C-ABI transport types.
//!
//! Every runtime domain publishes its script-visible events into the single
//! [`EngineEventQueue`] resource using `(EventId, EventPhase)` rows declared
//! in [`ENGINE_EVENT_TABLE`]. Continuous `EventPhase::Update` emissions
//! coalesce per `(source, event_id)` within the open frame while discrete
//! `Start`, `End`, and `Cancel` events preserve exact emission order.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod ids;
pub mod queue;
pub mod table;
pub mod wire;

pub use acacia_value::ValueShape;
pub use ids::{EventBlock, EventId, EventPhase};
#[cfg(feature = "ecs")]
pub use queue::{EngineEvent, EngineEventIter};
pub use queue::{
    EngineEventEntry, EngineEventQueue, EventDraft, EventDrainQuery, MAX_FRAME_ARENA_BYTES, RETAINED_EVENT_FRAMES,
    entity_to_u64, u64_to_entity,
};
#[cfg(feature = "std")]
pub use queue::{ThreadEventProxyReader, read_thread_event_proxy, set_thread_event_proxy};
pub use table::{ENGINE_EVENT_TABLE, EventPayloadKind, EventTableRow, domain_block_name, lookup_event_row};
pub use wire::{
    ArenaReader, ArenaWriter, BATCH_STATUS_CURSOR_OVERRUN, BATCH_STATUS_INSUFFICIENT_BUFFER,
    BATCH_STATUS_INVALID_CURSOR, DRAIN_FLAG_ADVANCE_CURSOR, DRAIN_FLAG_ALLOW_UI_PROXY, FfiEngineEvent,
    FfiEngineEventBatchInfo, decode_value, encode_value,
};

#[cfg(test)]
mod tests;
