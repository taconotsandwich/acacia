# acacia-audio-mixer

The render engine: `MixerEngine` applies `AudioCommand`s and renders
voices through the bus graph into the output, with the mix machinery
around it, plus the audio configuration, output backends, native
processor plugins and the audio source components. Games reach it
through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `MixerEngine`, the render-thread state: voice tables, the
  `BusGraph`, listeners, reverb sends, reflections, transitions and the
  reclaim queue.
- Owns `AudioCommand` and its groups (`MixCommand`, `SpatialCommand`,
  `OutputCommand`, `ReflectCommand`) and the senders that carry them.
- Owns the mix: buses with `EffectChain`s, sends, VCAs, sidechain
  ducking, additive solo, HDR windows, snapshots, automation, voice
  virtualization and latency compensation.
- Owns `AudioMixerSettings` and `AudioBusConfig`, their table form and edit schema,
  and the output schema (`AudioHdrConfig`, `SecondaryOutputConfig`,
  `AudioObjectConfig`, `AmbisonicOrder`).
- Owns output backend selection (`AudioBackend`) over `cpal`, the ASIO
  host, the text form of device ids, `AudioOutputMode`, stream buffering
  and microphone ring types.
- Owns `AudioProcessorRegistry` and native `AudioPlugin` loading through
  `acacia-audio-plugin-api`.
- Owns the `AudioSource2D` and `AudioSource3D` components and their node
  descriptors (dimension features).

## Layout

| Module | Responsibility |
|---|---|
| `mixer::state` | `MixerEngine`; `render` (chunked rendering), `commands`, `virtualization`, `transitions`, `groups`, `effects`, `reverb_zones`, `checkpoint`, `delivery`, `playhead`, `stop`, `scratch` |
| `mixer::graph`, `mixer::topology`, `mixer::bus` | `BusGraph`, `Vca`, meters (`BusMeterSnapshot`), `hdr` (`HdrWindows`, `HdrMeter`); `GraphLayout`, `BusRoute`; `Bus` |
| `mixer::compensation`, `mixer::sidechain`, `mixer::solo`, `mixer::ducking` | `LatencyCompensation` and its detector; `SidechainHistory`; solo routing masks; duck envelopes |
| `mixer::snapshots`, `mixer::snapshot_ramp`, `mixer::reverb_telemetry` | `Snapshots`, `SnapshotActivation`; `SnapshotRamp`, `SnapshotMix`; `ReverbSendTelemetry` |
| `mixer::voice_table`, `mixer::reclaim`, `mixer::runtime_update`, `mixer::control`, `mixer::profile` | `VoiceTable`, `ScheduledTable`; `Reclaim`, `ReclaimSender`, `ReclaimReceiver`; `RuntimeUpdate`, `RuntimeMailbox`; `RenderResources`; `BusCpuCost` |
| `mixer::capture` | `CaptureTap`, `AudioCaptureOptions`, `AudioCaptureStatus`: a bus captured to WAV by a writer thread (`wav`) |
| `command`, `state` | `AudioCommand`, `VoiceStart`, `VoiceGroup`, `DuckingRamp`, `VoiceTransition`; `AudioCommandSender`, `RuntimeAudioCommand`, `CommandSink`, `AudioPlayOptions`, `AudioPlacement`, `PreparedLayout` |
| `event` | Mix data events use: `AudioEventParameterInfo`, `AudioSnapshot`, `blend`, `Automation`, `AudioConcurrencySettings`, `AudioConcurrencyDucking`, `VirtualSettings`, `AudioBusBindings`, `AudioBusMeter`, `AudioTransitionPhase` |
| `effects::chain`, `preset`, `processor_snapshot` | `EffectChain` (order, parameters, preparation, impulse responses); bus and effect presets; `BorrowedSnapshot` |
| `processor` | `AudioProcessorRegistry`, `AudioProcessors`, `AudioProcessorId`, `AudioProcessor`, `AudioPlugin`; `plugin::native` loads libraries |
| `config`, `schema`, `hdr_inspection` | `AudioMixerSettings`, `AudioBusConfig`, `BusSend`, `SidechainDuck`, `OutputSelectionError`, `table`, `mixer_schema`, `output_schema`; `AudioHdrConfig`, `SecondaryOutputConfig`, `AudioObjectConfig`; `BusHdrInspection` |
| `backend`, `buffering`, `output_mode`, `input` | `AudioBackend`, `AudioBackendInfo`, `AudioBackendError`, `host_for`, `device_id` (`parse`, `format`), `phase` (`PhaseLoadError` on Apple), `asio` (Windows: `host`, `session` for the shared driver, `realtime` for its callback, `driver` over `azo`); `AudioStreamBuffering`; `AudioOutputMode`; `CaptureWriter`, `CaptureReader`, `AudioInputOptions`, input processing |
| `channels`, `spatial`, `graph_runtime` | `PreparedAmbisonic` soundfield decoding; `SpatialVoiceState`; `instantiate_source_graph` |
| `engine`, `components`, `node_descriptors` | Backends, their ids and snapshot decoding for engine crates; `AudioSourceSettings`, `AudioSource2D` and `AudioSource3D` (accessors that refuse what a voice cannot play), `AudioSourceComponent` (their settings, for engine crates); descriptor registration (dimension features) |

## Key types

- `MixerEngine`: `prepare_render` allocates every callback buffer for an
  accepted shape; `render` splits a callback into chunks at
  `max_frames` and at scheduled starts, stops, transitions and transport
  changes, and records its wall time in the diagnostics.
- `AudioCommand`: one control-thread request; `Captured` wraps one for
  command capture. `AudioCommandSender` sends through a channel or a
  `RuntimeSender` ring.
- `BusGraph`: buses in processing order with their routes, sends and
  VCAs; a `RuntimeUpdate` swaps graph and receiver through a `Mailbox`.
- `AudioProcessorRegistry<H>`: named effect and spatializer factories.
  `load_plugin` publishes a library's factories together;
  `unload_plugin` refuses while an instance, prepared command or lease
  remains.

## Flow

The device builds commands and sends them through its
`AudioCommandSender`; `CommandSink` forwards clock deadline updates the
same way. Each callback, `render` retries pending reclaims, stamps the
command position, then per chunk dispatches commands and scheduled
voices, picks physical voices, renders sources (clips, streams, graphs,
MIDI, oscillators, granular) through spatialization into buses, runs
effect chains, sends, HDR, sidechains and compensation down the graph,
and writes the output. A graph's `MixerGraphClip` renders up to 64 frames of
a buffered clip ahead but moves its voice only past the frames taken. The
reclaim queue drops retired objects off the audio thread.

## Invariants and decisions

1. The render thread never allocates or blocks: buffers are prepared
   with `prepare_render`, physical-voice arbitration uses fixed storage
   and a slot tie-break, and objects leave through `Reclaim`.
2. Render storage is charged to `AudioMemoryCategory::Dsp`, bus
   captures to `Recording`, and microphone rings to `Streams` when games
   can subscribe to them and to `Analysis` otherwise.
3. Rendering is independent of callback size: chunks split at every
   scheduled sample, and HDR levels move per fixed hop in closed form.
4. Solo is additive: unselected paths keep processing for sidechains,
   meters and effect tails but never reach the solo output.
5. Latency compensation uses a fixed total frame budget, so output timing
   does not depend on which voices are playing.
6. Native plugins load only off wasm32, through `acacia-dylib`; loading
   runs library initializers and is `unsafe`.
7. A real-time bus capture drops and counts frames when its ring is full;
   only manual rendering waits for the writer.
8. One ASIO driver is loaded at a time, and its input and output streams
   share it. Its callback only tries locks, and plays silence on a miss.
9. A device id starts with the `AudioBackend` name; `device_id` alone
   turns it into the id `cpal` uses. The project spatializer is `panning` or
   `hrtf`; one a plugin registers is chosen on the running device.

## Dependencies

- Audio: `acacia-audio-core`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-codec`, `acacia-audio-dsp`,
  `acacia-audio-effects`, `acacia-audio-spatial`, `acacia-audio-midi`,
  `acacia-audio-analysis`, `acacia-audio-pcm`, `acacia-audio-voice`,
  `acacia-audio-source-graph`, `acacia-audio-plugin-api`.
- Engine: `acacia-app`, `acacia-ecs`, `acacia-core`, `acacia-binary`,
  `acacia-loader`, `acacia-dylib` (not wasm32), `acacia-node` and
  `acacia-api-desc` (dimension features); `cpal`, `objc2` (Apple),
  `rtrb`, `crossbeam-channel`, `bitflags`, `glam`, `serde`,
  `serde_json`, `postcard`, `thiserror`, `azo` (Windows, `asio`).
- Dependents: `acacia-audio-capture`, `acacia-audio-io`,
  `acacia-audio-event-model`, `acacia-audio-bank`,
  `acacia-audio-mixer-control`, `acacia-audio-device`,
  `acacia-audio-event`, `acacia-audio-import`, `acacia-audio-ffi`,
  `acacia-audio`, `acacia-runtime`, and the audio editor crates.

## Features

- `wav`: bus capture and `AudioCaptureOptions`; `hrtf`: the HRTF
  spatializer; `convolution`: convolution reverb in effect chains;
  `authoring`: the settings edit schemas `mixer_schema` and `output_schema`.
- `analysis`, `vorbis`, `flac`, `mp3`, `opus`, `qoa`, `graph-authoring`,
  `physics-2d`, `physics-3d`: forwarded to the audio crates below.
- `asio`: the ASIO host; `jack`, `pipewire`, `pulseaudio`: the matching
  `cpal` hosts; turned on by `acacia-audio-io` and `acacia-audio-event`.
- `dimension-2d`, `dimension-3d`: source components and node descriptors.
- `web-worklet`, `server`: carry no code here; `acacia-audio-io`,
  `acacia-audio-device` and `acacia-audio-event` forward them.
- `test-support`: makes engine internals public; turned on by the
  `test-support` features of the capture, io, mixer-control, device,
  event and ffi crates.

## Testing

- Unit tests in `src/tests/` run under `ThreadCountingAllocator`, with
  `proptest` and `insta`: analysis, backend (ASIO on a fake driver),
  commands, components, config schemas, effect chains, event ducking,
  parameters and snapshots, input rings, mixer buses, topology, snapshot
  ramps, captures, compensation, graph memory and clips, mixer state (command
  limits, reclaims, bus presets, HDR windows, reverb zones, tape progress,
  time stretch), spatial rendering, streams and voices;
  `benches/constant_q.rs` (`analysis`, `test-support`).
- Steps: `breadth.acacia-audio-mixer.full`, `isolation.audio-backend-tests-check`, `formal.reachability.benchmark-workloads`, and `isolation.audio-{default,2d,3d,ffi,wasm}-lint`.

## Entry points
