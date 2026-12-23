# acacia-events

The engine event table and the one queue that carries script-visible
events from every domain: a closed table of `(EventId, EventPhase)` rows,
a per-world queue that coalesces continuous updates, and the C ABI
records that scripts drain.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `ENGINE_EVENT_TABLE`, the closed list of legal `(EventId,
  EventPhase)` pairs with their `ValueShape` and `EventPayloadKind`, and
  the 256-id domain blocks of `EventBlock` (core, input, both physics
  dimensions, tween, UI, animation, audio, particles, video and network).
- Owns `EngineEventQueue`: a sliding window of `RETAINED_EVENT_FRAMES`
  frames, each with fixed records and a payload arena capped at
  `MAX_FRAME_ARENA_BYTES`.
- Owns the C ABI records `FfiEngineEvent` and `FfiEngineEventBatchInfo`,
  the drain flags and status bits, and the arena codecs (`ArenaWriter`,
  `ArenaReader`, `encode_value`, `decode_value`).
- With `ecs`: the queue is an ECS resource and projects its records into
  `Events<EngineEvent>` for Rust scripts; `EventListeners` stores
  entity-keyed listener slots with despawn cleanup and dispatches along
  `Parent` chains via `propagate`.
- Holds no domain logic: domains build `EventDraft`s, and the queue never
  interprets payloads. The `extern "C"` drain lives in
  `acacia-scripting-core`.

## Layout

| Module | Responsibility |
|---|---|
| `ids` | `EventId` and its named ids, `EventPhase`, `EventBlock` bases and masks |
| `table` | `ENGINE_EVENT_TABLE`, `EventTableRow`, `EventPayloadKind`, `lookup_event_row`, `domain_block_name` |
| `propagation` | `DispatchPhase`, `PropagationOutcome`, `ListenerOptions`, `ListenerId`, `ListenerSlot`, `ListenerSlots`, `propagate`; under `ecs`: `ancestor_chain`, `EventListeners`, `EntityEventContext`, `EntityEventCallback`, `install_entity_listener_cleanup`, `dispatch_on_parent_chain` |
| `queue` | `EngineEventQueue`, `EventDraft`, `EventDrainQuery`, `EngineEventEntry`; the ECS bridge and `EngineEvent` |
| `wire` | `FfiEngineEvent`, `FfiEngineEventBatchInfo`, `DRAIN_FLAG_*` and `BATCH_STATUS_*`, the arena writer and reader |

## Key types

- `EventId`: a `u16` whose high byte is the domain block; named ids such
  as `APP_QUIT` and `INPUT_ACTION` are constants.
- `EventPhase`: `Start`, `Update`, `End`, `Cancel`. Only `Update` is
  continuous.
- `EventDraft`: the caller's fields for one event (entities, ids, scalar
  slots, optional `ValueShape` override).
- `EngineEventQueue`: `push` and `push_with_arena` write, `read_batch`
  and `read_batch_uninit` drain into caller buffers, `iter_from` reads in
  place; sequences are global and increase.

## Flow

1. `acacia-app` inserts the queue and calls `begin_frame` before each
   updating frame, which opens a frame and retires the oldest past the
   window, reusing its buffers.
2. A domain pushes an `EventDraft`. The queue looks up its row, writes
   any payload through an `ArenaWriter`, and assigns a sequence.
3. C# drains through `acacia_events_drain` in `acacia-scripting-core`,
   which calls `read_batch_uninit` with a domain mask, an entity filter
   and either the queue's per-domain cursors (`DRAIN_FLAG_ADVANCE_CURSOR`)
   or the caller's cursor; payload offsets are rewritten to index the
   caller's arena.
4. `acacia-scripting-ffi` calls `sync_ecs_events` once per frame, which
   copies the records added since its last call into `Events<EngineEvent>`
   and swaps it, so Rust scripts in `Update` see the previous frame's
   later events and this frame's earlier ones.

## Invariants and decisions

1. A push whose `(id, phase)` has no row in `ENGINE_EVENT_TABLE` is
   refused (`None`); so is one whose payload does not fit, and its
   partial bytes roll back.
2. `Update` pushes coalesce per event id, source, target and subject
   within the unread tail of the open frame: the latest payload wins and
   keeps its sequence. `Start`, `End` and `Cancel` keep exact order and
   end any coalescing for their key. Once at least half of a half-full
   arena holds payloads that merges replaced, the next push compacts it,
   so merging updates never crowd out other events.
3. A caller cursor beyond the head or older than the window is reported
   in `status_flags` (`BATCH_STATUS_INVALID_CURSOR`,
   `BATCH_STATUS_CURSOR_OVERRUN`); a full buffer stops the batch with
   `BATCH_STATUS_INSUFFICIENT_BUFFER` without skipping events. Draining
   one domain never moves another domain's cursor.
4. The UI block repeats `UI_EVENT_TABLE` of `acacia-ui-api` at `0x0500`
   plus the UI id; that crate depends on this one, so the table is
   projected into the UI API. The block includes discrete input and
   wheel records and continuous dragover updates. A reserved id has
   no row.
5. `FfiEngineEvent` and `FfiEngineEventBatchInfo` are `#[repr(C)]`; their
   managed twins in `dotnet/Acacia/Engine/FfiTypes.g.cs` are generated
   from `crates/acacia-bindgen/api/events.toml`, so a field changes in
   both places.
6. `propagate` walks capture (outermost ancestor to parent), target
   (capture then bubble) and bubble (parent to outermost ancestor) for any
   caller; `install_entity_listener_cleanup` registers a despawn observer
   so despawning an entity drops its `EventListeners` slots.

## Dependencies

- Workspace: `acacia-core`, `acacia-value`; `acacia-ecs` with `ecs`.
  External: `glam`, `hashbrown`, `serde`, `uuid`.
- `acacia-ui-api` depends on it, and `dependency_contract` limits that
  crate's first-party closure to `acacia-api-desc`, `acacia-binary`,
  `acacia-core`, `acacia-curve`, `acacia-derive`, `acacia-ecs`, this
  crate, `acacia-profiler`, `acacia-reflect` and `acacia-value`.
- Dependents: `acacia-app`, `acacia-boot`, `acacia-runtime`, the
  scripting crates, and the input, physics, tween, UI, animation, audio,
  particle, video and network crates with their `-ffi` crates.

## Features

- `std` (default): `std` in the dependencies.
- `ecs`: `acacia-ecs`, the `Resource` impls, `EngineEvent`,
  `sync_ecs_events`, `push_world` helpers, `Parent`-chain ancestor
  collection, `EventListeners`, despawn cleanup and
  `dispatch_on_parent_chain`. `acacia-app`, `acacia-runtime`,
  `acacia-scripting-core` and the domain crates turn it on;
  `acacia-ui-api` does not.

## Testing

- `src/tests/mod.rs`: table blocks and uniqueness, the UI block ids,
  coalescing and discrete order, domain-filtered drains, cursor overrun,
  buffer truncation, the value codec, and all ten blocks through one
  queue.
- `src/tests/ids.rs`: an id's block and offset. `src/tests/propagation.rs`:
  DOM capture/target/bubble propagation, stop/immediate-stop, cancelable
  and passive flags, listener slots, `Parent`-chain dispatch and despawn
  cleanup. `src/tests/queue.rs`: the frame counter, payload offsets in a
  drained batch, an update after its key was drained, retained and unread
  counts and `map_open_domain`. `src/tests/wire.rs`: the drain flag and
  status bit values the managed `EngineEventDispatcher` shares.
- `breadth.acacia-events`.

## Entry points

- `EngineEventQueue::push` and `push_with_arena` (or `push_world` under
  `ecs`) for domains; `read_batch_uninit` for the C ABI drain;
  `sync_ecs_events` for the Rust scripting schedule.
