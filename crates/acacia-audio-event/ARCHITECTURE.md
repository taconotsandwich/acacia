# acacia-audio-event

The audio runtime as an engine plugin: `AudioPlugin` opens the output,
installs `Audio` (`engine::AudioState`), `AudioMixer` and the event runtime,
registers the audio asset loaders and schedules the per-frame systems;
`AudioEvents` plays authored events, music and game syncs on the game
thread; the `acacia.audio` inspection domain serves snapshots and live
edits. Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioPlugin` and `AudioPluginWithoutOutput`: the output runtime,
  its replacement and recovery, output device and mode switching
  (`switch_audio_output_device`, `switch_audio_output_mode`), and the ECS
  systems that drive the device state and mixer each frame.
- Owns `AudioEvents`, `EventInstance` and `EventState`: event creation,
  start, stop, key-off, pause, timeline position, programmer clips and
  notices, with one tick per instrument (single, multi, sequence,
  switch, playlist, scatterer, layered, spawn, dialogue, programmer,
  music switch).
- Owns game syncs: global and owner parameters (`AudioOwnerId`), state
  groups, bus bindings and meters, and snapshot events.
- Owns music scheduling on a segment's timeline, transitions, nested
  and referenced events, and bank residency for events.
- Owns scene integration: listener and source sync, room graphs and
  reverb zones, surfaces, reflections and physics geometry rays.
- Owns `AudioInspection`, `AudioLiveEdit`, `ScopedAudioEdit` and the
  `acacia.audio` inspection provider.

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `AudioPlugin`, `refresh_audio_mixer_state`, `stop_active_audio_voices`; `process` (the process-lifetime runtime), `output`, `output_mode`, `recovery`, `runtime` |
| `plugin::zone_overrides` | `ZoneOverrides::register`, run by `AudioPlugin`: the `AudioReverbSend` schema under the `acacia-audio-spatial` owner, kept in `AudioZoneBindings` |
| `plugin::mix`, `plugin::mixer_settings`, `plugin::sync`, `plugin::source_start`, `plugin::spawn` | Mix and settings systems; bus bindings; component sync; source starts; `AudioSpawnOptions`, `spawn_2d` and `spawn_3d` |
| `plugin::spatial`, `plugin::spatial_systems`, `plugin::listener_sync`, `plugin::reflect`, `plugin::geometry` | Rooms, reverb zones and surfaces; source spatial updates; listeners; reflection settings; physics rays (`physics-2d`, `physics-3d`) |
| `event::runtime`, `event::instance`, `event::tick`, `event::update` | `AudioEvents`, `AudioEventPlayOptions`; `EventInstance`, `EventState`; per-instrument ticks; update |
| `event::script_instance`, `event::script_audio`, `event::script_callbacks`, `engine` (`native-scripts`) | `AudioEventInstance`; `AudioEventScriptExt`, `AudioModulationScriptExt` (an `AudioModulation`'s definition, restart and release on its owner), `AudioMarker`, `AudioEventStopped`; `AudioSubscription`, the registrations and `audio_script_callbacks`; `Sealed` |
| `event::script_clock`, `event::script_sync`, `event::script_source` (`native-scripts`) | `AudioClockScriptExt` (tempo, meter, grids, schedules); `AudioSyncScriptExt` (owners, state groups, bus bindings); `AudioSourceScriptExt` and `AudioSpawnScriptExt` (play through a source component, spawn one) |
| `event::parameters`, `event::globals`, `event::layers` | `GameSyncs`, owners, state groups, bus bindings and meters; global parameters; layer control |
| `event::music`, `event::transition_runtime`, `event::nested`, `event::reference`, `event::residency` | Music cursors, jumps and switches; transitions; child events; cycle refusal; bank retention |
| `event::snapshot_runtime`, `event::concurrency_runtime`, `event::ducking`, `event::routing`, `event::listeners` | Snapshot events; owners and concurrency; ducking; routes; listener selection |
| `event::systems`, `event::forward` | `audio_event_update`, `audio_snapshot_update`, `audio_concurrency_flush`; each notice kind sent as its own event and published to the `EngineEventQueue` |
| `inspection`, `live_update`, `session` | `AudioInspection` and its parts, `inspection::provider` (`AudioInspectionError`); `AudioLiveEdit`, `AudioLiveContext`, `AudioLiveCaptureHost`; platform session notices |
| `workloads`, `codec_seek_workload` | Benchmark workloads (`benchmarks`, `wav`, `flac`) |

## Key types

- `AudioPlugin`: shares one process-lifetime output runtime across app rebuilds;
  `AudioPlugin::without_output` gives an application-owned manual-output runtime.
- `AudioEvents`: built over one `AudioState` and sharing its concurrency
  state; `update` asserts it runs with that state and resolves clips,
  events and snapshots through the banks before the asset server.
- `AudioEventInstance` (`native-scripts`): the Rust script handle, `Copy` data of an event id and
  the scope of its `AudioEvents`, made by the sealed `AudioEventScriptExt` of `Audio`.
- `AudioInspection`: an owned control-thread view; controls are the last
  accepted values, and meters and playheads are separate render-thread
  observations.
- `ScopedAudioEdit`: an `AudioLiveEdit` guarded by an `audio_runtime_id`; an
  edit aimed at a superseded runtime fails with `STALE_AUDIO_RUNTIME_PREFIX`.

## Flow

Building the plugin registers the loaders (events, snapshots, source graphs,
the event-model documents and each enabled codec), opens or reuses the output
runtime through `acacia-audio-io`, builds `Audio` from it, then adds
`AudioMixer`, `BeatClock` and `AudioEvents`. Early update calls script
callbacks (`native-scripts`), watches sessions, devices and input, applies
output switches and updates impulse responses and PCM reaping; update runs
`audio_event_update` and forwards notices; late update flushes concurrency,
updates snapshots and drains reclaims. The spatial systems build `RoomGraph2D`
or `RoomGraph3D`, compile reverb zones with `compile_audio_reverb_zones` and
hand paths to the device.

## Invariants and decisions

1. Events, music and game syncs run on the game thread only. Their
   loaders decode the `acacia-binary` value form the importers emit;
   TOML never enters the crate.
2. An event retains its whole bank dependency closure before
   concurrency admits it, and never nests under itself.
3. A parent event ends only after its last retiring child is gone.
4. A rebuild with the same memory owner reuses the process runtime,
   attaches its render waker to the replacement command queue and
   resets its graph; another owner's runtime is retired first.
5. A device switch keeps live voices, taps, effects, mixer settings and
   the clock; when the device cannot open, the previous output keeps
   running.
6. Listener and modulator-control changes that meet a full command queue
   are retried per voice during update.
7. Capturing an inspection consumes no notices.
8. A cloned audio source starts without the original's voices.
9. Only `AudioEventInstance::release` gives a script's instance back;
   a handle of another `AudioEvents`, told by its scope, names no event.
10. A script registers a method once per notice kind as a `BoundCallback`
    that `AudioEvents` keeps; the next early update calls the queued notices
    in the order raised, holding no borrow of `AudioEvents`. A release ends a
    registration at once; an engine release and a destroyed script instance
    end theirs after that early update's calls.

## Dependencies

- Audio: `acacia-audio-core`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-codec`, `acacia-audio-effects`,
  `acacia-audio-spatial`, `acacia-audio-analysis`, `acacia-audio-pcm`,
  `acacia-audio-voice`, `acacia-audio-source-graph`, `acacia-audio-midi`,
  `acacia-audio-mixer`, `acacia-audio-mixer-control`, `acacia-audio-io`,
  `acacia-audio-event-model`, `acacia-audio-bank`, `acacia-audio-device`.
- Engine: `acacia-app`, `acacia-core`, `acacia-ecs`, `acacia-events`,
  `acacia-inspection`, `acacia-loader`, `acacia-binary`, `acacia-zone`,
  `acacia-node` (dimension features, `native-scripts`), `acacia-physics2d` and
  `acacia-physics3d` (physics features), `acacia-script-host`
  (`native-scripts`); `cpal`, with `js-sys`, `web-sys`, `wasm-bindgen`
  and `wasm-bindgen-futures` on wasm32; `glam`, `serde`, `serde_json`,
  `uuid`, `crossbeam-channel`, `thiserror`, `hound` (`wav`).
- Dependents: `acacia-audio`, `acacia-audio-ffi`; `acacia-audio-import` in tests.

## Features

- Codecs (`vorbis`, `wav`, `flac`, `mp3`, `opus`, `qoa`): forwarded to
  `acacia-audio-codec`; the plugin registers the matching loaders.
- `convolution`, `analysis`, `hrtf`, `authoring`, `graph-authoring`,
  `dimension-2d`, `dimension-3d`: forwarded to the device, mixer and
  other audio crates; `physics-2d` and `physics-3d` add geometry rays.
- `jack`, `pipewire`, `pulseaudio`: forwarded to the device, mixer and
  the matching `cpal` hosts; `asio`, `web-worklet`, `server`: forwarded
  to the device and mixer.
- `script-bridge`: state for `acacia-audio-ffi`; `native-scripts`: the
  Rust script API of events and `engine` (`acacia/script`);
  `test-support`: cross-crate test internals; `benchmarks`: `codec_seek`.
- `acacia-audio` forwards all features except `benchmarks`;
  `acacia-audio-ffi` enables `script-bridge`, codecs, `convolution`,
  `analysis`, and the physics and dimension features.

## Testing

- Unit tests in `src/tests/` (events, parity, plugin, output, mixer,
  inspection, live updates, command capture, banks, clock) under
  `ThreadCountingAllocator`, with `proptest` and `insta`.
- Benches: `benches/playback_rate.rs`, `benches/source_graph.rs`,
  `benches/time_stretch.rs`, `benches/midi_sampler.rs`, with
  `benches/support/realtime.rs`; `examples/realtime.rs`, `examples/codec_seek.rs`.
- Steps: `breadth.acacia-audio-event.full`, `quality.audio-parity`, `isolation.audio-backend-tests-check`, `formal.reachability.benchmark-workloads`, and `isolation.audio-{default,2d,3d,ffi,wasm}-lint`.

## Entry points

- `AudioPlugin`, registering the `acacia.audio` inspection provider (`audio_inspection_provider`).
