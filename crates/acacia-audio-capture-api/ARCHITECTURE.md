# acacia-audio-capture-api

The vocabulary of command capture and replay that the mixer and the
crates below it share: the log format, per-command receipts, the render
timeline, observation buffers and replay traces. `acacia-audio-capture`
supplies the concrete recorder. Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the generic log (`AudioCommandCaptureLog`, `AudioCommandRecord`)
  and `CaptureDocument`, whose associated types a recorder binds to its
  own command, checkpoint and observation recipes.
- Owns the recorder seams the mixer calls: `CommandRecorder`,
  `CheckpointCapture`, the `CapturedCommand` envelope, `Receipt` and
  `RenderPosition`.
- Owns render-thread recording: `Timeline` for render blocks and
  `InputCaptureBuffer` for stream and analyzer observations.
- Owns the replay side of runtime inputs: `StreamTrace`,
  `AnalyzerTrace`, `DecisionTrace` and `ReplayFailure`, which record live
  reads or hand recorded ones back.
- Holds no mixer, voice or command type; it is generic over them.

## Layout

| Module | Responsibility |
|---|---|
| `document` | `CaptureDocument`, `AudioCommandRecord`, `AudioCommandCaptureLog` |
| `types` | `AudioCommandCaptureOptions` (limits), `AudioCommandCaptureStatus` (counters), `AudioCommandDisposition`, `AudioCommandApplication`, `AudioCheckpointStatus` |
| `receipt` | `Receipt`, `CommandRecorder`, `CheckpointCapture`, `CapturedCommand`, `RenderPosition` |
| `timeline` | `Timeline` (fixed slots of `AudioRecordedRenderBlock`, claimed and finished per block) |
| `observations` | `InputCaptureBuffer`, a lock-free word buffer, and `InputSnapshot` |
| `stream`, `analyzer`, `analyzer_recording` | Streaming-voice read records and `StreamTrace`; analyzer observations, clip and file writes, `AnalyzerTrace` and `AnalyzerRecording` |
| `decision` | `DecisionTrace`, `RecordedDecision`, `ReplayFailure` |
| `voice`, `sidechain`, `snapshot` | `FadeState`, `RecordedFade`, `RecordedGroupGate`; `RecordedSidechainHistory`; `BorrowedSampleBits` |
| `json`, `storage` | `JsonStorage` (bounded JSON payloads); `storage::reserve` for capacity charged to the `Recording` category |

## Key types

- `CommandRecorder<C>`: `submit` sends a command through the caller's
  queue, wrapped for capture while recording; a full queue returns the
  unwrapped command.
- `CapturedCommand<C, E>`: the envelope the engine unwraps; it carries
  the command or a `CheckpointCapture`, the `Receipt`, the `Timeline` and
  its storage. Dropping it marks the receipt discarded.
- `Receipt`: settles once per command as queued, dispatched, rejected or
  discarded, with the mixer order, render block, frame and DSP sample it
  was applied at.
- `RenderPosition`: the engine's command and block counters; it claims a
  timeline slot in `begin_render` and fills it in `finish_render`.
- `DecisionTrace`: wraps a boolean runtime query. Capturing records how
  many queries ran and the first true one; replay answers from that
  record and marks `ReplayFailure` on an extra query.

## Flow

The recorder builds a `Timeline`, an `InputCaptureBuffer` and a
checkpoint against `AudioMemory`, then wraps commands in
`CapturedCommand` envelopes. On the render thread the mixer stamps each
`Receipt` through `RenderPosition`, claims and finishes one timeline slot
per block, and streams and analyzers write observations into the input
buffer. The recorder reads receipts, `Timeline::snapshot` and
`InputCaptureBuffer::snapshot` into the log. Replay builds traces from
the log, and each live read is answered from the recorded one.

## Invariants and decisions

1. Depends only on `acacia-audio-core` and `acacia-audio-clock`, so the
   mixer and every crate below it can name capture types; an edge to
   `acacia-audio-mixer`, or to `acacia-audio-capture`, which depends on
   it, would be a cycle.
2. Render-thread recording is lock-free and fixed in size: timeline
   slots and input words are allocated and reserved at construction, and
   writes past the end are counted as missed instead of growing.
3. Recording storage (timeline, input buffer, receipts, JSON payloads)
   is charged to `AudioMemoryCategory::Recording`; `storage::reserve`
   refuses a capacity past the addressable range.
4. Replay is strict: a trace that is asked for more than it recorded
   marks the shared `ReplayFailure`, and the replayer checks that every
   recorded read was handed back.

## Dependencies

- `acacia-audio-core` (memory, errors), `acacia-audio-effects`
  (`CurveShape`); `serde`, `serde_json`.
- Dependents: `acacia-audio-voice`, `acacia-audio-pcm`,
  `acacia-audio-analysis`, `acacia-audio-source-graph`,
  `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-capture`, `acacia-audio-device`, `acacia-audio-event`,
  `acacia-audio-ffi`, `acacia-audio`.

## Features

- `script-bridge`: `AudioCommandCaptureInternal::memory` and
  `JsonStorage::copy_from` for the managed bridge; turned on by
  `acacia-audio-capture` and `acacia-audio-device`.
- `test-support`: `FadeState::new_fade_out` and `is_complete`; turned
  on by the `test-support` features of `acacia-audio-voice`,
  `acacia-audio-pcm`, `acacia-audio-source-graph`, `acacia-audio-mixer`
  and `acacia-audio-capture`.

## Testing

- Unit tests in `src/tests/`, one file per module, attached with
  `#[path]`: header round trips for every stream and analyzer event,
  capture and strict replay through `AnalyzerRecording`, `StreamTrace`
  and `DecisionTrace`, `InputCaptureBuffer` capacity and settle rules,
  `Timeline` claims, `Receipt` and `RenderPosition` stamping, the
  validators, `JsonStorage` limits and the `Recording` charges.
  `decision_memory` runs under `ThreadCountingAllocator`. The recorder
  and replayer are tested in `acacia-audio-capture` and
  `acacia-audio-device`.
- Steps: `breadth.acacia-audio-capture-api.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

None.
