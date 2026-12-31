# acacia-audio-voice

The parts of a playing voice that the mixer renders and the device
admits: the voice pool and priority scoring, streaming rings and the
decoder worker that fills them, modulation, oscillators, granular
playback, time stretching, sends, presets, group starts and per-voice
meters. Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `VoicePool`, which admits voices up to a virtual-voice limit and
  evicts by `priority_score`, and `VirtualVoice`.
- Owns streamed playback: the `StreamingVoiceProducer` and
  `StreamingVoiceConsumer` ring, and `StreamDriver`, which decodes every
  open stream on the `acacia-audio-stream` worker thread.
- Owns per-voice sources and processing: `Oscillator`, granular
  playback, time stretch and transposition, and modulators
  (`AudioModulator`, `AudioModulationTarget`, `AudioModulationCombination`,
  `AudioLfoWaveform`) with sidechain inputs.
- Owns routing and presets: `VoiceSend` (`MAX_VOICE_SENDS`),
  `AudioPreset`, `AudioEffectPreset` and `EffectDefinition`.
- Owns `AudioVoiceMonitor` meters and delivery, `GroupStart`, and
  `AudioDiagnostics` counters.
- Owns `DriftMeter`, which bends monitor resampling to follow an
  independent input clock.

## Layout

| Module | Responsibility |
|---|---|
| `voice::pool`, `voice::scoring`, `voice::source` | `VoicePool`, `VoiceAllocation`, `DEFAULT_MAX_VIRTUAL_VOICES`; `VirtualVoice`, `priority_score`; `AudioPlaybackState`, `VoiceSource` |
| `voice::stream` | `StreamingVoiceProducer`, `StreamingVoiceConsumer`, `StreamingVoiceSource`, `StreamingRead`, `STREAMING_VOICE_LATENCY_MS`; buffer, resize, restart, recording and snapshot parts |
| `stream::worker`, `stream::set` | `StreamDriver` (open, reopen, enqueue, `pump` on wasm32), `StreamOpen`; `StreamSet`, `StreamCounter`, `StreamPermit`, `StreamRequest` |
| `stream::prefetch`, `stream::restart`, `stream::refill`, `stream::reclaim` | `AudioStreamPrefetch`, a resident first block; `RestartSignal`, `GraphStream`; refill budgets; `ReclaimDrainer` |
| `stream::diagnostics` | `AudioDiagnostics`, `AudioDiagnosticsSnapshot` (rejected voices, dropped commands, deadline misses, render time) |
| `voice::modulation`, `voice::effect_modulation`, `voice::sidechain` | `AudioModulator` (LFO, AHDSR, random, sidechain), `AudioModulationTarget`, `AudioModulationCombination`, `AudioLfoWaveform`, `MAX_MODULATORS`, the engine traits `ModulatorInternal` and `ModulationCombinationInternal`; effect-bound modulators; `SidechainInputs`, `SidechainBus` |
| `voice::oscillator`, `voice::granular`, `voice::time_stretch` | `AudioOscillatorOptions`, `Oscillator`; `AudioGranularOptions`, `AudioGrainEnvelope` and the grain engine; `AudioTimeStretchOptions`, `AudioTimeStretchQuality`, `PreparedTimeStretch` |
| `voice::routing`, `voice::preset`, `voice::group` | `VoiceSend`, `update_send`; `AudioPreset`, `AudioEffectPreset`, `EffectDefinition`; `GroupStart`, `MAX_GROUP_VOICES` |
| `voice::monitor` | `AudioVoiceMonitor`, `AudioVoiceMonitorInternal`, `AudioVoiceStatus`, `AudioVoiceMarker`, `VoiceContribution`; `delivery` (`DeliveryQueue`) and `timeline` |
| `drift` | `AudioInputDriftOptions`, `AudioInputDriftStatus`, `DriftMeter` |
| `engine` | The lookahead and window length of each `AudioTimeStretchQuality`, for the device and the C ABI |

## Key types

- `VoicePool`: when the active count reaches the limit, a voice that
  outranks the weakest one evicts it; otherwise the start fails with
  `AudioError::NoVoiceSlot`.
- `StreamingVoiceProducer`: the writer half of a voice's ring.
  `write_interleaved` writes the whole frames that fit, `flush` starts a
  generation and `finish` ends one after its queued frames drain.
- `StreamDriver`: opens up to its capacity of streams and reserves as
  many again for replacements, since a seek or loop change opens one
  while the old stream still plays.
- `AudioModulator`: a sample-rate control signal, one variant per
  source, that carries the `AudioModulationTarget` it drives and the
  `AudioModulationCombination` it combines by, as the C# records do; one
  bound to an effect is retired when that effect is removed or replaced.
- `GroupStart`: holds every member at its initial frame until all
  producers are primed; only the render thread opens it.

## Flow

The device admits a voice into the `VoicePool` and, for a streamed clip,
asks `StreamDriver::open` for a stream. The driver queues a prepared
request; the worker thread (or `pump` on wasm32) gives each open stream
one decode quantum per round, rotating which goes first, and writes PCM
into its producer. After a round that decodes nothing the worker waits
2 ms while a stream is open and 100 ms while none is; a request wakes
it at once. Each round also drains the reclaim queue, which frees
reclaimed objects while no renderer runs. On the render thread the
mixer reads the consumer,
runs time stretch, granular or oscillator sources, applies modulators
and sends, and meters the result into the `AudioVoiceMonitor`.

## Invariants and decisions

1. The render thread never spins or waits on a stream: a flush may make
   the producer spin briefly, never the consumer, and missing frames
   become silence counted by `underrun_frames`.
2. Streams, rings, restart caches and worker queues are charged to
   `AudioMemoryCategory::Streams`; processing state to `Dsp`.
3. A restart is acknowledged only after the worker has sought and
   flushed, so a stale reply never exposes an earlier playback's PCM.
4. Time stretch is prepared off the render thread, and native PCM
   enters it before playback-rate and device rate conversion, so those
   controls stay on the output clock.
5. Oscillator frequencies stay below the mixer Nyquist frequency;
   `AudioOscillatorOptions::validate` refuses others.
6. A script only reads an `AudioVoiceMonitor`. What the engine writes
   to it (meters, render progress, rebases, the marker writer and
   delivery routes) is on `AudioVoiceMonitorInternal`, which the
   `acacia-audio` script module does not export.

## Dependencies

- `acacia-audio-core`, `acacia-audio-clock` (`DspClock`, `AudioSendTap`,
  `Mailbox`), `acacia-audio-codec` (stream decoding),
  `acacia-audio-effects` (effect kinds and parameters),
  `acacia-audio-spatial` (`PreparedAttenuation`),
  `acacia-audio-capture-api` (`StreamTrace`, `DecisionTrace`);
  `rtrb`, `crossbeam-channel`, `glam`, `postcard`, `serde`.
- Dependents: `acacia-audio-source-graph`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-capture`,
  `acacia-audio-io`, `acacia-audio-event-model`, `acacia-audio-device`,
  `acacia-audio-event`, `acacia-audio-ffi`, `acacia-audio`.

## Features

- `test-support`: makes oscillator tables, grain and stream internals
  public; turned on by the `test-support` features of
  `acacia-audio-source-graph`, `acacia-audio-mixer`,
  `acacia-audio-capture`, `acacia-audio-io`, `acacia-audio-device`,
  `acacia-audio-event` and `acacia-audio`.
- `convolution`: counts a convolution impulse response in an
  `EffectDefinition`'s owned bytes; turned on by the mixer, device,
  event, ffi and `acacia-audio`.
- `wav`, `flac`, `mp3`: the matching `acacia-audio-codec` decoders for
  the stream tests; `wav` is turned on by the mixer, io, device, event,
  ffi and `acacia-audio`.

## Testing

- Unit tests in `src/tests/`, attached with `#[path]`: drift meters and
  options; streams (diagnostics, resize, restart and set memory, bursts,
  codec profiles, reconfiguration, the worker storage split, the worker's
  two waits, manual-clock refill on the reading thread, replay
  snapshots), and voices (pool,
  scoring, groups, granular density, pan and memory, modulation sources,
  validation and blocks, oscillator phase and band-limited tables,
  monitors, timeline slices and dropped markers, delivery batches, time
  stretch lookahead and state, loop markers), under
  `ThreadCountingAllocator`; `hound` and `tempfile` build WAV fixtures.
- Steps: `breadth.acacia-audio-voice.full`,
  and the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

