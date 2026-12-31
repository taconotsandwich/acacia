# acacia-audio-device

The control-thread audio state: `Audio` (the script-facing ECS resource)
and `engine::AudioState` (the engine-side state behind it) that start and
steer voices, own the output device and its secondary outputs, track
sources, rooms and geometry, admit voices through concurrency groups, and
capture commands for replay. It is also the `ControlHost` (`DeviceHost`)
the rest of the audio crates are instantiated with. Games reach it through
`acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `AudioState`: the command sender, `VoicePool`, tracked voices
  (`TrackedVoice`), banks, processors, the `StreamDriver`, reverb sends,
  spatializers and per-domain lane state.
- Owns playback control: `play`, streamed/live/oscillator/granular/MIDI
  voices, stop/pause/seek/loops, volume/rate/pan/placement, effect param
  and modulator controls, automation, time stretch and tape speed.
- Owns the script handles over it: `AudioVoice`, `AudioBus`, `AudioVca`.
- Owns the output: device and mode switching, manual rendering, haptic
  motors, audio objects, soundfield output and secondary outputs.
- Owns source tracking (`AudioSourceTracking`, `AudioSourceKey`), source
  poses and velocities, listener occlusion, geometry occlusion queries,
  room paths and reflections.
- Owns concurrency groups, ducking and the notice events (`event`).
- Owns command capture and replay (`AudioCommandCapture`,
  `AudioCommandReplay`) and the `Recorded*` aliases over `DeviceHost`.
- Defines `DeviceHost` and the aliases bound to it: `AudioMixer`,
  `AudioBanks`, `AudioProcessors`, `AudioSourceGraphDefinition`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `engine`, `control_host` | `DeviceHost`, `engine::AudioState`, `engine::PlayOn` (what an `AudioPlayable` starts), `engine::voice_handle`, `engine::bus_handle`, `engine::sources` (stop, pause and resume a tracked source) and host-bound aliases; re-exports |
| `handles`, `engine::access` | One module per handle: `voice`, `voice_sources`, `bus`, `vca`, and the extension traits in `mixer`, `effect`, `automation`, `bank`, `input` and `pcm`; how a script call borrows `AudioState` and `AudioMixer` and makes the script handle of a loaded asset (`native-scripts`) |
| `state` | `Audio` (`state::audio`), `AudioState`, `TrackedVoice`, `AudioLaneStates`; `try_send`, `mixer_parts`, runtime install and replacement |
| `state::play`, `state::playback`, `state::playhead` | `play`, voice controls and queries (`prepare`, `group`, `transition`, `command`); seek and loops |
| `state::effects`, `state::preset`, `state::modulation`, `state::routing`, `state::automation` | Voice effect chains and impulse responses; voice presets; modulators; sends; `AutomationHost` for voices |
| `state::source_graph`, `state::oscillator`, `state::granular`, `state::midi`, `state::time_stretch`, `state::tape` | Per-source controls |
| `state::spatial`, `state::listeners`, `state::geometry`, `state::reflect`, `state::reverb_sends`, `state::spatializers`, `state::ambisonics` | Cones, occlusion, room paths (`spatial::rooms`), physics ray occlusion, reflections, `AudioReverbSendState`, named spatializers |
| `state::source_tracking`, `state::source_pose`, `state::source_velocity` | Entity-to-voice tracking, poses, `AudioSourceVelocityCache` |
| `state::output`, `state::session` | Device and mode switching, `render`; `haptics`, `objects`, `soundfield`, `secondary`; the platform session |
| `state::stream`, `state::pcm`, `state::delivery`, `state::command_sink` | Streamed and live voices, `MonitorHost`; PCM taps and recordings; deliveries; `ScheduleHost`, `MidiHost` |
| `state::internal` | `AudioStateInternal`: what `acacia-audio-event` and `acacia-audio-ffi` call |
| `event` | `concurrency` (`Concurrency`, `AudioConcurrencyDecision`), `ducking`, `notices` (the notice event types, `PendingNotice`, `Notices`, `EngineQueueNotice`) |
| `command_capture` | `AudioCommandCapture`, `AudioCommandReplay`, the `Recorded*` aliases |
| `mixer`, `plugin::mixer_settings` | Per-frame mixer systems; applying mixer settings and concurrency groups from config |
| `processor`, `source_graph`, `pcm` | `AudioProcessorRegistry`; `SourceGraphLoader`, `AudioPlayable`; PCM tests |

## Key types

- `Audio` / `engine::AudioState`: `Audio` is the script-facing world
  resource with zero public fields; `AudioState` (`of` / `of_mut` /
  `into_audio`) is built by `acacia-audio-event` from an output runtime
  (`from_runtime`), or with `new` over a plain channel. `try_send`
  returns a refused command with its payload intact.
- `DeviceHost`: the `ControlHost` whose `State` is `AudioState`.
  `AudioState` also implements `ScheduleHost`, `SpatializerHost`,
  `MidiHost` and `AutomationHost`; `Audio` implements `MonitorHost`.
- `AudioVoice`, `AudioBus`, `AudioVca`: `Copy` ids whose methods take the
  `ScriptCtx`, borrow the resource for one call and run the `AudioState`
  or `AudioMixerInternal` code engine systems call. Each claims its access
  (`CallAccess`): `AudioVoice` that of `Audio`, the others `AudioMixer` too.
- `AudioPlayable`: the sealed trait `play` accepts: `AudioClip`,
  `AudioSourceGraph`, or an `Arc` of either.
- `Concurrency`: group limits, admissions, steals and the
  `AudioConcurrencyDecision` events. Each notice kind is its own ECS event
  type (`AudioMarkerNotice`, `AudioBeatEvent` and the rest), registered by
  `register_notice_events`; `Notices` queues the playback and clock kinds
  as `PendingNotice`; `EngineQueueNotice` publishes a kind to C#.
- `AudioCommandReplay`: renders a captured log offline and reads back
  its PCM, recordings and analysis taps.

## Flow

`acacia-audio-event` opens the output runtime, builds `AudioState` from
it and inserts it with an `AudioMixer` built from `mixer_parts`. A
`play` reserves storage, prepares the voice on the control thread,
admits it through concurrency and the `VoicePool`, and sends the start
command. Each frame the event plugin's systems drive `AudioState`
through `AudioStateInternal`: stream pumping on wasm32, spatial paths and
rays, outputs and their requests, impulse responses and PCM reaping.

## Invariants and decisions

1. A refused start rolls back its voice allocation and leaves tracking
   unchanged; storage is reserved before the command is sent.
2. Banks and sample budgets survive a runtime replacement; voices, sources,
   reverb sends and pending output requests do not, and concurrency time rebases.
3. A device switch or output loss keeps live voices and mixer state;
   native loss retries the selected device, then the host default.
4. A secondary output reads one bus through a PCM subscription and
   never reaches into the main stream, so its failure costs the main
   output nothing.
5. Room paths and reflections send no command when nothing changed;
   a full queue keeps the old value and retries next update.
6. Haptic motors are driven only from the main thread from levels the
   audio thread publishes through atomics.
7. A concurrency group with members playing refuses removal and change
   on reapplied mixer settings, and keeps its settings until they finish.
8. Dropping `AudioState` retires command capture, its generation and monitors.
9. `Audio` has no call that takes a voice, effect or automation id: a
   script has the handle, engine code goes through `AudioState`.

## Dependencies

- Audio: `acacia-audio-core`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-codec`, `acacia-audio-dsp`,
  `acacia-audio-effects`, `acacia-audio-spatial`, `acacia-audio-analysis`,
  `acacia-audio-pcm`, `acacia-audio-voice`, `acacia-audio-source-graph`,
  `acacia-audio-midi`, `acacia-audio-midi-io`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-capture`, `acacia-audio-io`,
  `acacia-audio-event-model`, `acacia-audio-bank`.
- Engine: `acacia-core`, `acacia-ecs`, `acacia-events`, `acacia-loader`,
  `acacia-binary`, `acacia-graph` (`graph-authoring`), `acacia-script-host`
  (`native-scripts`); `cpal` (not wasm32), `glam`, `serde_json`, `crossbeam-channel`.
- Dependents: `acacia-audio-event`, `acacia-audio-ffi`, `acacia-audio`;
  optionally `acacia-audio-session-editor`; `acacia-audio-import` in tests.

## Features

- `wav`, `convolution`, `analysis`, `hrtf`, `authoring`,
  `graph-authoring`, `physics-2d`, `physics-3d`, `dimension-2d`,
  `dimension-3d`: forwarded to the audio crates below; `physics-2d` and
  `physics-3d` add geometry occlusion queries.
- `vorbis`, `flac`, `mp3`, `opus`, `qoa`: forwarded to `acacia-audio-codec`.
- `asio`, `jack`, `pipewire`, `pulseaudio`, `web-worklet`: forwarded to
  `acacia-audio-io`; `server` to `acacia-audio-mixer`.
- `script-bridge`: the state the `acacia-audio-ffi` exports read;
  `native-scripts`: the script calls of the handles; `test-support`: state internals.
- `acacia-audio-event` turns on every feature except the codec ones;
  `acacia-audio-ffi` turns on `wav`, `convolution`, `analysis` and the
  dimension features; `acacia-audio` turns on `script-bridge`.

## Testing

- Unit tests in `src/tests/` under `ThreadCountingAllocator`: state and
  playback, script handles, voices, presets, effects, automation, streams
  (`src/tests/stream/`), command capture (`src/tests/command_capture/`),
  source graphs, spatial, geometry, outputs, soundfields, analysis, input,
  MIDI and PCM. Fixtures in `src/tests/source_graph_authoring/` use
  `AUDIO_GRAPH_DOMAIN_VERSION` to match the compiler's document version.
- Steps: `breadth.acacia-audio-device.full`, `isolation.audio-backend-tests-check`, `formal.reachability.benchmark-workloads`, and `isolation.audio-{default,2d,3d,ffi,wasm}-lint`.

## Entry points

- `SourceGraphLoader`, the `.acaciadata` source graph loader rehosted on `DeviceHost`.
