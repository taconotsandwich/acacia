# acacia-audio-pcm

Raw PCM in and out of the mixer: bounded readers of a bus or microphone
(`AudioPcmSubscription`), in-memory and WAV-file recordings, the
game-fed `AudioPcmStream`, and the timestamps that go with each block.
Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `Tap`, an `AudioAnalyzer` that copies a bus's post-fader PCM
  into a lock-free ring, and its game-side reader `AudioPcmSubscription`.
- Owns the microphone fan-out (`input::channel`): one capture writer
  feeding up to `MAX_SUBSCRIPTIONS` taps.
- Owns bounded takes: `AudioRecording` into memory and, with `wav`,
  `AudioFileRecording` to a WAV file with a JSON-lines timing sidecar.
- Owns `AudioPcmStream`, a bounded writer that feeds a mixer voice
  through the `AudioPcmStreamBackend` the device supplies.
- Owns `AudioPcmRead` and `AudioTimestampSource`, the timing of the
  first frame of every read.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `subscribe`, `Tap`, `AudioPcmSubscription`, `AudioPcmOptions`, `AudioPcmFormat`, `AudioPcmStatus`, `MAX_SUBSCRIPTIONS`, `validate_format` |
| `ring` | The private single-producer ring of samples and block timestamps, with overflow counters and checkpoints |
| `input` | `channel` returns `Control` (attach and retire taps, game side) and `Writer` (capture side) |
| `recording` | `AudioRecording`, `AudioRecordingOptions`, `AudioRecordingStatus`, `AudioRecordedClip`, `start` |
| `file_recording`, `wave` | `AudioFileRecording`, its options, status and `AudioFileRecordingEvent`; the `worker` thread that writes the file; `hound` WAV helpers (`wav`) |
| `push` | `AudioPcmStream`, `AudioPcmStreamOptions`, `AudioPcmStreamBackend`, `AudioPcmStreamCompletion` |
| `timestamp`, `clock_stamp` | `AudioPcmRead`, `AudioTimestampSource`, `CaptureTimestamp`, `CaptureBlock`; `ClockStamp`, a sequence lock pairing frames with a DSP sample |
| `definition`, `snapshot` | `RecordedPcmDefinition` and `PcmRecording` for command capture; tap snapshots |
| `managed` | `ManagedSubscriptions`, the id registry the managed bridge reads (`script-bridge`) |
| `engine` | `pcm_stream_from_backend`, the stream over a source the device opened; `pcm_stream_completion`; `pcm_stream_voice`, the id of the voice that plays it (scripts get the `AudioVoice` from `acacia-audio-device`) |

## Key types

- `AudioPcmSubscription`: one independent reader. `read` fills whole
  interleaved frames and returns the `AudioPcmRead` of the first;
  `status` reports available and dropped frames. Dropping it stops only
  this reader.
- `Tap`: the render-thread half. It ends itself when the bus format
  changes and marks a gap in the sample clock as discontinuous.
- `AudioRecording`: a take whose budget is allocated before capture
  starts; it needs no worker thread or game-frame pumping. `finish`
  returns an `AudioRecordedClip`.
- `AudioFileRecording`: a queue drained by a worker thread that writes
  RIFF WAVE and checkpoints the header and timing journal once per
  second; `finish` waits for finalization.
- `AudioPcmStream`: `write_interleaved` returns how many frames fit;
  dropping it finishes the generation after queued audio drains.

## Flow

The device builds a tap with `subscribe` (or `recording::start`) on the
control thread, with the ring sized and reserved, and the mixer installs
the tap in a bus analyzer slot. Each block `analyze` stamps the samples
and pushes what fits. The game calls `read` at its own pace. For a
microphone, `acacia-audio-mixer` opens an `input::channel`; the capture
callback writes through `Writer`, and `Control::attach` hands it each
tap through a bounded queue.

## Invariants and decisions

1. The capture side never allocates, locks, waits or does file I/O:
   rings, block queues and take buffers are allocated up front, and file
   writes happen on the worker thread.
2. Overflow keeps what is queued: frames that do not fit are dropped and
   counted (`dropped_frames`), and the read after the gap is marked
   discontinuous.
3. Reader rings are charged to `AudioMemoryCategory::Analysis`, the
   input fan-out to `Streams`, and takes and file queues to `Recording`.
   A take also reserves its exported clip under `Samples` before capture,
   so finishing at the limit cannot fail.
4. Mixer taps carry exact DSP positions; microphone DSP positions are
   estimates, because host and output callbacks are independent.
5. A file recording never overwrites: both paths must not exist. Missing
   frames are omitted from the timing sidecar, never filled.
6. At most `MAX_SUBSCRIPTIONS` taps read one input; a finished source
   refuses further attachments.

## Dependencies

- `acacia-audio-core`, `acacia-audio-clock` (`DspClock`),
  `acacia-audio-analysis` (`AudioAnalyzer`), `acacia-audio-capture-api`
  (recording state), `acacia-audio-effects` (snapshot errors),
  `acacia-audio-spatial`; `rtrb`, `crossbeam-channel`, `serde`,
  `serde_json`, `hound` (`wav`), `acacia-ecs` (`script-bridge`).
- Dependents: `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-capture`, `acacia-audio-io`, `acacia-audio-device`,
  `acacia-audio-event`, `acacia-audio-ffi`, `acacia-audio`.

## Features

- `wav`: file recording and `AudioCaptureFormat`; turned on by the `wav`
  features of `acacia-audio`, `acacia-audio-mixer`, `acacia-audio-io`,
  `acacia-audio-device`, `acacia-audio-event` and `acacia-audio-ffi`.
- `script-bridge`: `managed`; turned on by `acacia-audio-event` and by
  `acacia-audio-ffi`'s dependency.
- `test-support`: makes `snapshot` public and turns on the
  `test-support` features of `acacia-audio-analysis`,
  `acacia-audio-capture-api` and `acacia-audio-clock`.

## Testing

- Unit tests in `src/tests/`: readers (`pcm`, `pcm_memory`) and their
  capacity bounds, takes (`recording`) and tap snapshots, file
  recording and its worker, crash recovery
  (`src/tests/pcm/file_recording/crash.rs`), ring checkpoints, input
  control, push streams over a fake backend and managed ids, under
  `ThreadCountingAllocator`.
- Steps: `breadth.acacia-audio-pcm.full`,
  and the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint`,
  `isolation.audio-wasm-lint` and `isolation.runtime-wasm-lint` lints.

## Entry points

None.
