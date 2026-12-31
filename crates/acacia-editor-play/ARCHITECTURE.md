# acacia-editor-play

The editor's play-mode contract: the `PlayModeBackend` trait every play
session is driven through, the line-framed wire that carries it to an
out-of-process play child, the shared-memory frame ring beside that
wire, and the host-side proxy that spawns, watches and retires the child.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Defines `PlayModeBackend`: enter, step, exit, snapshot, poll, render,
  live node edits, script reloads, import refreshes, input, inspection
  and navmesh bakes, with `PlaySessionState` as the lifecycle the editor
  session owns. Each step and poll result, and each rendered frame,
  carries the imported loads the world failed to decode
  (`PlayFailedLoad`), as a refusal does (`PlayError::Undecodable`), and
  each step and poll result the launch values the game published.
- Starts a game from one value, `PlaySessionStart`: its world, role,
  project root, launch values, whether it has a view and the components it
  does not load, from which `load_policy` makes its `NodeLoadPolicy`.
- Carries each trait call as one `RequestEnvelope` and one
  `ResponseEnvelope` of compact JSON per line (`ipc`), so the wire lives
  here rather than in the child.
- Forwards every call to a child process through `IpcPlayBackend`, and
  picks which child to run for a project through `PlayChild`. The lines a
  child writes to its standard error are logs of the source `stderr`
  (`take_stderr_logs`).
- Moves rendered frames through a `FrameRing` mapped by both processes,
  with pixels in the file or in shared GPU textures (`SharedFrameSlots`)
  when both share an adapter.
- Sends the running world and input state to the editor as diffs
  (`PlayWorldTracker` to `PlayWorldMirror`, `PlayInputTracker` to
  `PlayInputMirror`).
- Ships `backend_contract`, a conformance suite any crate owning a
  backend runs from its own tests.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `PlaySessionState`, `PlayViewport`, `PresentTarget`, `PlayRunMode`, `PlayStepResult`, `PlayProgress`, `PlayLog` (carrying optional `frame` and optional `stack_trace`), `PlayFailedLoad`, `RenderedFrame`, `LiveNodeEdit`, `PlayError` |
| `backend` | `PlayModeBackend` |
| `backend_contract` | Conformance cases over the trait alone; `src/backend_contract/transcript.rs` |
| `ipc` | `Request`, `Response`, the envelopes, `encode` and `decode` |
| `launch` | `PlaySessionStart`, `PlayLaunchValue` |
| `ipc_backend` | `IpcPlayBackend`, `CHILD_PATH_VAR`, `REQUEST_TIMEOUT`; `src/ipc_backend/channel.rs`, `src/ipc_backend/child_stderr.rs` (standard error as logs) and `src/ipc_backend/workloads.rs` (`WorkloadPrepareError`) |
| `play_child` | `PlayChild`, `bake_nav_mesh_in_new_child` |
| `frame_ring`, `frame_descriptor` | `FrameRing`, `FRAME_RING_SLOTS`, `FrameDescriptor` |
| `frame_handles` | `SharedFrameSlots`, handle passing in `src/frame_handles/linux.rs` and `src/frame_handles/macos.rs` |
| `world_diff`, `input`, `input_diff` | World and input values and their diffs; `PlayWorldTracker` compares the whole world (`diff`) or the nodes that may have changed (`diff_changed`), and the comparison decides what is sent |
| `cursor`, `text_input`, `nav_bake` | `PlayCursor`, `PlayTextInput`, `NavBakeParams` and `NavBakeReport` |

## Key types

- `PlayModeBackend`: the synchronous trait an editor session drives.
  A capability a backend lacks, such as input injection or rendering,
  answers with a `PlayError` by default.
- `IpcPlayBackend`: a proxy holding one outstanding call at a time to a
  child process, with request ids counting up.
- `PlayChild`: a backend that starts a fresh child per entry, keeps the
  viewport, present target, frame slots and run mode the host set, and
  applies them to each child it starts; a child whose game has no view
  hears of none of the first three. A reload that starts the child again
  gives the game the launch values and unloaded components it had. It holds a lease on the project's
  Play image while the child runs it, so publishing newer images never
  prunes it. It runs the program of the game's role, which a reload compares
  and starts again. A child that is lost during its game stays to answer how
  it was lost; what the host sets for the view from then on is for the next
  child, and a frame or a bake starts a new one.

`PlayInput::KeyText` carries a press and its text together across IPC.

## Invariants and decisions

1. Every trait method that acts on a session, defaulted ones included, has a
   request variant, so a backend reached over the wire is the same backend as
   one reached directly; refusals travel as ordinary `PlayError` values.
   `new_instance` acts on none: a child runs one game, and `PlayChild` answers
   with a backend that starts a child of its own.
2. Input is the one one-way message: it carries no id and is never
   answered, so a busy game never holds up the editor.
3. Pixels never cross the control wire. The ring has `FRAME_RING_SLOTS`
   slots; neither side waits on the other: the child skips a frame when no
   slot is free, and the editor shows the newest frame it has not shown.
4. Every call carries a deadline (`REQUEST_TIMEOUT`); past it the child
   is killed and reaped and the failure is kept for the calls that
   follow. Dropping the proxy retires its child, so no child outlives its
   host. A child caches its pipelines where its host does
   (`acacia_paths::pipeline_cache::share_directory`). A navmesh bake runs in a
   child of its own with a longer deadline.
   An answer that cannot travel, as one too long for a line, comes back as
   `Response::Invalid` with the call's id: that call fails and the game goes
   on.
5. A client uses a project image when linked Rust scripts or the effective
   runtime switches require one. Projects without linked Rust scripts
   and with the default selection use the prebuilt child. A server never
   does, since that child is linked as a client: without its image it is
   an error. A frame or a bake asked for after a server's game is over runs
   in a client's program. Image selection and validation happen before any
   IPC request. The answer to `enter` names the role of the program, and one
   that is not the game's is `PlayError::WrongRole`.
6. A launch value can be a secret: `PlayLaunchValue` prints its key alone,
   and no error or log holds a value. Each published value is in one answer.
7. A script log reaches the host in an answer and as a line of standard
   error; `take_stderr_logs` leaves that line out, unless the child ended
   before it sent the log.
8. Only the node the Inspector shows travels whole in a world diff; every
   other node travels as its outline. A mirror that missed a revision is
   answered with the whole world.
9. A session keeps its inspection id from `enter` to `exit`, so
   `IpcPlayBackend` asks the child for it once in between: a panel that
   shows the id costs no wait for the game.

## Dependencies

- `acacia-asset` (`RuntimeRole`), `acacia-binary`, `acacia-core`, `acacia-inspection`,
  `acacia-process-supervisor`, `acacia-project`, `acacia-node`
  (`authoring`, so a `NodeFile` travels as JSON, with defaults disabled), `acacia-paths`,
  `acacia-rhi`, `acacia-scripting-core`, `acacia-window`, `memmap2`,
  `serde_json`, `uuid`; `rustix` on Linux and `mach2` on macOS for passing
  GPU memory handles. Dev-dependencies include `acacia-asset` (`authoring`)
  for scratch import stores in backend equivalence tests and
  `acacia-engine-identity` for published images in child selection tests.
- Dependents: `acacia-editor`, `acacia-editor-runtime`,
  `acacia-editor-cli`, `acacia-play-child` and the package editor crates.

## Features

- `benchmarks`: exposes `workloads` and builds the `ipc_latency` example.

## Testing

- `src/tests/lib/`: the backend contract suite, backend equivalence,
  frame ring and frame handles, input and world diffs, inspection, the
  wire, the proxy against real child processes (containment, wrong
  answers, last lines of standard error), and `PlayChild` over scripted
  images.
- Steps: `fast.editor-play-tests`, `formal.reachability.benchmark-workloads`.

## Entry points

- `PlayChild::new` for an editor session's play backend.
- `IpcPlayBackend::spawn` and `IpcPlayBackend::from_env` for a direct
  proxy.
- `bake_nav_mesh_in_new_child` for a bake off the session.
