# acacia-behavior

The behavior runtime: compiled graphs of nested state machines and behavior
trees, the VM that runs one graph per brain by suspending on every leaf for
script code to answer, and the host of the engine's native task leaves.

Package: `acacia-behavior`. Zone: runtime.

## Responsibilities

- Owns the compiled `BehaviorGraph` and its binary format, the `BehaviorVm`,
  the `BehaviorRuntimeSet` component, the native task host, the Behavior Graph
  schema and compiler, and the Rust script `AgentBrain`.
- Schedules no system: whoever drives the VM answers its leaves but native
  ones. The managed `AgentBrain` drives it through the C ABI of
  `acacia-behavior-ffi`, the Rust one through the world's `BehaviorSeam`, from
  its owner script's callbacks. The crate holds no unsafe code.

## Layout

| Module | Responsibility |
|---|---|
| `model` | The shared `#[repr(u8)]` enums: `LayerStatus`, `BehaviorClock`, `PausePolicy`, `ExitCause`, `RootCompletion`, `BtNodeKind`, `LeafKind`, policies |
| `graph` | `BehaviorGraph` and its regions; `src/graph/binary.rs` reads `ACBG` bytes, `src/graph/compile.rs` validates names, references and cycles; `GraphSource` maps runtime ids to authored UUIDs |
| `graph::authoring` | `BehaviorGraphSchema`, `BehaviorTaskCatalog` (read from `behavior_task_manifest.json`; `with_native_tasks` lists `NativeTaskType`s beside it and leaves out, as a problem `check_tasks` reports, a project row under `acacia.`), `BehaviorGraphCompiler` (`lower`, then `encode`), `authored_revision`, `BEHAVIOR_GRAPH_ASSET_TYPE`; `src/graph/authoring/schema/claims.rs` checks what parallel tasks claim |
| `fsm`, `bt` | `FsmRuntime` and `BtRegionRuntime`: one region each, as step machines that issue requests and resume on responses |
| `vm` | `BehaviorVm`: the `RuntimeArena` of region runtimes, the `drive` loop, clock, feedback queue, lifecycle, history, `inspect` and `capture_snapshot` |
| `snapshot` | `BehaviorSnapshot`, `BtNodeStatus`, `ActiveDelayTimer`, `StateChange` |
| `ecs` | `BehaviorRuntimeSet` of generational slots, `BehaviorInstance` (a VM and its native tasks) and the `BehaviorInstanceHandle` that shares and locks one, `BehaviorOwner`, `BehaviorPlugin` |
| `inspection` | `BehaviorInspectionProvider`, `BehaviorRecord`, `BehaviorCommand` and their payload names |
| `brain` | `AgentBrain` for Rust scripts: `BehaviorTask` and `BehaviorTaskContext`, the `LeafTable`, `LeafProvider`, `BehaviorTaskType`, `BehaviorTaskRegistry` and `BehaviorTaskValue` the macros implement and fill, `TaskTarget`, the event args, `BehaviorContractError`, and the graph asset read through `ScriptCtx::load_data`; inside, `binding` pairs each leaf with what answers it, `drive` answers the yields of one operation, and `execution` is the brain's hold on its instance |
| `typed_task`, `blackboard` | What a typed task binds and runs through in any host: `TaskConfig` (the configuration wire format), `BehaviorTaskField`, `BehaviorTaskConfigReader`, the identifier rule, binding problems and `TaskActivations`; `Blackboard` and `BlackboardKey` |
| `engine` | Cross-crate `BehaviorGraph` decode and inspection helpers (`behavior_graph_*`); the native task host: `NativeTask`, `NativeTaskContext`, `NativeTaskType` (an id under `acacia.`, the components its tasks write and, with `graph-authoring`, its catalog listing), the `NativeTaskSet` resource of a world's types and its `NativeTaskBindings`, `TaskWorld` (a task's component, resource and liveness reads, and its writes), and the `NativeTaskRuntime` of each `BehaviorInstance`; the numbers of `ExecutionId`s and the typed task fields and reader for the C ABI; with `native-scripts`, `BehaviorSeam`, the resource of host functions that open, run and end a Rust brain's instance. `src/script.rs` holds the opt-in script re-exports |

## Key types

- `BehaviorGraph`: an immutable compiled graph of FSM and behavior tree
  regions, nested by state bodies and `Run` nodes; `required_leaves` lists
  every leaf it calls. The VM shares it through an `Arc`.
- `BehaviorVm`: one execution of a graph. Each `begin_*` call returns a
  `VmYield`; the caller answers a `VmYield::Leaf` with `submit` and an event
  with `continue_event` until `VmYield::Complete`.
- `BehaviorRuntimeSet`: the brains on one entity, by `BehaviorInstanceId`, each
  of a `BehaviorOwner` (entity, script type, attachment identity).
- `AgentBrain<L>`: a `#[script]` type's field, with a handle to its instance.
  `L` is the type whose `#[behavior_leaves]` impl block names the leaves and
  task types; `leaves` and `leaves_mut` reach it.
- `BlackboardKey<T>`: a typed key over a name known at build time or at run time.

## Flow

1. Bytes become a graph through `engine::behavior_graph_from_runtime_bytes` or
   `AgentBrain::set_graph`; the host wraps it in `BehaviorVm::new` and assigns
   a clock with `configure_clock` (manual, frame or fixed).
2. `begin_tick` advances a manual clock, `begin_step` an automatic one. Time
   accumulates until a step is due; while paused, only under `CatchUp`.
3. An evaluation delivers the outcomes queued by `post_feedback`, one
   `VmYield::Feedback` each, then ticks the root region. `drive` loops over
   region requests; a nested region pushes a continuation and its completion
   resumes the parent. Every leaf, state change and task exit suspends the VM.
4. `begin_stop`, `begin_reset`, `begin_swap`, a finishing root and
   `release_owner` tear regions down child first, yielding a
   `VmYield::TaskExited` for each task still running.
5. A host binds a graph's native nodes with `NativeTaskSet::bind` and passes
   each operation through `BehaviorInstance::drive`, which runs the native
   activations through `TaskWorld`, returns every other yield, and refuses a
   revision whose native nodes were not bound. A Rust brain's instance joins the
   entity's set as the commands of the callback that opened it apply.

## Invariants and decisions

1. One operation at a time: `begin_*`, `configure_clock`, `pause` and `resume`
   refuse with `VmError::Busy` while one is suspended; `post_feedback` does not.
2. Only the clock's owner advances an execution: `begin_tick` only on
   `BehaviorClock::Manual`, `begin_step` only from the configured automatic
   clock, once per step value. Refusals count in `rejected_ticks`.
3. A VM never reuses an `ExecutionId`, which names one activation of a task or
   FSM state. Feedback for an ended activation is refused
   (`FeedbackRejected::Stale`) or dropped at delivery (`dropped_feedback`); the
   queue holds `FEEDBACK_CAPACITY`, and what an evaluation posts waits for the next.
4. Teardown is never left half done. `cancel_operation` finishes a suspended
   teardown without the host; `release_owner` skips exit actions and returns
   every active `TaskExit`. A native activation ends once: on its VM exit, or
   by `end_tasks` or `remove_owner` for what the VM no longer reports. The set
   and a Rust brain share the instance, so either may go first; one no script
   ended ends with its attachment, as `OwnerLost`.
5. `BehaviorInstanceId` is generational, so a stale id cannot reach a reused
   slot; `BehaviorRuntimeSet` is `clone = skip`.
6. The binary format is strict: `ACBG` magic, `BEHAVIOR_GRAPH_VERSION`, no
   trailing bytes, depth limits, no cycles. `BehaviorGraphCompiler` reads its
   output back through `BehaviorGraph::from_runtime_bytes`.
7. `GraphSource::revision` identifies what was compiled, not the layout.
   `authored_revision` computes it for an open document; a `BehaviorCommand`
   for another revision is refused, and a replacement forgets every
   `force_condition` answer, as leaf indices are per graph.
8. Before a graph runs, a Rust brain binds every leaf and checks each typed
   task's values against its fields, and what native tasks write against its
   script's declared access; `NativeTaskSet::bind` checks its nodes. Each names
   every problem.
9. A panic in a Rust leaf, task or handler cancels the suspended VM operation
   before it unwinds to the script host.
10. What the engine keeps of a Rust brain has no vtable, drop glue, closure or
    allocation of the script's image: the host makes, locks and drops every
    instance in `BehaviorSeam`'s functions; `Box<dyn BehaviorTask>`s stay in the
    brain. A game today links its scripts into the host binary; a library built
    with other features finds no seam and is refused graphs with native nodes.
11. No lock is held while a leaf, task or handler of a script in either
    language runs. Native tasks run inside the locked operation:
    `BehaviorInstanceHandle::lock` panics when one reaches for its own brain.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app` and `uuid`. `graph-authoring` adds
  `acacia-graph`, `acacia-binary`, `base64`, `serde` and `serde_json`;
  `inspection` `acacia-inspection` and `acacia-binary`; `native-scripts`
  `acacia-script-host`, `-script-rs-derive`, `-tree`, `-binary` and `base64`.
- Dependents: `acacia-behavior-ffi`, `-editor`, `-animation`, `acacia-runtime`,
  `acacia-graph-import`, `acacia-graph-editor`, `acacia` (as `behavior`).

## Features

- `graph-authoring`: `authoring` module (`acacia-graph-import`, `-editor`).
- `inspection`: `inspection` module (`acacia-runtime/editor-host`, `-editor`,
  `acacia-graph-editor`).
- `native-scripts`: `brain`, `script` re-exports, `BehaviorSeam` (`acacia/script`).

## Testing

- `src/tests/` mirrors the modules (`#[path]`): `fsm/harness.rs` (`FsmRuntime`),
  `engine` (`NativeTask`), `brain` (`graph-authoring,native-scripts`, `#[script]`
  in `ScriptHarness` over `graph/authoring`'s `Author` and `AssetServer`).
- Bench: `benches/behavior_agents.rs` (`behavior-agents`,
  `graph-authoring,native-scripts`) counts up to 1,000 scripted agents
  (`acacia-benchmark-support`, `criterion`).
- Steps: `breadth.acacia-behavior`, `breadth.acacia-behavior.graph`,
  `breadth.acacia-behavior.rust-brain`, `formal.reachability.benchmark-workloads`,
  and `behavior.*` (`.config/just/verify/behavior.just`).

## Entry points

- `BehaviorPlugin`, added in `crates/acacia-runtime/src/plugins/base/domain.rs`.
- `engine::behavior_graph_from_runtime_bytes`, `BehaviorVm`,
  `engine::NativeTaskSet` and `BehaviorInstance::drive`, for the C ABI.
- `authoring::BehaviorGraphCompiler` (`acacia-graph-import`);
  `BehaviorGraphSchema` and `authored_revision` (`acacia-graph-editor`).
- `inspection::behavior_inspection_provider` (`acacia.behavior` domain).
- `script`: `BehaviorGraph`, the status, clock and policy enums, the blackboard
  and, with `native-scripts`, the `brain` items and the two macros. It names
  neither the VM nor a graph's nodes: graphs come from the editor.
- `__private`: what the code of those macros names.
