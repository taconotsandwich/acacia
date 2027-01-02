//! Single unified per-frame event queue, Update coalescing, and ECS bridge.

use acacia_core::engine::EntityBits;
use alloc::{collections::VecDeque, vec::Vec};

use acacia_core::Entity;
use acacia_value::ValueShape;
use hashbrown::HashMap;

use crate::ids::{EventBlock, EventId, EventPhase, MAX_EVENT_BLOCKS};
use crate::table::{ENGINE_EVENT_TABLE, lookup_event_row};
use crate::wire::{
    ArenaWriter, BATCH_STATUS_CURSOR_OVERRUN, BATCH_STATUS_INSUFFICIENT_BUFFER, BATCH_STATUS_INVALID_CURSOR,
    DRAIN_FLAG_ADVANCE_CURSOR, FfiEngineEvent, FfiEngineEventBatchInfo,
};

/// Number of completed/open frames retained in the sliding history window.
pub const RETAINED_EVENT_FRAMES: usize = 4;

/// Maximum variable-payload arena bytes retained for one frame.
pub const MAX_FRAME_ARENA_BYTES: usize = 4 * 1024 * 1024;

/// Key controlling `EventPhase::Update` coalescing: continuous updates with the
/// same source coordinates and event id collapse once per open batch (latest
/// payload wins).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CoalesceKey {
    event_id: u16,
    source_entity: u64,
    target_entity: u64,
    source_id: u64,
    target_id: u64,
    subject_u64: u64,
}

impl CoalesceKey {
    const fn from_record(record: &FfiEngineEvent) -> Self {
        Self {
            event_id: record.event_id,
            source_entity: record.source_entity,
            target_entity: record.target_entity,
            source_id: record.source_id,
            target_id: record.target_id,
            subject_u64: record.subject_u64,
        }
    }
}

/// Caller-supplied fields for pushing one event into [`EngineEventQueue`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventDraft {
    pub id: EventId,
    pub phase: EventPhase,
    pub value_shape: Option<ValueShape>,
    pub source_entity: Entity,
    pub target_entity: Entity,
    pub source_id: u64,
    pub target_id: u64,
    pub subject_u64: u64,
    pub u64_aux: u64,
    pub f64_0: f64,
    pub flags: u32,
    pub u32_0: u32,
    pub u32_1: u32,
    pub u32_2: u32,
    pub u32_3: u32,
    pub f32_0: f32,
    pub f32_1: f32,
    pub f32_2: f32,
    pub f32_3: f32,
    pub f32_4: f32,
    pub f32_5: f32,
    pub f32_6: f32,
    pub f32_7: f32,
}

impl Default for EventDraft {
    fn default() -> Self {
        Self::new(EventId::APP_QUIT, EventPhase::End)
    }
}

impl EventDraft {
    /// Creates a draft for `(id, phase)` anchored at `source_entity`.
    pub const fn new(id: EventId, phase: EventPhase) -> Self {
        Self {
            id,
            phase,
            value_shape: None,
            source_entity: Entity::PLACEHOLDER,
            target_entity: Entity::PLACEHOLDER,
            source_id: 0,
            target_id: 0,
            subject_u64: 0,
            u64_aux: 0,
            f64_0: 0.0,
            flags: 0,
            u32_0: 0,
            u32_1: 0,
            u32_2: 0,
            u32_3: 0,
            f32_0: 0.0,
            f32_1: 0.0,
            f32_2: 0.0,
            f32_3: 0.0,
            f32_4: 0.0,
            f32_5: 0.0,
            f32_6: 0.0,
            f32_7: 0.0,
        }
    }

    fn to_record(self, sequence: u64, frame: u64, shape: ValueShape, offset: u32, len: u32) -> FfiEngineEvent {
        FfiEngineEvent {
            source_entity: entity_to_u64(self.source_entity),
            target_entity: entity_to_u64(self.target_entity),
            sequence,
            frame,
            source_id: self.source_id,
            target_id: self.target_id,
            subject_u64: self.subject_u64,
            u64_aux: self.u64_aux,
            f64_0: self.f64_0,
            flags: self.flags,
            u32_0: self.u32_0,
            u32_1: self.u32_1,
            u32_2: self.u32_2,
            u32_3: self.u32_3,
            f32_0: self.f32_0,
            f32_1: self.f32_1,
            f32_2: self.f32_2,
            f32_3: self.f32_3,
            f32_4: self.f32_4,
            f32_5: self.f32_5,
            f32_6: self.f32_6,
            f32_7: self.f32_7,
            payload_offset: offset,
            payload_len: len,
            event_id: self.id.0,
            phase: self.phase as u8,
            value_shape: shape as u8,
        }
    }
}

/// Converts [`Entity`] to raw bits using `(generation << 32) | index`, returning `0`
/// for [`Entity::PLACEHOLDER`].
pub fn entity_to_u64(entity: Entity) -> u64 {
    if entity.index() == u32::MAX && entity.generation() == 0 {
        0
    } else {
        ((entity.generation() as u64) << 32) | (entity.index() as u64)
    }
}

/// Converts raw bits back to [`Entity`], treating `0` as [`Entity::PLACEHOLDER`].
pub fn u64_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

/// Borrowed view of one stored event alongside its frame payload arena slice.
#[derive(Clone, Copy, Debug)]
pub struct EngineEventEntry<'a> {
    pub record: &'a FfiEngineEvent,
    pub payload: &'a [u8],
}

/// Parameters controlling [`EngineEventQueue::read_batch`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventDrainQuery {
    /// Bitmask of 256-ID domain blocks (`bit = event_id >> 8`) to include.
    pub domain_mask: u32,
    /// Optional entity filter (`0` matches every entity; non-zero matches `source_entity`).
    pub entity_filter: u64,
    /// Caller-supplied start sequence when `flags & DRAIN_FLAG_ADVANCE_CURSOR == 0`.
    pub cursor: u64,
    /// Drain flags (`DRAIN_FLAG_*`).
    pub flags: u32,
}

/// A frame's arena is compacted once it holds at least this many bytes and
/// at least half of them belong to payloads that merged updates replaced.
/// Below it a frame never pays for compaction.
const RECLAIM_ARENA_FROM_BYTES: usize = MAX_FRAME_ARENA_BYTES / 2;

struct EventFrame {
    frame: u64,
    first_sequence: u64,
    records: Vec<FfiEngineEvent>,
    arena: Vec<u8>,
    /// Arena bytes of payloads no record points at any more: an `Update`
    /// that merged into an unread record left its old payload behind.
    replaced_bytes: usize,
    update_slots: HashMap<CoalesceKey, usize>,
}

impl EventFrame {
    fn new(frame: u64, first_sequence: u64) -> Self {
        Self {
            frame,
            first_sequence,
            records: Vec::new(),
            arena: Vec::new(),
            replaced_bytes: 0,
            update_slots: HashMap::new(),
        }
    }

    fn reset(&mut self, frame: u64, first_sequence: u64) {
        self.frame = frame;
        self.first_sequence = first_sequence;
        self.records.clear();
        self.arena.clear();
        self.replaced_bytes = 0;
        self.update_slots.clear();
    }

    /// Copies the payloads the records point at into a fresh arena, in
    /// record order, and drops the replaced ones, so updates that keep
    /// merging cannot fill the arena with payloads nobody reads.
    fn reclaim_replaced_payloads(&mut self) {
        let mut arena = Vec::with_capacity(self.arena.len().saturating_sub(self.replaced_bytes));
        for record in &mut self.records {
            if record.payload_len == 0 {
                continue;
            }
            let start = record.payload_offset as usize;
            let end = start + record.payload_len as usize;
            record.payload_offset = arena.len() as u32;
            arena.extend_from_slice(&self.arena[start..end]);
        }
        self.arena = arena;
        self.replaced_bytes = 0;
    }
}

/// Unified per-world queue storing events across every domain block (`0x0000..=0x09FF`).
pub struct EngineEventQueue {
    frames: VecDeque<EventFrame>,
    spare: Option<EventFrame>,
    frame: u64,
    next_sequence: u64,
    domain_cursors: [u64; MAX_EVENT_BLOCKS],
    highest_read_cursor: u64,
    #[cfg(feature = "ecs")]
    ecs_cursor: u64,
    #[cfg(feature = "ecs")]
    ecs_synced_frame: Option<u64>,
}

#[cfg(feature = "ecs")]
impl acacia_ecs::Resource for EngineEventQueue {}

impl Default for EngineEventQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineEventQueue {
    /// Creates an empty queue positioned on frame `0`.
    pub fn new() -> Self {
        let mut frames = VecDeque::with_capacity(RETAINED_EVENT_FRAMES);
        frames.push_back(EventFrame::new(0, 0));
        Self {
            frames,
            spare: None,
            frame: 0,
            next_sequence: 0,
            domain_cursors: [0; MAX_EVENT_BLOCKS],
            highest_read_cursor: 0,
            #[cfg(feature = "ecs")]
            ecs_cursor: 0,
            #[cfg(feature = "ecs")]
            ecs_synced_frame: None,
        }
    }

    /// Current open frame index.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Payload arena bytes written in the active open frame.
    pub fn open_arena_len(&self) -> usize {
        self.frames.back().map_or(0, |frame| frame.arena.len())
    }

    /// Event records stored in the active open frame.
    pub fn open_records_len(&self) -> usize {
        self.frames.back().map_or(0, |frame| frame.records.len())
    }

    /// Oldest sequence still retained in the sliding frame window.
    pub fn oldest_cursor(&self) -> u64 {
        self.frames
            .front()
            .map_or(self.next_sequence, |frame| frame.first_sequence)
    }

    /// Frame number that opened [`Self::oldest_cursor`].
    pub fn oldest_frame(&self) -> u64 {
        self.frames.front().map_or(0, |frame| frame.frame)
    }

    /// Exclusive upper bound (`next_sequence`) of pushed events.
    pub fn next_cursor(&self) -> u64 {
        self.next_sequence
    }

    /// Opens a fresh frame and retires frames beyond [`RETAINED_EVENT_FRAMES`],
    /// recycling buffer capacity when available.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
        let next_frame = if self.frames.len() >= RETAINED_EVENT_FRAMES {
            let mut recycled = self.frames.pop_front().expect("len >= RETAINED_EVENT_FRAMES");
            recycled.reset(self.frame, self.next_sequence);
            recycled
        } else if let Some(mut spare) = self.spare.take() {
            spare.reset(self.frame, self.next_sequence);
            spare
        } else {
            EventFrame::new(self.frame, self.next_sequence)
        };
        self.frames.push_back(next_frame);
        let oldest = self.oldest_cursor();
        for cursor in &mut self.domain_cursors {
            if *cursor < oldest {
                *cursor = oldest;
            }
        }
        if self.highest_read_cursor < oldest {
            self.highest_read_cursor = oldest;
        }
    }

    /// Drops every buffered event and resets cursors (used when resetting a test/play session).
    pub fn clear(&mut self) {
        if let Some(mut first) = self.frames.pop_front() {
            first.reset(0, 0);
            self.frames.clear();
            self.frames.push_back(first);
        } else {
            self.frames.push_back(EventFrame::new(0, 0));
        }
        self.frame = 0;
        self.next_sequence = 0;
        self.domain_cursors = [0; MAX_EVENT_BLOCKS];
        self.highest_read_cursor = 0;
        #[cfg(feature = "ecs")]
        {
            self.ecs_cursor = 0;
            self.ecs_synced_frame = None;
        }
    }

    /// Pushes one event with zero variable arena payload.
    ///
    /// Returns `Some(sequence)` if valid and accepted, or `None` if `(draft.id, draft.phase)`
    /// has no active row in [`ENGINE_EVENT_TABLE`].
    pub fn push(&mut self, draft: EventDraft) -> Option<u64> {
        self.push_with_arena(draft, |_| true)
    }

    /// Pushes one event and lets `write_arena` append variable-length bytes into
    /// the current frame's arena.
    ///
    /// `Update`-phase events coalesce per `(event_id, source, target, subject)` within
    /// the unread tail of the open frame (latest payload wins), whereas `Start`, `End`,
    /// and `Cancel` events preserve exact emission order. The bytes of a replaced
    /// payload are reclaimed, so `None` means the frame's live payloads fill the arena.
    pub fn push_with_arena(
        &mut self,
        draft: EventDraft,
        write_arena: impl FnOnce(&mut ArenaWriter<'_>) -> bool,
    ) -> Option<u64> {
        let row = lookup_event_row(draft.id, draft.phase)?;
        let shape = draft.value_shape.unwrap_or(row.shape);
        let frame_number = self.frame;
        let current = self.frames.back_mut()?;
        if current.arena.len() >= RECLAIM_ARENA_FROM_BYTES && current.replaced_bytes * 2 >= current.arena.len() {
            current.reclaim_replaced_payloads();
        }
        let (offset, len) = {
            let mut writer = ArenaWriter::new(&mut current.arena, MAX_FRAME_ARENA_BYTES);
            if !write_arena(&mut writer) {
                writer.rollback();
                return None;
            }
            writer.span()
        };

        let provisional = draft.to_record(self.next_sequence, frame_number, shape, offset, len);
        let key = CoalesceKey::from_record(&provisional);

        if draft.phase == EventPhase::Update {
            if let Some(&slot_idx) = current.update_slots.get(&key)
                && let Some(existing) = current.records.get_mut(slot_idx)
                && existing.sequence >= self.highest_read_cursor
            {
                let seq = existing.sequence;
                current.replaced_bytes += existing.payload_len as usize;
                *existing = draft.to_record(seq, frame_number, shape, offset, len);
                return Some(seq);
            }
            let seq = self.next_sequence;
            self.next_sequence = self.next_sequence.saturating_add(1);
            let slot_idx = current.records.len();
            current
                .records
                .push(draft.to_record(seq, frame_number, shape, offset, len));
            current.update_slots.insert(key, slot_idx);
            return Some(seq);
        }

        current.update_slots.remove(&key);
        let seq = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        current
            .records
            .push(draft.to_record(seq, frame_number, shape, offset, len));
        Some(seq)
    }

    /// Reads matching events into `out_events` and copies each event's variable payload
    /// into `out_arena`, rewriting `payload_offset` to index `out_arena`.
    pub fn read_batch(
        &mut self,
        query: EventDrainQuery,
        out_events: &mut [FfiEngineEvent],
        out_arena: &mut [u8],
    ) -> FfiEngineEventBatchInfo {
        self.read_batch_into(query, out_events, out_arena)
    }

    /// Zero-allocation drain straight into caller-provided (possibly uninitialized) FFI buffers.
    pub fn read_batch_uninit(
        &mut self,
        query: EventDrainQuery,
        out_events: &mut [core::mem::MaybeUninit<FfiEngineEvent>],
        out_arena: &mut [core::mem::MaybeUninit<u8>],
    ) -> FfiEngineEventBatchInfo {
        self.read_batch_into(query, out_events, out_arena)
    }

    fn read_batch_into<E: EventSliceTarget + ?Sized, A: ArenaSliceTarget + ?Sized>(
        &mut self,
        query: EventDrainQuery,
        out_events: &mut E,
        out_arena: &mut A,
    ) -> FfiEngineEventBatchInfo {
        let oldest = self.oldest_cursor();
        let oldest_frame = self.oldest_frame();
        let next_head = self.next_sequence;
        let advance = (query.flags & DRAIN_FLAG_ADVANCE_CURSOR) != 0;

        if !advance {
            if query.cursor > next_head {
                return FfiEngineEventBatchInfo {
                    first_cursor: next_head,
                    next_cursor: next_head,
                    oldest_available: oldest,
                    oldest_frame,
                    read_count: 0,
                    total_available: 0,
                    arena_written: 0,
                    status_flags: BATCH_STATUS_INVALID_CURSOR,
                };
            }
            if query.cursor < oldest {
                return FfiEngineEventBatchInfo {
                    first_cursor: oldest,
                    next_cursor: next_head,
                    oldest_available: oldest,
                    oldest_frame,
                    read_count: 0,
                    total_available: 0,
                    arena_written: 0,
                    status_flags: BATCH_STATUS_CURSOR_OVERRUN,
                };
            }
        }

        let mut total_available = 0u32;
        let mut total_arena_needed = 0u32;
        let mut read_count = 0usize;
        let mut arena_written = 0usize;
        let mut first_cursor = if advance { next_head } else { query.cursor };
        let mut last_written_seq: Option<u64> = None;
        let mut blocked = false;
        let mut max_seen_by_domain = self.domain_cursors;

        for frame in &self.frames {
            for record in &frame.records {
                let block = EventBlock::index(EventId(record.event_id));
                let block_bit = if block < 32 { 1u32 << block } else { 0 };
                if (query.domain_mask & block_bit) == 0 {
                    continue;
                }
                if query.entity_filter != 0 && record.source_entity != query.entity_filter {
                    continue;
                }
                let min_seq = if advance {
                    if block < MAX_EVENT_BLOCKS {
                        self.domain_cursors[block]
                    } else {
                        oldest
                    }
                } else {
                    query.cursor
                };
                if record.sequence < min_seq {
                    continue;
                }

                total_available = total_available.saturating_add(1);
                total_arena_needed = total_arena_needed.saturating_add(record.payload_len);

                if blocked {
                    continue;
                }
                let payload_len = record.payload_len as usize;
                let can_fit_event = read_count < out_events.slot_len();
                let can_fit_arena = arena_written
                    .checked_add(payload_len)
                    .is_some_and(|end| end <= out_arena.byte_len());
                if !can_fit_event || !can_fit_arena {
                    blocked = true;
                    continue;
                }

                let mut out_record = *record;
                if payload_len > 0 {
                    let src_start = record.payload_offset as usize;
                    let src_end = src_start + payload_len;
                    out_arena.write_bytes_at(arena_written, &frame.arena[src_start..src_end]);
                    out_record.payload_offset = arena_written as u32;
                    arena_written += payload_len;
                } else {
                    out_record.payload_offset = 0;
                }

                if read_count == 0 {
                    first_cursor = record.sequence;
                }
                out_events.write_event_at(read_count, out_record);
                read_count += 1;
                last_written_seq = Some(record.sequence);
                if advance && block < MAX_EVENT_BLOCKS {
                    let next_for_block = record.sequence.saturating_add(1);
                    if max_seen_by_domain[block] < next_for_block {
                        max_seen_by_domain[block] = next_for_block;
                    }
                }
            }
        }

        let next_cursor = match (advance, blocked, last_written_seq) {
            (_, false, _) => next_head,
            (_, true, Some(seq)) => seq.saturating_add(1),
            (true, true, None) => first_cursor,
            (false, true, None) => query.cursor,
        };

        if advance {
            if !blocked {
                for (block, cursor) in self.domain_cursors.iter_mut().enumerate() {
                    if (query.domain_mask & (1u32 << block)) != 0 {
                        *cursor = next_head;
                    }
                }
            } else if read_count > 0 {
                self.domain_cursors = max_seen_by_domain;
            }
        }

        let advanced_watermark = if read_count > 0 {
            next_cursor
        } else if !advance {
            query.cursor
        } else {
            0
        };
        if self.highest_read_cursor < advanced_watermark {
            self.highest_read_cursor = advanced_watermark;
        }

        let status_flags = if blocked { BATCH_STATUS_INSUFFICIENT_BUFFER } else { 0 };
        let reported_arena = if blocked && read_count == 0 {
            total_arena_needed
        } else {
            arena_written as u32
        };

        FfiEngineEventBatchInfo {
            first_cursor,
            next_cursor,
            oldest_available: oldest,
            oldest_frame,
            read_count: read_count as u32,
            total_available,
            arena_written: reported_arena,
            status_flags,
        }
    }

    /// Iterates every retained event matching `domain_mask` starting from `min_sequence`.
    pub fn iter_from(&self, domain_mask: u32, min_sequence: u64) -> impl Iterator<Item = EngineEventEntry<'_>> {
        self.frames.iter().flat_map(move |frame| {
            frame.records.iter().filter_map(move |record| {
                if record.sequence < min_sequence {
                    return None;
                }
                let bit = EventBlock::mask_for(EventId(record.event_id));
                if (domain_mask & bit) == 0 {
                    return None;
                }
                let start = record.payload_offset as usize;
                let end = start + record.payload_len as usize;
                Some(EngineEventEntry {
                    record,
                    payload: &frame.arena[start..end],
                })
            })
        })
    }

    /// Number of currently retained events across all retained frames.
    pub fn retained_len(&self) -> usize {
        self.frames.iter().map(|frame| frame.records.len()).sum()
    }

    /// Ensures the compile-time table stays valid (referenced by tests & verification).
    pub const fn table_len() -> usize {
        ENGINE_EVENT_TABLE.len()
    }

    /// Returns the number of unread events for the caller-managed cursor of `domain_mask`.
    pub fn unread_len(&self, domain_mask: u32) -> usize {
        self.unread_count_matching(domain_mask, |_| true)
    }

    /// Returns the number of unread events matching both `domain_mask` and `predicate`.
    pub fn unread_count_matching(&self, domain_mask: u32, mut predicate: impl FnMut(&FfiEngineEvent) -> bool) -> usize {
        let mut count = 0usize;
        for frame in &self.frames {
            for record in &frame.records {
                let block = EventBlock::index(EventId(record.event_id));
                let bit = if block < 32 { 1u32 << block } else { 0 };
                if (domain_mask & bit) == 0 {
                    continue;
                }
                let cursor = if block < MAX_EVENT_BLOCKS {
                    self.domain_cursors[block]
                } else {
                    0
                };
                if record.sequence >= cursor && predicate(record) {
                    count += 1;
                }
            }
        }
        count
    }

    /// Pre-allocates record capacity in every retained frame (including the active open frame)
    /// so steady-state emission can remain allocation-free.
    pub fn reserve_records(&mut self, min_capacity: usize) {
        for frame in &mut self.frames {
            let needed = min_capacity.saturating_sub(frame.records.len());
            frame.records.reserve(needed);
        }
    }

    /// Visits unread events matching `domain_mask` in-place (used for session reset transitions).
    pub fn map_open_domain(&mut self, domain_mask: u32, mut visitor: impl FnMut(&mut FfiEngineEvent)) {
        for frame in &mut self.frames {
            for record in &mut frame.records {
                let block = EventBlock::index(EventId(record.event_id));
                let bit = if block < 32 { 1u32 << block } else { 0 };
                if (domain_mask & bit) == 0 {
                    continue;
                }
                let cursor = if block < MAX_EVENT_BLOCKS {
                    self.domain_cursors[block]
                } else {
                    0
                };
                if record.sequence >= cursor {
                    visitor(record);
                }
            }
        }
    }
}

trait EventSliceTarget {
    fn slot_len(&self) -> usize;
    fn write_event_at(&mut self, index: usize, value: FfiEngineEvent);
}

impl EventSliceTarget for [FfiEngineEvent] {
    fn slot_len(&self) -> usize {
        self.len()
    }

    fn write_event_at(&mut self, index: usize, value: FfiEngineEvent) {
        self[index] = value;
    }
}

impl EventSliceTarget for [core::mem::MaybeUninit<FfiEngineEvent>] {
    fn slot_len(&self) -> usize {
        self.len()
    }

    fn write_event_at(&mut self, index: usize, value: FfiEngineEvent) {
        self[index].write(value);
    }
}

trait ArenaSliceTarget {
    fn byte_len(&self) -> usize;
    fn write_bytes_at(&mut self, offset: usize, src: &[u8]);
}

impl ArenaSliceTarget for [u8] {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn write_bytes_at(&mut self, offset: usize, src: &[u8]) {
        self[offset..offset + src.len()].copy_from_slice(src);
    }
}

impl ArenaSliceTarget for [core::mem::MaybeUninit<u8>] {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn write_bytes_at(&mut self, offset: usize, src: &[u8]) {
        for (dst, &byte) in self[offset..offset + src.len()].iter_mut().zip(src) {
            dst.write(byte);
        }
    }
}

/// Owned, self-contained ECS event projected from [`EngineEventQueue`] for Rust scripts
/// (`Events::read::<EngineEvent>(cx)`).
#[cfg(feature = "ecs")]
#[derive(Clone, Debug, PartialEq)]
pub struct EngineEvent {
    pub record: FfiEngineEvent,
    pub payload: Vec<u8>,
}

#[cfg(feature = "ecs")]
impl acacia_ecs::Event for EngineEvent {}

#[cfg(feature = "ecs")]
impl EngineEvent {
    /// Event identifier within its 256-ID domain block.
    pub const fn id(&self) -> EventId {
        EventId(self.record.event_id)
    }

    /// Event lifecycle phase.
    pub const fn phase(&self) -> Option<EventPhase> {
        EventPhase::from_u8(self.record.phase)
    }

    /// Canonical [`ValueShape`] declared by [`ENGINE_EVENT_TABLE`].
    pub const fn value_shape(&self) -> Option<ValueShape> {
        crate::wire::value_shape_from_u8(self.record.value_shape)
    }

    /// Source entity if associated with a world node.
    pub fn source_entity(&self) -> Entity {
        u64_to_entity(self.record.source_entity)
    }

    /// Target entity if associated with a world node.
    pub fn target_entity(&self) -> Entity {
        u64_to_entity(self.record.target_entity)
    }

    /// Payload bytes slice owned by this event.
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }
}

/// Helper alias for reading owned [`EngineEvent`] streams.
#[cfg(feature = "ecs")]
pub type EngineEventIter<'a> = core::slice::Iter<'a, EngineEvent>;

#[cfg(feature = "ecs")]
impl EngineEventQueue {
    /// Borrows `EngineEventQueue` mutably from `world`, inserting a default queue
    /// if absent.
    pub fn ensure_mut(world: &mut acacia_ecs::World) -> acacia_ecs::MutRef<'_, Self> {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        world.resource_mut::<Self>()
    }

    /// Pushes an event without variable arena bytes into `world`'s [`EngineEventQueue`],
    /// lazily initializing the queue resource if needed.
    pub fn push_world(world: &mut acacia_ecs::World, draft: EventDraft) -> Option<u64> {
        Self::ensure_mut(world).push(draft)
    }

    /// Pushes an event with variable arena bytes into `world`'s [`EngineEventQueue`],
    /// lazily initializing the queue resource if needed.
    pub fn push_world_with_arena(
        world: &mut acacia_ecs::World,
        draft: EventDraft,
        write_arena: impl FnOnce(&mut ArenaWriter<'_>) -> bool,
    ) -> Option<u64> {
        Self::ensure_mut(world).push_with_arena(draft, write_arena)
    }

    /// Pushes all unseen queue records since the previous sync into ECS `Events<EngineEvent>`
    /// and swaps that single queue so Rust scripts in `Update` observe both prior-frame
    /// `FixedUpdate`/`LateUpdate` events and current-frame `EarlyUpdate` events.
    pub fn sync_ecs_events(world: &mut acacia_ecs::World) {
        if world.events().read_queue::<EngineEvent>().is_none() {
            world.register_event::<EngineEvent>();
        }
        let entries: Vec<EngineEvent> = {
            let Some(mut queue) = world.get_resource_mut::<EngineEventQueue>() else {
                return;
            };
            if queue.ecs_synced_frame == Some(queue.frame) {
                return;
            }
            queue.ecs_synced_frame = Some(queue.frame);
            let from = queue.ecs_cursor;
            let collected: Vec<EngineEvent> = queue
                .iter_from(EventBlock::ALL_MASK, from)
                .map(|entry| {
                    let mut record = *entry.record;
                    record.payload_offset = 0;
                    EngineEvent {
                        record,
                        payload: entry.payload.to_vec(),
                    }
                })
                .collect();
            queue.ecs_cursor = queue.next_cursor();
            collected
        };
        let mut queue = world.events().send_queue::<EngineEvent>();
        for event in entries {
            queue.send(event);
        }
        queue.swap();
    }
}
