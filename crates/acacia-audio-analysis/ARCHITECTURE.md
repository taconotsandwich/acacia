# acacia-audio-analysis

Signal analysis: taps that watch a bus's rendered output on the render
thread and publish what they measure through lock-free shared state, and
`AudioClipAnalysis`, which runs the same taps over a clip offline. Games
reach it through `acacia-audio`; the mixer installs and retires the taps.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioAnalyzer`, the observer trait a bus's analyzer slots hold,
  and `MAX_BUS_ANALYZERS`, the slot count per bus.
- Owns the built-in taps: envelope follower, BS.1770 loudness with true
  peak and a short-term histogram, and, with `analysis`, the FFT
  spectrum, constant-Q bands and spectral-flux onset detection.
- Owns each tap's shared half (`EnvelopeShared`, `SpectrumShared` and
  the others), which the game reads at its own pace while the render
  thread writes.
- Owns `AudioClipAnalysis`, incremental analysis of a buffered or
  streaming clip at its native rate, with no device, world or mixer.
- Holds no bus or routing: `acacia-audio-mixer` places the taps.

## Layout

| Module | Responsibility |
|---|---|
| `analyzer` | `AudioAnalyzer`, `MAX_BUS_ANALYZERS`, `AnalyzerSlots`, `empty_slots` |
| `envelope` | `EnvelopeAnalyzer`, `EnvelopeOptions`, `EnvelopeMode` (peak or RMS), `EnvelopeShared`, `EnvelopeSnapshot` |
| `loudness` | `LoudnessAnalyzer`, `LoudnessShared`, `LoudnessSnapshot`, `LoudnessHistogram`; `filter` (K-weighting), `integrate` (gating), `histogram` |
| `spectrum` | `SpectrumAnalyzer`, `SpectrumOptions`, `SpectrumWindow`, `SpectrumShared`, `MIN_SPECTRUM_WINDOW`, `MAX_SPECTRUM_WINDOW` (`analysis`) |
| `constant_q` | `ConstantQAnalyzer` with per-band kernels built on the control thread (`analysis`) |
| `onset` | `OnsetAnalyzer`, `OnsetOptions`, `OnsetEvent`; `shared` and `detect` hold the event queue and peak picking (`analysis`) |
| `offline` | `AudioClipAnalysis`, `AudioClipAnalysisOptions`, `AudioClipAnalysisProgress`, `AudioClipAnalysisState`; `taps` drives the analyzers |
| `memory`, `snapshot` | The `Analysis` memory reservation split between a tap and its shared half; `postcard` snapshots of tap state |
| `src/lib.rs` | `RecordedAnalysisDefinition` and `AnalysisRecording`, what command capture records about a tap |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `AudioAnalyzer`: `analyze` sees one interleaved post-fader block with
  its start sample; `reset`, `finish`, optional recording state and
  optional snapshots (`snapshot_size`, `write_snapshot`,
  `restore_snapshot`) round it out.
- `SpectrumShared`, `LoudnessShared`: the latest reading behind a
  sequence lock; a reader that finds the writer inside retries up to a
  bound and then gives up instead of waiting.
- `OnsetShared`: snapshots plus a bounded `crossbeam-channel` queue of
  `OnsetEvent`s; events that do not fit are counted as dropped.
- `AudioClipAnalysis`: `step` decodes at most 65536 frames per call so a
  caller can bound its work or move it to a worker; `progress` reports
  frames, peak and RMS.

## Flow

The control thread validates a tap's options, builds it with every
buffer allocated and reserved, and hands the box to the mixer, which
swaps it into a bus slot through a command. Each block the render thread
calls `analyze`, and the tap publishes into its shared half. The game
reads the shared half or calls `request_reset`. Retired taps are
reclaimed off the callback by the mixer.

## Invariants and decisions

1. `analyze` must not allocate, lock or block: it runs on the render
   thread. Kernels, windows and histories are built on the control
   thread.
2. Each tap reserves its bytes under `AudioMemoryCategory::Analysis`,
   split between the tap and its shared half so each frees its part when
   dropped.
3. Readers never block the writer: shared readings use a sequence lock
   with bounded retries, and onset events use a bounded queue.
4. Spectrum, constant-Q and onset taps average channels into one signal
   before analysis.
5. Offline analysis uses the clip's native rate and original frame
   positions; codec seek preroll contributes no analysis.

## Dependencies

- `acacia-audio-core` (memory, clips, layouts), `acacia-audio-codec`
  (streaming decode for offline analysis), `acacia-audio-effects`
  (`AudioProcessorSnapshotError`), `acacia-audio-capture-api`
  (`AnalyzerRecording`); `realfft`, `crossbeam-channel`, `postcard`,
  `serde`.
- Dependents: `acacia-audio-pcm`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-capture`,
  `acacia-audio-device`, `acacia-audio-event`, `acacia-audio-ffi`,
  `acacia-audio`.

## Features

- `analysis`: compiles the spectrum, constant-Q and onset taps; turned on
  by the `analysis` features of `acacia-audio`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-device`,
  `acacia-audio-event` and `acacia-audio-ffi`.
- `wav`: WAV decoding (`acacia-audio-codec/wav`) for offline analysis of
  streaming WAV clips.
- `test-support`: makes the tap modules public for cross-crate tests.

## Testing

- Unit tests in `src/tests/` for each tap, offline ranges and memory
  (`offline_memory`, `onset_memory`), under `ThreadCountingAllocator`;
  WAV cases use `hound` and `tempfile`.
- Snapshot tests restore saved envelope, constant-Q, loudness and onset
  taps and refuse corrupt state; those in `src/tests/loudness/`,
  `src/tests/onset/` and `src/tests/spectrum/` attach to the tap's
  `snapshot` module to edit its saved `State`.
- Steps: `breadth.acacia-audio-analysis.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

- `AudioClipAnalysis::new` for offline analysis, reached through
  `acacia-audio` and the C ABI in `acacia-audio-ffi`.
- `script`: opt-in script surface re-exporting offline clip analysis types.
