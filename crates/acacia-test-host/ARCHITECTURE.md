# acacia-test-host

The in-process side of project tests: runs one Rust or C# test case
against a world, applies its commands, keeps its evidence, and serves the
worker protocol over stdio, TCP or a browser bridge. Packaged test
players, the play child and the editor runtime embed it.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Owns `TestSession`, which enforces a case's frame and time budgets,
  applies its `TestCommand`s, runs frame measurement windows and hard
  budget checks, collects logs, observations, measurements, snapshots
  and captures, and turns it all into a `TestResult`.
- Owns `Host`, the trait every place a test runs implements: step, clock,
  capture a frame, run a UI action, queue input, dispatch to the managed
  test dispatcher, shut down.
- Owns the worker loop (`worker::serve`) and the packaged-player worker
  that answers discovery and session requests for a built project.
- Holds no runner logic: building images and spawning workers are
  `acacia-test-runner`'s.

## Layout

| Module | Responsibility |
|---|---|
| `session` | `TestSession`, `MeasurementProbes`, `shutdown` |
| `worker` | `serve`, `serve_stdio` and `WorkerServeError`: one JSON request line in, one response line out, 16 MiB per request |
| `managed` | C# tests through `Host::dispatch_managed`: `discover`, `parse_discovery`, `start`, `poll`, `deliver_instances`, `cancel`, `ManagedTestError` |
| `evidence` | `Evidence`, `EvidenceError` and its `EvidenceStore`s (`FileEvidenceStore`, `MemoryEvidenceStore`), log capture, snapshot baselines, image captures, `RemoteEvidence` for browser and device workers |
| `runtime_host` | `ApplicationHost`, a `Host` over an `App` on a `ControlledClock`; `run_native` for App tests; fixture loading |
| `player` | `run_packaged_player` (stdio), `run_packaged_player_tcp` (devices) and `PackagedPlayerError` |
| `web` | `WebTestWorker`, the wasm-bindgen worker of a Web test player |
| `input`, `ui`, `rendering`, `windows` | Input injection (`TestInputError`), UI target resolution, offscreen capture, test windows |

## Key types

- `TestSession`: one running case. `advance` steps the host once and
  fails the case on `Timeout` past `max_frames`, or past `timeout_milliseconds`
  counted from its first frame, so loading takes none of it; `finish`
  cancels a running case, captures, shuts the host down and validates
  evidence. `advance_instances` first gives the case what the runner
  says of the games it started, and moves its start by the time the
  runner held it.
- `Evidence`: an artifact root and its store. Captured images and
  snapshots compare against baselines in the project, or replace them
  when the request sets `update_baselines`.
- `RemoteEvidence`: an in-memory store under virtual `/project` and
  `/artifacts`; the desktop runner copies baselines in and evidence out
  through `EvidenceRequest` chunks.

## Flow

A packaged player built with `project-tests` calls `run_packaged_player`
with the `LaunchValues` of its process, which every session boots with.
`Discover` boots the project, lists native tests with
`acacia_test::native::discover` and, in a build with `managed`, managed
tests through the dispatcher, and returns both. `Start` starts the C# log
collector, boots a fresh app for the case's fixture with the case's clock,
appends the native driver script for a Rust case or starts the C# case,
and opens a `TestSession`; each `Advance` or `AdvanceInstances` returns a `TestProgress`;
`Finish` returns the `TestResult`. On Android and iOS the same worker
listens on loopback TCP instead of stdio.

## Invariants and decisions

1. Gameplay faults drained from the native fault observer fail the case,
   during the run and at teardown.
2. Evidence transfer is refused while a case runs, and paths in
   `RemoteEvidence` cannot escape its two roots.
3. The TCP transport accepts one connection within 15 seconds and then
   stops listening.
4. Standard output holds responses only: on Unix `serve_stdio` takes both
   streams, and what a test prints goes to standard error. A launch value a
   session publishes stays in its world for the test to read.
5. A worker that loses its client still calls `shutdown_test_worker`, so a
   broken pipe never leaks a running world.
6. `ExpectVisible` and pre-input visibility checks read `acacia-ui-mount`'s
   `UITreeView::is_shown` (ancestor gates, resolved `display: none`,
   collapsed split panes, and `visibility: hidden`). A UI click, press or
   scroll is refused unless a press at its target's centre lands on the
   target, as `acacia-ui-mount`'s `hit_test_window` lands it the way input
   does, so the test host keeps no visibility or hit-test rule of its own.
7. A command of `TestCommand::is_for_runner` is not applied here: it
   leaves once in `TestProgress::commands`, and a finished case drops
   those it still held, because the runner ends its games.

## Dependencies

- `acacia-test` (protocol), `acacia-app`, `acacia-ecs`,
  `acacia-script-host`, `acacia-core`, `acacia-binary`, `acacia-console`,
  `thiserror`; on Unix `acacia-process-supervisor` (`take_stdin`,
  `take_stdout`);
  optionally `acacia-runtime` (with `project-tests`), `acacia-script-cs`
  (its log collector), `acacia-gpu`, `acacia-render`, `acacia-window`,
  `acacia-input`, `acacia-ui-mount`, `acacia-ui-api`, `wasm-bindgen`.
- Dependents: `acacia-editor-runtime` (implements `Host` for a play
  session), `acacia-play-child` (`serve_stdio`), `acacia-input-editor`,
  and every project-test player, whose generated host crate
  `acacia-build` gives it `player` or `web` plus the matching
  `managed`, `input`, `rendering`, `ui` and `window` features.

## Features

- `native` (default): Rust tests, through `acacia-test/native`.
- `application`: `ApplicationHost` over `acacia-runtime`; `player` adds
  the packaged-player worker; `managed` adds C# scripting; `web` the
  browser worker.
- `input`, `window`, `rendering`, `ui`: input injection, test windows,
  frame capture and UI routing.

## Testing

- `src/tests/`: session budgets, measurement windows, counting
  allocator and shipped-binary checks, the worker loop, evidence stores
  and baselines, remote transfer, input, UI, managed discovery, native
  runs and the TCP transport.
- Steps: `fast.test-framework-host` (`player,input,ui`) and
  `fast.test-framework-host-docs` (`player,input`). End-to-end runs
  through packaged players are `acacia-test-runner`'s steps.

## Entry points

- `run_packaged_player`, `run_packaged_player_tcp`, `WebTestWorker`: the
  entries of a generated test player (`acacia-build`'s
  `embedded_host`).
- `worker::serve_stdio`, `run_native`, `Host`.
