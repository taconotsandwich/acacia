# acacia-behavior

The behavior runtime: compiled behavior graphs of nested state machines
and behavior trees, and the VM that runs one graph per brain by
suspending on every leaf so script code can answer it.

Package: `acacia-behavior`. Zone: runtime.

## Responsibilities

- Owns the compiled `BehaviorGraph` and its binary format, the
  `BehaviorVm`, the `BehaviorRuntimeSet` component, the Behavior Graph
  schema and compiler, and the Rust script `AgentBrain`.
- Runs no leaf itself and schedules no system: whoever drives the VM
  answers its leaves. The managed `AgentBrain` drives it through the C
  ABI of `acacia-behavior-ffi`, the Rust `AgentBrain` directly from its
  owner script's callbacks. The crate holds no unsafe code.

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
| `brain` | `AgentBrain` for Rust scripts: `LeafTable` and `LeafProvider`, `BehaviorTask` and `BehaviorTaskContext`, `BehaviorTaskType` and `BehaviorTaskRegistry`, the event args, `BehaviorContractError`, and the graph asset read through `ScriptCtx::load_data` |
| `typed_task`, `blackboard` | What a typed task binds and runs through in any host: `TaskConfig` (the configuration wire format), `BehaviorTaskField`, `BehaviorTaskConfigReader`, the identifier rule, binding problems and `TaskActivations`; `Blackboard` and `BlackboardKey` |
| `engine`, `src/script.rs` | Cross-crate `BehaviorGraph` runtime decode/inspection helpers (`behavior_graph_*`); explicit opt-in script API re-exports |

## Key types

- `BehaviorGraph`: an immutable compiled graph of FSM and behavior tree
  regions; state bodies and `Run` nodes nest regions. `required_leaves`
  lists every leaf it calls. The VM shares it through an `Arc`.
- `BehaviorVm`: one execution of a graph. Each `begin_*` call returns a
  `VmYield`; the caller answers a `VmYield::Leaf` with `submit` and an
  event with `continue_event` until `VmYield::Complete`.
- `ExecutionId`: one activation of a task or FSM state, carried by
  `LeafRequest`, `TaskExit` and `VmStateChange`.
- `BehaviorRuntimeSet`: the brains on one entity, addressed by
  `BehaviorInstanceId`; each `BehaviorInstance` belongs to a
  `BehaviorOwner` (entity, script type, attachment identity).
- `AgentBrain<L>`: a `#[script]` type's field, owning one `BehaviorVm`;
  the script forwards its lifecycle callbacks to it. `L: LeafProvider`
  binds the leaves as fns over the brain and registers task types.

## Flow

1. Bytes become a graph through `engine::behavior_graph_from_runtime_bytes`
   or `AgentBrain::set_graph`; the host wraps it in `BehaviorVm::new` and
   assigns a clock with `configure_clock` (manual, frame or fixed).
2. `begin_tick` advances a manual clock; `begin_step` an automatic one
   by its step counter. Time accumulates until a step is due; while
   paused, only under `PausePolicy::CatchUp`.
3. An evaluation delivers the outcomes queued by `post_feedback`, one
   `VmYield::Feedback` each, then ticks the root region. `drive` loops
   over region requests; a nested region pushes a continuation and its
   completion resumes the parent. Every leaf, state change and task exit
   suspends the VM with a yield the host answers.
4. `begin_stop`, `begin_reset`, `begin_swap`, a finishing root and
   `release_owner` tear regions down child first, yielding a
   `VmYield::TaskExited` for each task still running.

## Invariants and decisions

1. One operation at a time: every `begin_*`, `configure_clock`, `pause`
   and `resume` refuses with `VmError::Busy` while one is suspended.
   `post_feedback` never runs the graph, so it is safe then.
2. Only the clock's owner advances an execution. `begin_tick` works only
   on `BehaviorClock::Manual`; `begin_step` only from the configured
   automatic clock and at most once per step value
   (`VmError::AlreadyStepped`). Refusals count in `rejected_ticks`.
3. A VM never reuses an `ExecutionId`. Feedback for an ended activation
   is refused (`FeedbackRejected::Stale`) or dropped at delivery
   (`dropped_feedback`); the queue holds `FEEDBACK_CAPACITY` outcomes.
4. Feedback posted during an evaluation waits for the next one, so
   delivery cannot chase its own outcomes.
5. Teardown is never left half done. `cancel_operation` finishes a
   suspended teardown without the host; `release_owner` skips exit
   actions, as the owner is gone, and returns every active `TaskExit`.
6. `BehaviorInstanceId` is generational, so a stale id cannot reach a
   reused slot; `BehaviorRuntimeSet` is `clone = skip`.
7. The binary format is strict: `ACBG` magic, `BEHAVIOR_GRAPH_VERSION`,
   no trailing bytes, depth limits, no cycles. `BehaviorGraphCompiler`
   reads its output back through `BehaviorGraph::from_runtime_bytes`.
8. `GraphSource::revision` identifies what was compiled, not the layout.
   `authored_revision` computes it for an open document; a
   `BehaviorCommand` for another revision is refused, and a replacement
   forgets every `force_condition` answer, as leaf indices are per graph.
9. Before a graph runs, a Rust brain checks each typed task's values
   against its declared fields and binds every leaf, or names every
   problem in a `BehaviorContractError`. Its registry is per bind.
10. A panic in a Rust leaf, task or handler cancels the suspended VM
    operation before it unwinds to the script host. A Rust brain lives
    in its script, not `BehaviorRuntimeSet`, so `inspection` omits it.

## Dependencies

- `acacia-core`, `acacia-ecs` and `acacia-app`; the VM keeps its history
  in an `acacia-core` `RingBuffer`. `graph-authoring` adds `acacia-graph`,
  `acacia-binary`, `base64`, `serde`, `serde_json`; `inspection` adds
  `acacia-inspection`, `acacia-binary` and `uuid`; `native-scripts` adds
  `acacia-script-host`, `acacia-tree`, `acacia-binary`, `base64`, `uuid`.
- Dependents: `acacia-behavior-ffi`, `-editor`, `acacia-graph-import`,
  `acacia-graph-editor`, `acacia-runtime`, `acacia` (as `behavior`).

## Features

- `graph-authoring`: the `authoring` module (schema, task catalog,
  compiler); a tooling feature `edge-feature-purity` keeps out of game
  builds. Turned on by `acacia-graph-import` and `acacia-graph-editor`.
- `inspection`: the `inspection` module and its provider, which
  `BehaviorPlugin` registers. Turned on by the `editor-host` feature of
  `acacia-runtime`, by `acacia-behavior-editor` and `acacia-graph-editor`.
- `native-scripts`: the `brain`, `typed_task` and `blackboard` modules and
  their `script` re-exports; the `acacia` facade's `script` turns it on.

## Testing

- `src/tests/` mirrors the modules, each mounted with `#[path]`;
  `src/tests/fsm/harness.rs` drives an `FsmRuntime` alone and
  `src/tests/graph/authoring` writes task manifests to a `tempfile`
  directory using `BEHAVIOR_TASK_MANIFEST_SCHEMA`. `src/tests/brain`
  (`graph-authoring,native-scripts`) runs a `#[script]` in a
  `ScriptHarness` on graphs from that `Author`, served by `AssetServer`.
- Steps: `breadth.acacia-behavior`, `breadth.acacia-behavior.graph`
  (`graph-authoring`). `behavior.lifecycle.*`, `behavior.scheduling.`
  `ownership`, `feedback-order` and `duplicate-advance`, and
  `behavior.identity.` `reentry`, `stale-completion` and
  `invalidated-handle` in `.config/just/verify/behavior.just` run tests
  in `vm::tests` and `ecs::tests` by exact name.
- From other crates: `behavior.scheduling.script-lifecycle` and
  `behavior.native-managed.*` (`acacia-script-cs`, `acacia-behavior-ffi`),
  `behavior.identity.inspection-revision` (`acacia-graph-editor`).

## Entry points

- `BehaviorPlugin`, added in `crates/acacia-runtime/src/plugins/base/domain.rs`.
- `engine::behavior_graph_from_runtime_bytes` and `BehaviorVm`, for the C ABI.
- `authoring::BehaviorGraphCompiler` (`acacia-graph-import`);
  `BehaviorGraphSchema` and `authored_revision` (`acacia-graph-editor`).
- `inspection::behavior_inspection_provider` (`acacia.behavior` domain).
- `script`: the opt-in script surface: `BehaviorGraph`, the status, clock
  and policy enums and, with `native-scripts`, the `brain` items. It
  cannot build or inspect a graph's nodes: graphs come from the editor.
