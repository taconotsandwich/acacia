# acacia-behavior

The behavior runtime: compiled behavior graphs of nested state machines
and behavior trees, and the VM that runs one graph per brain by
suspending on every leaf so managed code can answer it.

Package: `acacia-behavior`. Zone: runtime.

## Responsibilities

- Owns the compiled `BehaviorGraph` and its binary format, the `BehaviorVm`
  that executes it, the per-entity `BehaviorRuntimeSet` component, and the
  editor-side schema and compiler for the Behavior Graph domain.
- Runs no leaf itself and schedules no system: conditions, tasks and
  actions are answered by whoever drives the VM. The managed
  `BehaviorRunner` and `AgentBrain` drive it through the C ABI of
  `acacia-behavior-ffi`; the crate holds no unsafe code.

## Layout

| Module | Responsibility |
|---|---|
| `model` | The shared `#[repr(u8)]` enums: `LayerStatus`, `BehaviorClock`, `PausePolicy`, `ExitCause`, `RootCompletion`, `BtNodeKind`, `LeafKind`, policies |
| `graph` | `BehaviorGraph` and its regions; `src/graph/binary.rs` reads `ACBG` bytes, `src/graph/compile.rs` validates names, references and cycles; `GraphSource` maps runtime ids to authored UUIDs |
| `graph::authoring` | `BehaviorGraphSchema`, `BehaviorTaskCatalog` (read from `behavior_task_manifest.json`), `BehaviorGraphCompiler` (`lower`, then `encode`), `authored_revision`, `BEHAVIOR_GRAPH_ASSET_TYPE`; `src/graph/authoring/schema/claims.rs` checks what parallel tasks claim |
| `fsm`, `bt` | `FsmRuntime` and `BtRegionRuntime`: one region each, as step machines that issue requests and resume on responses |
| `vm` | `BehaviorVm`: the `RuntimeArena` of region runtimes, the `drive` loop, clock, feedback queue, lifecycle, history, `inspect` and `capture_snapshot` |
| `snapshot` | `BehaviorSnapshot`, `BtNodeStatus`, `ActiveDelayTimer`, `StateChange` |
| `ecs` | `BehaviorRuntimeSet` of generational slots, `BehaviorInstance`, `BehaviorOwner`, `BehaviorPlugin` |
| `inspection` | `BehaviorInspectionProvider`, `BehaviorRecord`, `BehaviorCommand` and their payload names |
| `engine`, `src/script.rs` | Cross-crate `BehaviorGraph` runtime decode/inspection helpers (`behavior_graph_*`); explicit opt-in script API re-exports |

## Key types

- `BehaviorGraph`: an immutable compiled graph. A root region plus
  regions that are either an FSM or a behavior tree; state bodies and
  `Run` nodes nest regions. `required_leaves` lists every leaf it calls,
  by name and kind. The VM shares it through an `Arc`.
- `BehaviorVm`: one execution of a graph. Each `begin_*` call returns a
  `VmYield`; the caller answers a `VmYield::Leaf` with `submit` and an
  event with `continue_event` until `VmYield::Complete`.
- `ExecutionId`: one activation of a task or FSM state, carried by
  `LeafRequest`, `TaskExit` and `VmStateChange`.
- `BehaviorRuntimeSet`: the brains on one entity, addressed by
  `BehaviorInstanceId`; each `BehaviorInstance` belongs to a
  `BehaviorOwner` (entity, script type, attachment identity).

## Flow

1. Bytes become a graph through `engine::behavior_graph_from_runtime_bytes`; the
   host wraps it in `BehaviorVm::new` and assigns a clock with
   `configure_clock` (manual, frame or fixed, with an interval and phase).
2. `begin_tick` advances a manual clock; `begin_step` advances an
   automatic one with that clock's step counter. Time accumulates until a
   step is due; while paused it accumulates only under
   `PausePolicy::CatchUp`.
3. An evaluation first delivers the outcomes queued by `post_feedback`,
   one `VmYield::Feedback` each, then ticks the root region. `drive` loops
   over region requests; entering a nested region pushes a continuation
   and its completion resumes the parent.
4. A condition, task, action, state change or task exit suspends the VM
   with a yield. The host answers and the loop goes on.
5. `begin_stop`, `begin_reset`, `begin_swap`, a finishing root and
   `release_owner` tear regions down child first, yielding a
   `VmYield::TaskExited` for each task still running.

## Invariants and decisions

1. One operation at a time. Every `begin_*`, `configure_clock`, `pause`
   and `resume` refuses with `VmError::Busy` while an operation is
   suspended. `post_feedback` never runs the graph, so it is safe then.
2. Only the clock's owner advances an execution. `begin_tick` works only
   on `BehaviorClock::Manual`; `begin_step` only from the configured
   automatic clock and at most once per step value
   (`VmError::AlreadyStepped`). Refusals count in `rejected_ticks`.
3. A VM never reuses an `ExecutionId`: re-entering a node, resetting and
   replacing the graph all issue fresh ones. Feedback for an ended
   activation is refused (`FeedbackRejected::Stale`) or dropped at
   delivery (`dropped_feedback`), and the queue holds at most
   `FEEDBACK_CAPACITY` outcomes.
4. Feedback posted during an evaluation waits for the next one, so
   delivery cannot chase its own outcomes.
5. Teardown is never left half done. `cancel_operation` finishes a
   suspended teardown without managed code; `release_owner` skips exit
   actions because the owner is gone and returns the `TaskExit` of every
   active task.
6. `BehaviorInstanceId` is generational, so a stale id cannot reach a
   reused slot. `BehaviorRuntimeSet` is declared `clone = skip`, so a
   clone never shares a brain.
7. The binary format is strict: `ACBG` magic, `BEHAVIOR_GRAPH_VERSION`,
   no trailing bytes, depth limits, no reference cycles. `BehaviorGraphCompiler`
   reads its own output back through `BehaviorGraph::from_runtime_bytes`
   and fails the compile if the runtime would refuse it.
8. `GraphSource::revision` identifies what was compiled, not the layout,
   so moving a node keeps it. `authored_revision` computes it for an open
   document; a `BehaviorCommand` for another revision is refused, and a
   graph replacement forgets every `force_condition` answer, since leaf
   indices belong to one graph.

## Dependencies

- `acacia-core`, `acacia-ecs` and `acacia-app` for the component and the
  plugin; the VM keeps its history in an `acacia-core` `RingBuffer`.
  `graph-authoring` adds `acacia-graph`, `acacia-binary`,
  `base64`, `serde` and `serde_json`; `inspection` adds
  `acacia-inspection`, `acacia-binary` typed payloads and `uuid`.
- Dependents: `acacia-behavior-ffi`, `acacia-behavior-editor`,
  `acacia-graph-import`, `acacia-graph-editor`, `acacia-runtime` and
  `acacia` (which re-exports it as `behavior`).

## Features

- `graph-authoring`: the `authoring` module (schema, task catalog,
  compiler); a tooling feature, so `edge-feature-purity` keeps it out of
  game builds. Turned on by `acacia-graph-import` and
  `acacia-graph-editor`.
- `inspection`: the `inspection` module and its provider, which
  `BehaviorPlugin` registers. Turned on by the `editor-host` feature of
  `acacia-runtime`, by `acacia-behavior-editor` and `acacia-graph-editor`.

## Testing

- `src/tests/` mirrors the modules, each mounted with `#[path]`;
  `src/tests/fsm/harness.rs` drives an `FsmRuntime` alone and
  `src/tests/graph/authoring` writes task manifests to a `tempfile`
  directory using `BEHAVIOR_TASK_MANIFEST_SCHEMA`.
- Steps: `breadth.acacia-behavior`, `breadth.acacia-behavior.graph`
  (`graph-authoring`). The `behavior.lifecycle.*`,
  `behavior.scheduling.ownership`, `behavior.scheduling.feedback-order`,
  `behavior.scheduling.duplicate-advance`, `behavior.identity.reentry`,
  `behavior.identity.stale-completion` and
  `behavior.identity.invalidated-handle` steps in
  `.config/just/verify/behavior.just` run tests in `vm::tests` and
  `ecs::tests` by exact name.
- Steps that exercise it from other crates:
  `behavior.scheduling.script-lifecycle` and `behavior.native-managed.*`
  (`acacia-script-cs`, `acacia-behavior-ffi`) and
  `behavior.identity.inspection-revision` (`acacia-graph-editor`).

## Entry points

- `BehaviorPlugin`, added by `acacia-runtime` in
  `crates/acacia-runtime/src/plugins/base/domain.rs`.
- `engine::behavior_graph_from_runtime_bytes` and `BehaviorVm`, for the C ABI.
- `authoring::BehaviorGraphCompiler`, registered by `acacia-graph-import`;
  `authoring::BehaviorGraphSchema` and `authored_revision`, used by
  `acacia-graph-editor`.
- `inspection::behavior_inspection_provider` (`acacia.behavior` domain).
- `script`: opt-in script surface re-exporting the compiled
  `BehaviorGraph` and the status, clock and policy enums. It holds no way
  to build or inspect a graph's nodes: graphs come from the editor.
