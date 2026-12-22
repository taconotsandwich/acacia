# acacia-audio-capture

The mixer's command recorder and offline replayer: it records every
command a game sends to the audio thread as an owned, serializable recipe,
with a checkpoint of the mixer state, and renders the log again through a
fresh `MixerEngine` block for block. Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the concrete `CommandRecorder` and `CheckpointCapture` that
  `acacia-audio-capture-api` declares and the mixer calls, and the
  `Recorded*` recipe types that describe commands, voices, effects, buses,
  graphs, streams, analyzers, transitions and the mixer checkpoint.
- Owns `AudioCommandReplay`, which rebuilds runtime objects from those
  recipes and feeds them to a mixer offline.
- Holds no device, thread or clock of its own: `acacia-audio-device`
  owns the `CaptureSlot`, starts captures and renders replays.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `CaptureSlot` (start, `submit`, `retire`), `AudioCommandCapture` (`stop`, `snapshot`), `MixerCaptureDocument` |
| `commands` | `RecordedAudioCommand`, borrowed encoding of an `AudioCommand`; `payload` holds `EncodedCommand` (bounded JSON), `finite` refuses non-finite numbers; `mix`, `output`, `reflect`, `spatial` record one command lane each |
| `source`, `prepared`, `transition_voice`, `group`, `transition` | Playback and voice-start recipes, prepared commands, live voice transport and pending seeks, voice groups, group transitions and their bridges |
| `effects`, `spatializers`, `spatial_voice`, `bus_graph`, `mixer`, `schedule` | Effect chains and parameters, spatializer state, spatial voices and listeners, the bus graph and VCAs, mixer commands, timed commands and snapshot layers |
| `graph`, `graph_inputs`, `graph_clips`, `graph_replacement`, `graph_replay` | Source-graph recipes, their recorded runtime inputs, clip assets, replacements, and the replay registry that hands inputs back |
| `stream`, `analyzers` | Streaming-voice and analyzer recipes, attached to the shared `InputCaptureBuffer` so their runtime reads are observed |
| `checkpoint`, `mixer_state` | The checkpoint written on the audio thread at capture start: `RecordedMixerState` plus samples, groups, transitions, graphs, streams and analyzers |
| `replay` | `AudioCommandReplay`: validation, the command queue and the block loop |
| `host` | `Rehost`: re-types a log from one `ControlHost` to another |

## Key types

- `CaptureSlot`: one per runtime, shared by every command sink. While a
  capture is active it wraps each command in a `CapturedCommand` envelope
  with a `Receipt` before queuing it.
- `AudioCommandCapture`: the handle a caller holds. `snapshot` returns an
  `AudioCommandCaptureLog<MixerCaptureDocument>` with commands,
  dispositions, render blocks, graph inputs, observations and the
  checkpoint; dropping it stops the capture.
- `MixerCaptureDocument<H>`: binds the `CaptureDocument` associated types
  to this mixer, generic over the source-graph `ControlHost`.
- `RecordedAudioCommand`: the tagged serde enum each command is stored as;
  `Unavailable` keeps the name of a command that has no owned recipe.
- `AudioCommandReplay`: renders a log into interleaved frames.

## Flow

1. `CaptureSlot::start` checks the limits in `AudioCommandCaptureOptions`,
   reserves all record storage against `AudioMemory`, and sends a begin
   envelope whose `Checkpoint` the audio thread fills from the live
   `MixerEngine`.
2. `submit` borrows the command, encodes it to JSON within the payload
   budget, attaches stream and analyzer observers, and queues the
   envelope. A command past the budget is still sent and counted as
   missed; a command with no recipe is recorded as `Unavailable`.
3. The audio thread settles each `Receipt` (dispatched, rejected,
   discarded) and logs render blocks on the shared `Timeline`.
4. `AudioCommandReplay::new` validates the log, prepares graphs, streams
   and analyzers from the checkpoint, and restores a mixer from it.
   `render` dispatches each command at its recorded block and frame, then
   renders that block with the recorded DSP sample and pause state.

## Invariants and decisions

1. The mixer sees only the traits of `acacia-audio-capture-api`, so this
   crate can depend on `acacia-audio-mixer` without a cycle.
2. Recording is ordered: `submit` holds the slot lock across sequencing
   and queue admission, so cloned sinks cannot interleave a record out of
   queue order.
3. `start` sizes and reserves the record vectors, timeline, input buffer
   and checkpoint, so `submit` never grows them; each envelope reserves
   its bytes under `AudioMemoryCategory::Recording`, and a refused
   reservation sends the command unrecorded and counts it missed. Only
   one capture records at a time: `start` fails while another records or
   finishes a block in flight.
4. Recipes are serialized from borrowed views (`Borrowed*` aliases), so
   encoding does not clone voices or graphs. Non-finite numbers are
   refused because JSON would turn them into null.
5. Replay keeps recorded block sizes: a caller's read size never moves a
   DSP boundary. A command off its recorded frame, a runtime input that
   differs from its observation, or observations left over at the end fail
   the replay, and a failed replay stays failed.
6. `retire` stops an active capture when the runtime is replaced and marks
   the log `runtime_changed`.

## Dependencies

- `acacia-audio-mixer` (commands, engine, checkpoints),
  `acacia-audio-capture-api` (log format, receipts, timeline, storage),
  `acacia-audio-source-graph`, `acacia-audio-voice`,
  `acacia-audio-effects`, `acacia-audio-spatial`, `acacia-audio-analysis`,
  `acacia-audio-pcm`, `acacia-audio-midi`, `acacia-audio-clock`,
  `acacia-audio-core`; `serde_json` for payloads; `thiserror`.
- Must not be a dependency of `acacia-audio-mixer` or any crate below it:
  that would be a cycle.
- Dependents: `acacia-audio-device` (owns the slot, exposes capture and
  replay), `acacia-audio` (re-exports the `Recorded*` types),
  `acacia-audio-event` in tests.

## Features

- `test-support`: makes the recipe modules public for the tests of
  `acacia-audio-device` and `acacia-audio-event`, which turn it on.
- `wav`, `analysis`, `hrtf`: forward to `acacia-audio-mixer`; `analysis`
  also records spectrum, constant-Q and onset analyzers.
  `script-bridge` turns on the `script-bridge` features of
  `acacia-audio-capture-api` and `acacia-audio-clock`. All are turned on
  from `acacia-audio-device`.

## Testing

- Unit tests in `src/tests/` (the memory modules and
  `analyzer_validation`) run under `ThreadCountingAllocator` from
  `acacia-benchmark-support`: replay preparation under a refused budget
  allocates nothing, and what it keeps is charged to `AudioMemory`.
- `src/tests/capture_replay.rs` drives a `MixerEngine` on the test
  thread behind a `CaptureSlot`, with no device: a stopped capture
  replays to the samples the mixer rendered, voices, analyzers, streams
  and graph replacements running at the checkpoint come back, and a
  tampered log is refused before anything renders.
  `src/tests/recorded_recipes.rs` and the files attached to
  `transition_voice`, `stream::replay`, `commands::finite` and
  `source::pcm` check recipes built by hand.
- The device's end-to-end capture and replay tests live in
  `crates/acacia-audio-device/src/tests/command_capture`.
- Steps: `breadth.acacia-audio-capture.full`;
  lint in `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint`.

## Entry points

- None; `acacia-audio-device` constructs `CaptureSlot` and wraps
  `AudioCommandCapture` and `AudioCommandReplay` in its own API.
