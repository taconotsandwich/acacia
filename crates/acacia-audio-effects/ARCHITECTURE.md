# acacia-audio-effects

The bus effects: the `AudioEffectProcessor` trait every effect implements, the
built-in effects, their parameter tables and serializable configs, the
tempo and pitch processor, and the render-thread cost meters.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioEffectProcessor` and the built-in effects: RBJ biquads, `Eq`, gain and
  pan, delays and modulated delays, dynamics, `MultibandDynamics`,
  `Reverb`, `ConvolutionReverb`, `PitchShift`, `Harmonizer`, `Normalize`,
  distortion, bitcrusher, phaser and tremolo.
- Owns `AudioEffectKind`, the numbering the config tag and the managed
  `AudioEffectKind` share, each effect's `AudioEffectParameterInfo`
  table, and one parameter enum per built-in kind (`AudioReverbParam` and
  the rest) naming that table's indices, the twins of C#'s.
- Owns `AudioEffectParameterId`, a parameter of one kind of effect: the
  only way a script names a parameter to get, set, automate or modulate.
- `AudioEffectConfig` is engine configuration, not script API: a script,
  like C#, adds an effect by `AudioEffectKind` and sets its parameters by
  `AudioEffectParameterId`.
- Owns `AudioEffectConfig`, the serializable description an effect is built
  from on the control thread, and `AudioEffectParameterValue` and
  `PreparedAudioEffectParameterValue`, the values a parameter takes.
- Owns `TimePitchProcessor`, the phase-vocoder tempo and pitch stage
  voices use, and `CostGroup`, `EffectMeter` and `Stopwatch` for timing.
- Holds no buses, routing or graph; the mixer owns where an effect runs.

## Layout

| Module | Responsibility |
|---|---|
| `effects` | `AudioEffectProcessor`, `AudioEffectKind`, `MAX_CHANNELS` and shared helpers (`clamp_param`, `flush_non_finite`, `smoothing_coefficient`) |
| `effects::biquad`, `effects::eq`, `effects::gain_pan` | `Filter<M>` over one transposed direct form II core with `LowPass`, `HighPass`, `BandPass`, `Notch`, `LowShelf`, `HighShelf`, `Peaking`; `Eq`; `Gain`, `Pan` |
| `effects::delay`, `effects::modulated_delay`, `effects::phaser`, `effects::tremolo` | `Delay`; `Chorus` and `Flanger`; `Phaser`; `Tremolo` |
| `effects::dynamics`, `effects::multiband`, `effects::normalize` | `Compressor`, `Gate`, `Limiter`; `MultibandDynamics` with Linkwitz-Riley crossovers, lookahead and an optional fourth band (`src/effects/multiband/top.rs`); `Normalize` |
| `effects::reverb`, `effects::convolution`, `effects::impulse_response` | Eight-line feedback delay network `Reverb`; partitioned overlap-save `ConvolutionReverb` and `prepare_impulse_response` (`convolution`) |
| `effects::pitch_shift`, `effects::harmonizer`, `effects::distortion`, `effects::bitcrusher` | Spectral `PitchShift`, `Harmonizer`, `Distortion`, `Bitcrusher` |
| `effects::params` | `AudioLowPassParam` through `AudioHarmonizerParam`: the parameter index enums of the built-in kinds |
| `effects::parameter_id` | `AudioEffectParameterId`, made from those enums, and `AudioEffectParameterIdInternal`, its place in the table and its number in the C ABI |
| `effects::parameter` | `AudioEffectParameterInfo`, `AudioEffectParameterShape`, `AudioEffectParameterValue`, `validate_effect`; `src/effects/parameter/prepared.rs` holds `PreparedAudioEffectParameterValue` |
| `effects::config` | `AudioEffectConfig`, its defaults, `for_kind`, `build` and `build_with_ir` |
| `effects::snapshot`, `effects::sidechain`, `effects::tail`, `effects::owned` | Processor snapshots over `postcard`; `AudioEffectSidechain`; `AudioEffectParameterRange`; the private `OwnedEffect` wrapper that holds an effect's memory reservation |
| `time_pitch` | `TimePitchProcessor`, `TimePitchState`, `Segment`, `SourcePosition`; `src/time_pitch/vocoder.rs` is the STFT core |
| `cost` | `CpuCost`, `Stopwatch`, `CostGroup`, `CostMeter`, `EffectMeter`; `cost::testing` is a controlled clock (`test-support`) |
| `curve` | `CurveShape`, the automation, crossfade and diffraction curve; `CurveShapeInternal`, which evaluates it |
| `engine` | For engine crates: the parameters and name of an effect kind, reading `AudioEffectParameterValue`, and building, bounding and clamping `AudioEffectParameterInfo` |

## Key types

- `AudioEffectProcessor`: in-place processing of interleaved audio plus parameter
  access by index, tail and latency reporting, optional sidechain routing
  and optional snapshots (`snapshot_size`, `write_snapshot`,
  `restore_snapshot`).
- `AudioEffectConfig`: one variant per kind except `Custom`; omitted numeric
  fields take the table default. `build` returns a `Box<dyn AudioEffectProcessor>`
  with every parameter applied.
- `AudioEffectParameterInfo`: a named float, integer, boolean or data
  parameter with bounds and a default. `AudioEffectKind::params` returns
  the built-in table; `MAX_AUDIO_EFFECT_PARAMETERS` and `MAX_AUDIO_EFFECT_DATA_BYTES` bound
  custom ones.
- `PreparedAudioEffectParameterValue`: a parameter update admitted against
  `AudioMemory` on the control thread; data values share one reserved
  buffer.
- `TimePitchProcessor`: frame-by-frame push and pop with independent tempo
  and pitch up to `MAX_RATE`.

## Flow

The mixer builds an effect from its config on the control thread with
`AudioEffectConfig::build` (or `build_with_ir` for an impulse response),
which reserves memory through `AudioMemory` and allocates every buffer.
On the render thread the mixer calls `process` once per block, passing
the delayed sidechain PCM when `sidechain` names a bus; parameter changes
arrive through `set_param`. `tail_samples` and `latency_frames` tell the
mixer how long to keep a bus alive and how much to compensate.

## Invariants and decisions

1. `process` never allocates, locks or does I/O. Constructors allocate
   every buffer an effect uses, and `owned::build` reserves the
   effect's own size under `AudioMemoryCategory::Dsp`.
2. Non-finite samples are flushed to zero at the input and output, so no
   effect state is poisoned; a NaN parameter falls back to its default
   and numbers clamp to their bounds (`clamp_param`).
3. Channels past `MAX_CHANNELS` pass through untouched.
4. `AudioEffectKind` discriminants tag snapshots and are mirrored by the
   managed `AudioEffectKind`, so each kind keeps its number.
   `ConvolutionReverb` keeps its number with `convolution` off and
   reports an empty table.
5. A snapshot is a `postcard` encoding tagged with the kind. Writing must
   not allocate; restoring validates before it changes the processor and
   requires the same preparation.
6. Grown effects render as they did before the growth: `Eq` and
   `MultibandDynamics` keep the added bands out of the signal and out of
   serialized configs until used. The band growth tests pin references
   rendered before the growth.
7. `MAX_EFFECTS` is the per-bus effect limit the mixer topology enforces.

## Dependencies

- `acacia-audio-core` only (`AudioMemory`, `AudioError`, `AudioBusId`, units
  and resampling). External: `realfft` for convolution and the vocoder,
  `postcard` and `serde`, `thiserror`; `wasm-bindgen` on wasm32 for the
  browser clock.
- Every audio crate except `acacia-audio-core`,
  `acacia-audio-plugin-api`, `acacia-audio-clock` and
  `acacia-audio-capture-api` builds on this one, directly or through
  another, so an edge to any of those is a cycle.
- Dependents: `acacia-audio-codec`, `acacia-audio-spatial`,
  `acacia-audio-dsp`, `acacia-audio-voice`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-analysis`,
  `acacia-audio-pcm`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-capture`, `acacia-audio-io`,
  `acacia-audio-source-graph`, `acacia-audio-event-model`,
  `acacia-audio-event`, `acacia-audio-device`, `acacia-audio-ffi`,
  `acacia-audio` and the audio authoring and mixer editors.

## Features

- `convolution`: compiles `ConvolutionReverb` and
  `prepare_impulse_response`. Turned on through the `convolution`
  features of `acacia-audio`, `acacia-audio-mixer`, `acacia-audio-voice`
  and the other audio crates; `acacia-runtime`'s `audio-convolution`
  forwards it in a game.
- `test-support`: `cost::testing`, a clock tests advance by hand. Turned
  on by the audio crates' `test-support` features and dev-dependencies.

## Testing

- Unit tests in `src/tests/`: `src/tests/effects/` per effect, memory and
  allocation checks through the test global allocator, snapshot round trips
  and the snapshot `Reader`, config defaults for every kind, `proptest` for
  convolution, `band_growth` against pinned `.pcm` and `.snapshot`
  references, the `time_pitch*` modules, `CurveShape` and processor names.
- Benches `pitch_shift`, `multiband` and `multiband_transitions` count
  instructions through `acacia-benchmark-support`.
- Steps: `breadth.acacia-audio-effects.full`, `isolation.audio-default-lint`,
  `isolation.audio-2d-lint`, `isolation.audio-3d-lint`,
  `isolation.audio-ffi-lint`, `isolation.audio-wasm-lint`.

## Entry points

- `AudioEffectConfig::build`, `AudioEffectKind::params`, `validate_effect`
  and `validate_processor_name` for the mixer and the C ABI.
