# acacia-audio-core

The foundation of the audio crates: voice, bus, VCA and event ids, the voice
priority, `AudioError`,
the shared memory budget, speaker layouts and channel matrices, clips, and
sample-rate conversion. Games reach it only through the `acacia-audio`
facade.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the value types every audio crate agrees on: `AudioVoiceId`,
  `AudioEventId`, `AudioBusId`, `AudioVcaId`, `AudioOwnerId`,
  `AudioPriority`, `AudioClip`,
  `AudioCodec`, `AudioSpeakerLayout`, `AudioRenderState`, `RenderLimits`,
  `AudioConcurrencyOptions`, `AudioError` and `GraphError`.
- Owns `AudioMemory`, the per-runtime allocation budget, and the
  budgeted containers built on it (`DspVec`, `DspBuffer`, `Table`).
- Owns the band-limited resampler and channel remixing that voices,
  streams and analysis share.
- Holds no device, platform API, ECS or decoder; WAV header and metadata
  parsing is the only format code.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The id newtypes (`AudioBusId` default bus constants `MASTER`, `MUSIC`, `SFX`, `VOICE`, `UI`), whose numbers are private, `AudioPriority` and the re-exported surface |
| `error` | `AudioError` (script API; `InvalidGraph` holds the text of a `GraphError`, which is not script API), `GraphError`, `AudioInputPermission` (its `code` matches C#) |
| `memory` | `AudioMemory`, `AudioMemoryCategory`, `AudioMemoryUsage`, `MemoryReservation` and `AudioMemoryInternal`; `buffer`, `vector` and `table` hold `DspBuffer`, `DspVec` and `Table`; `fft` sizes FFT plans; `samples` is the shared sample registry (`AudioSampleMemory`, path and clip admission, the KEMAR HRTF cache under `hrtf`) |
| `channels` | `AudioSpeaker`, `AudioSpeakerLayout`, `MAX_AUDIO_CHANNELS`, `AudioChannelMixMatrix`, the admitted `PreparedMixMatrix`, first-order `AudioAmbisonicFormat` |
| `clip` | `AudioClip`, `AudioClipData` (buffered PCM or a streaming path), `AudioClipMetadata` with cues and loops; `RuntimeAudioClip`, which a script makes from samples or an `AudioWaveform` |
| `resample` | The windowed-sinc filter bank (`PreparedBank`), per-voice `ResampleHistory`, `SourceRates`, `convert_source_format_into`, `step_source_frame` (the one step of a source position), `remix_frame`; NEON and x86 kernels in `src/resample/filter/` |
| `render_limits`, `render_state`, `concurrency`, `snapshot_cover`, `units`, `validation` | Render block bounds; voice and stream lifecycle; concurrency groups; layered snapshot mixing (`SnapshotCover`); dB helpers; `validate_clip` and `validate_render_format` |
| `wav_format`, `wav_metadata` | `WavFormat` header parsing; with `wav`, `AudioClipMetadata::from_wav` reads cue, label and `smpl` loop chunks |
| `engine` | What engine crates need and scripts do not: `RawId` (an id from and to its number), `owner_from_code` and `owner_code`, the `Validate`, `ValidateAt` and `AssetReferences` traits, `AudioClipInternal`, `clip_data`, `clip_metadata` and the clip constructors, and the ids of permissions, speakers, ambisonic formats and render states |

## Key types

- `AudioMemory`: a cloneable handle on one runtime's budget, with a total
  and a limit per `AudioMemoryCategory` (`Samples`, `Streams`,
  `Analysis`, `Recording`, `Dsp`). `reserve` (through
  `AudioMemoryInternal`) returns a `MemoryReservation` that the owner
  keeps beside its storage; dropping it gives the bytes back.
- `DspVec` and `Table`: control-thread containers whose growth is
  prepared and reserved first, then committed or rolled back, so a
  refused reservation leaves them unchanged.
- `AudioClip`: shared clip data plus format; clones share one payload,
  and the sample registry counts a payload once until its last owner
  drops it.
- `RenderLimits`: the block size, output channels, source channels and
  rate ratios a renderer is sized for; `normalized` clamps them, and
  `decoded_capacity` sizes decode buffers including filter lookahead.

## Invariants and decisions

1. Every audio crate except `acacia-audio-plugin-api` depends on this
   one, so an edge from here to any of them would be a cycle.
2. Storage is admitted before it is allocated. Limits apply to admitted
   bytes, including preparation headroom, not to process RSS; lowering a
   limit below what is held fails and evicts nothing.
3. Render-thread paths do not allocate. Reservations release with atomics
   only, and the tests run under the counting allocator of
   `acacia-benchmark-support` to hold this, including sixty-four stereo
   conversions per callback.
4. Resampling is one prepared filter for every voice; wide channel counts
   match independent mono conversion, and SIMD paths match the scalar
   path. A block with a rate per frame gives the samples, and ends at the
   source position, of its frames converted one at a time.
5. `AudioCodec` discriminants are persisted by imported streams and never
   change.

## Dependencies

- `acacia-core` (`Asset` and `Resource` for `AudioClip`); external
  `glam`, `realfft`, `serde`, `thiserror`.
- Dependents: every other audio crate, including `acacia-audio-import`,
  `acacia-audio-ffi` and the `acacia-audio` facade.

## Features

- `wav`: compiles WAV metadata reading and the WAV speaker mask; turned
  on by the `wav` features of `acacia-audio-codec`, `acacia-audio-midi`,
  `acacia-audio-mixer` and `acacia-audio-ffi`.
- `hrtf`: the shared KEMAR dataset cache (`kemar_dataset`); turned on by
  the `hrtf` features of `acacia-audio-spatial`, `acacia-audio-mixer`,
  `acacia-audio-device` and `acacia-audio-event`.

## Testing

- `src/tests/` covers ids, the graph error text, memory and its error text, sample export,
  channels and raw gain mixing, ambisonics, clips, clip and render-format
  validation, render limits, snapshot covers, WAV format and metadata
  parsing, the HRTF cache, recorded resampling history and resampling
  quality and memory.
  `benches/resampling.rs` is a `criterion` benchmark.
- Steps: `breadth.acacia-audio-core.hrtf`
  (`hrtf` and `wav`), and the `isolation.audio-default-lint`,
  `isolation.audio-2d-lint`, `isolation.audio-3d-lint`,
  `isolation.audio-ffi-lint` and `isolation.audio-wasm-lint` clippy
  steps.

## Entry points

