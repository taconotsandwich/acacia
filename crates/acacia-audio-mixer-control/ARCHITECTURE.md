# acacia-audio-mixer-control

The control-thread side of the mix: `AudioMixer<H>`, the ECS resource
games call to set bus and VCA levels, effect parameters, snapshots and
analysis taps, and engine crates call to change the bus structure. It
checks each request, sends it to the render thread as an `AudioCommand`,
and keeps a mirror of the mix to answer queries. Games reach it through
`acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioMixer<H>` and `MixerParts`, the memory, render resources,
  processor registry, banks, clock and command sink it is built from.
- Mirrors bus and VCA state (`BusInfo`, `VcaInfo`): volume, mute, solo,
  pause, sends, sidechains, effect slots and modulators.
- Owns effect slot control: `EffectControl`, `EffectParameters`,
  `AudioEffectLoadState`, effect handles, ordering, bypass, custom and native
  effects, and impulse-response loading for convolution reverbs.
- Owns bus presets (`PreparedPreset`) and mix snapshots, including the
  snapshot events the event runtime drives.
- Owns bus analysis and capture controls: spectrum, constant-Q, onset,
  loudness, envelope, PCM subscriptions, recordings and WAV captures.
- Owns automation of bus, send and effect parameters (`AutomationHost`),
  latency compensation settings, and the inspection records editors read.

## Layout

| Module | Responsibility |
|---|---|
| `control` | `AudioMixer`, `MixerParts`, `BusInfo`, `VcaInfo`; bus and VCA volume, mute, solo and pause queries and setters |
| `control::effect_control`, `control::handles`, `control::effects` | `EffectControl`, `EffectParameters`, `AudioEffectLoadState`; add, move, remove, bypass and cost queries by `AudioEffect`; slot replacement |
| `control::impulse_response`, `control::preset` | `PendingImpulse` and `update_impulse_responses` (`convolution`); `apply_preset` and its asset `loading` |
| `control::routing`, `control::modulation`, `control::automation` | Sends and `Sidechain` settings; bus modulators; bus automation |
| `control::snapshots`, `control::compensation` | Snapshot registration, activation (over the authored fades unless one is passed) and `update_snapshots`; `set_latency_compensation` |
| `control::spectrum`, `control::constant_q`, `control::onset`, `control::loudness`, `control::envelope` | Analysis taps per bus; spectrum, constant-Q and onset need `analysis` |
| `control::pcm`, `control::capture` | `subscribe_pcm`, `start_recording`, `reap_pcm`; WAV bus capture (`wav`) |
| `control::internal` | `AudioMixerInternal`: every call that takes a bus, VCA, effect or automation id, graph reset, bus inspection, snapshot events and updates, latency and sample rate, impulse response updates, PCM reaping, memory and render resources, and the bus structure edits, for engine crates |
| `preset`, `preset::assets` | `PreparedPreset`, `PlayPresetOptions`, `PresetPlayOptions`; `PendingAssets`, `PendingPresetLoad` (`convolution`) |
| `inspection` | `AudioBusInspection`, `AudioVcaInspection`, `AudioEffectInspection`, `AudioEffectParameterInspection`, `AudioVoiceInspection` |
| `fixture`, `test_effect`, `control::custom_effect_workload` | `MixerFixture`, a mixer without a device; a typed test effect; the custom effect workload (tests and `test-support`) |
| `engine` | `AutomationHost` and the curve scheduling the bus mixer shares with device voice state |

## Key types

- `AudioMixer<H: ControlHost>`: a setter checks its arguments, sends the
  command through the `CommandSink`, and only then updates the mirror,
  so a refused send leaves the mirror unchanged.
  `acacia-audio-device` names it `AudioMixer` over its `DeviceHost`.
- `MixerParts`: built by the device's `AudioState::mixer_parts`, or by
  `MixerFixture` in tests. Without live render resources, `new` derives
  them from the `AudioMixerSettings`.
- `EffectControl`: the mirror of one effect slot: kind, generation,
  latency, bypass, sidechain key, parameter table and values, and load
  state (`Ready`, `NeedsImpulse`, `Loading`, `Failed`).
- `PreparedPreset`: modulators, an effect chain, controls and sends for
  a bus or voice, validated against the slot limits before anything is
  sent.

## Flow

The device builds `MixerParts` and inserts the `AudioMixer` resource.
Game and engine calls go through `AudioMixer`, which validates, sends
an `AudioCommand` and mirrors the result. Each frame the device's systems
call `update_impulse_responses` to resolve impulse-response assets and
`reap_pcm` to drop subscriptions whose readers are gone; the event
runtime calls `update_snapshots` and drives snapshot events through
`AudioMixerInternal`. Editors read `AudioBusInspection` and the meters.

## Invariants and decisions

1. The render thread receives only prepared objects: effects, kernels
   and presets are built and sized on the control thread, and a custom
   effect is built with the live block size, channel count and rate.
2. Bus and VCA names, effect parameter tables, pending impulses and
   preset asset names are charged to `AudioMemoryCategory::Dsp`.
3. A convolution reverb without an impulse is held as `NeedsImpulse`; one
   whose asset is still loading is `Loading`, and a load failure is
   recorded on the slot as `Failed`.
4. Solo includes descendants, incoming paths and effect returns; other
   paths keep advancing, and mute and pause still apply.
5. Latency compensation aligns every route to one total delay; zero
   turns it off, and a chain over the budget bypasses compensation and
   reports `BudgetExceeded`.
6. A call that takes an id is `pub(crate)` on `AudioMixer` and reaches
   other engine crates only through `AudioMixerInternal`, which the
   `acacia-audio` script module does not export. Scripts use the handles
   of `acacia-audio-device` (`AudioBus`, `AudioVca`, and the methods it
   adds to `AudioEffect` and `AudioAutomation`), which call the same code.
7. Scripts never change the bus structure: no handle adds a slot, a send,
   a sidechain, a modulator or a snapshot; the mixer settings and the
   authoring tools own that structure.

## Dependencies

- Audio: `acacia-audio-core`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-dsp`, `acacia-audio-effects`,
  `acacia-audio-analysis`, `acacia-audio-spatial`, `acacia-audio-pcm`,
  `acacia-audio-voice`, `acacia-audio-source-graph`, `acacia-audio-mixer`,
  `acacia-audio-bank`.
- Engine: `acacia-core`, `acacia-ecs`, `acacia-loader`; `serde`,
  `crossbeam-channel`.
- Dependents: `acacia-audio-device`, `acacia-audio-event`,
  `acacia-audio-ffi`, `acacia-audio`, and optionally
  `acacia-audio-mixer-editor` and `acacia-audio-monitor-editor`; `acacia-audio-import` in tests.

## Features

- `wav`: bus capture to WAV; turned on by `acacia-audio-device` and
  `acacia-audio-ffi`.
- `convolution`: impulse-response loading and preset assets; turned on
  by the device and ffi crates.
- `analysis`: spectrum, constant-Q and onset taps; turned on by the
  device and ffi crates.
- `test-support`: makes the control modules public and adds the fixture
  and custom effect workload; turned on by the `test-support` features
  of `acacia-audio-device` and `acacia-audio-event`.
- `benchmarks`: needed, with `test-support`, by the
  `examples/custom_effect_meter.rs` measurement.

## Testing

- Unit tests in `src/tests/control/`: control and effect memory, bus
  state, routing, modulators, automation, latency compensation, presets
  and the assets they wait for, snapshot events, PCM reaping, custom
  effects, effect handles, impulse responses, loudness, the envelope,
  constant-Q and onset taps, onset memory, spectrum and bus captures,
  and the structure edits through `AudioMixerInternal`, under
  `ThreadCountingAllocator`. They build the mixer over
  `MixerFixture` and read the `AudioCommand`s it sends from the
  fixture's queue with `try_recv`: the mixer sends on the caller's
  thread, so a command that never comes fails the test instead of
  hanging it.
- Steps: `breadth.acacia-audio-mixer-control.full`,
  `formal.reachability.benchmark-workloads`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

