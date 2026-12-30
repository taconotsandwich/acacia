# acacia-console

The developer console model: log entries and their ring-buffer store, the
channel that collects them from any thread, the command and console
variable registry, and an optional `tracing` layer that feeds it.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `LogEntry` (with optional origin `frame_number`), `LogLevel` and
  `LogSource` (Rust, C# or engine), with serde forms that the editor reads.
- Owns `LogStore`, a bounded store with per-level `LevelCounts` and
  optional collapse counts of repeated messages.
- Owns `LogCollector`, an unbounded multi-producer channel of
  `LogCollectorSender` and `LogCollectorReceiver` (`drain_collected` and
  `CollectedLogEntry` carry thread-local `SuppressedLogScope` marks); the
  receiver can hold a `std::task::Waker` that a sent entry wakes.
- Owns `CommandRegistry`: commands with or without `World` access, typed
  `ConsoleVar`s with optional world getters and setters, `set` and `get`,
  completion and listing; `parse_command` tokenizes input with quoted
  strings.
- Owns `register_builtin_commands`: help, clear, echo, stats, find,
  inspect, spawn, destroy, exec, quit and the `time.scale`,
  `render.wireframe` and `physics.debug` variables.
- With `tracing-layer`: `ConsoleTracingLayer`, `ConsoleLogSubscriptions`
  and `ConsoleLogSubscription`.
- Draws no UI; the editor and the runtime host the console.

## Layout

| Module | Responsibility |
|---|---|
| `entry` | `LogEntry`, `LogLevel`, `LogSource` |
| `store` | `LogStore`, `LevelCounts` |
| `collector` | `LogCollector`, `CollectedLogEntry`, `SuppressedLogScope`, and its two halves |
| `command` | `CommandRegistry`, `CommandHandler`, `CommandResult`, `ConsoleVar`, `ConsoleVarType`, `RegisteredCommand` |
| `parser` | `parse_command` |
| `builtin` | `register_builtin_commands` |
| `tracing_layer` (`tracing-layer`) | `ConsoleTracingLayer`; subscriptions in `src/tracing_layer/subscriptions.rs` |

## Key types

- `LogStore`: `push` assigns the next increasing id and evicts the oldest
  entry at capacity; `entries_since` and `get` read by id.
- `CommandRegistry`: `execute` or `execute_with_world`; a world command
  run without a world returns an error.
- `ConsoleTracingLayer`: sends to one collector (`new`) or to every live
  subscription (`subscribed`).

## Flow

Producers send `LogEntry`s through a `LogCollectorSender`; the tracing
layer is one of them. `ConsolePlugin` in `acacia-app` drains the receiver
into a `LogStore` resource in `EarlyUpdate`. With its `application`
feature, `acacia-runtime` installs the layer in subscription mode on the
global `tracing` subscriber, and each application subscribes its own
sender, so several applications in one process share that subscriber.
An owner that sleeps instead of draining each frame gives the receiver a
waker with `set_waker`.

## Invariants and decisions

1. Entry ids increase and are never reused, so `get` finds an entry by
   offset from the oldest retained id; level counts follow evictions.
2. A panicking command handler is caught and becomes an error result.
3. `set` parses the value as the variable's declared type and refuses
   anything else.
4. The tracing layer keeps every error and every warning except Vulkan
   loader chatter, keeps info and debug only from first-party targets,
   and drops trace. Errors carry a backtrace when one is captured. An
   entry's text is the event's message, then its other fields as
   `name=value`, as the `tracing_subscriber` formatter writes them, less
   the `log.` fields of a bridged `log` record.
5. Dropping a `ConsoleLogSubscription` removes its sender under the lock,
   so no delivery reaches it afterwards and its channel closes.
6. No `unsafe` code (`forbid(unsafe_code)`).
7. The receiver's waker is woken once for the entries that wait, and
   again only after a drain: for entries that drain left behind or that
   were sent since. Both halves share one told flag, and every write of
   it is a swap. A swap reads the write before it, so a drain that clears
   the flag comes after the send whose telling it clears and takes that
   entry: no entry waits untold. A send takes the waker's lock only when
   it is the first since a drain, and wakes after unlocking.

## Dependencies

- Workspace: `acacia-core`, `acacia-ecs`. External: `compact_str`,
  `crossbeam-channel`, `serde`; `tracing` and `tracing-subscriber` with
  `tracing-layer`.
- Dependents: `acacia-app` and `acacia-node` behind their `console`
  features, `acacia-runtime` behind `application`,
  `acacia-scripting-ffi` for C# logging, and the editor crates.

## Features

- `tracing-layer`: the `tracing_layer` module. `acacia-runtime`,
  `acacia-editor-host`, `acacia-editor-app` and `acacia-rendering-editor`
  turn it on.

## Testing

- `src/tests/`: one directory per module (`builtin`, `collector`,
  `command`, `parser`, `store`, `tracing_layer` and its
  `subscriptions`).
- `breadth.acacia-console` runs the default features, so the
  `tracing_layer` tests do not run in that step.

## Entry points

- `LogCollector::channel`, `LogStore::new`, `CommandRegistry::new` and
  `register_builtin_commands`.
- `ConsoleTracingLayer::new` and `ConsoleTracingLayer::subscribed`.
