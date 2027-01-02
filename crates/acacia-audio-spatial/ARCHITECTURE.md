# acacia-audio-spatial

Where a sound is heard from: listeners, distance attenuation, cones,
Doppler, panning and HRTF spatializers, speaker layouts, occlusion,
rooms and portals, early reflections and zone-driven reverb sends. Games
reach it through `acacia-audio`; the device and the event plugin feed it
scene data.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the listener model: `ListenerSet` with `MAX_LISTENERS` slots,
  `AudioListenerSelection` masks, `AudioListenerBlend` and `ListenerZoneFilter`.
- Owns per-voice spatial parameters (`SpatialParams`, `AudioAttenuation`,
  `AudioCone`, `AudioOcclusion`) and the math that turns them into
  gain, pan and pitch.
- Owns the spatializers: `AudioSpatializer`, the name a voice, event or
  mixer selects one by; constant-power panning, the measured
  `MeasuredHrtf` (with `hrtf`) and the `SpeakerPanner` for speaker
  layouts.
- Owns the room model: `AudioRoom`, `AudioPortal`, the room graph, routes
  through portals, image-source reflections and multi-position emitters,
  published to the audio thread as `VoicePaths`.
- Owns zone reverb sends: `AudioReverbSend` overrides, their compiled
  `PreparedAudioReverbZones` snapshot and the per-block `ZoneMix`.

## Layout

| Module | Responsibility |
|---|---|
| `schema` | Scene components: `AudioListener2D`, `AudioListener3D`, `AudioRoom`, `AudioPortal`, `AudioDiffractionSettings`, `AudioSurface`, `AudioSurfaceMaterial`, `AudioReflectSettings`, `MultiPositionEmitter`, `MultiPositionMode` |
| `spatial::listeners` | `AudioListener`, `ListenerSet`, `AudioListenerSelection`, `AudioListenerBlend`, `ListenerZoneFilter`, `ListenerMix`, `listener_gain`; `descriptors` |
| `spatial::attenuation`, `spatial::cone`, `spatial::doppler`, `spatial::panning` | `AudioAttenuation`, `AudioAttenuationMode` (including a custom curve); `AudioCone`; `doppler_pitch`; `constant_power_pan`, `compute_pan_angle` |
| `spatial::spatializer` | `AudioSpatializer`: `PANNING`, `HRTF` or the name a plugin registers |
| `spatial::hrtf` | `BuiltInSpatializer` (the two the engine has), `HrtfSpatializer`, `PanningSpatializer`, `build`; `HrtfDataset`, `HrtfMeasurement`, `MeasuredHrtf` (`hrtf`) |
| `spatial::speakers`, `spatial::speaker_output` | `SpeakerPanner` over a layout's speaker triangles and pairs; `SpeakerOutput` with LFE and stereo mixdown matrices |
| `spatial::occlusion` | `AudioOcclusion`, `OcclusionFilter`, `RecordedOcclusionFilter` |
| `spatial::renderers` | `PreparedSpatializers` (one history per listener slot), `prepare_renderers` |
| `spatial::rooms` | `RoomGraph` over `Space2D` or `Space3D`, `RoomPortalInfo`; `route` (`RoomRoute`), `reflections`, `emitters`, `descriptors` (dimension features) |
| `spatial::paths` | `VoicePath`, `VoiceTap`, `VoicePaths`, `accumulate` |
| `reverb_send`, `reverb_snapshot`, `reverb_inspect` | `AudioReverbSend`, `AudioZoneBindings`, `MAX_REVERB_BUSES`; `compile_audio_reverb_zones`, `PreparedAudioReverbZones`, `RecordedAudioReverbZones`, `ZoneMix`; `ListenerReverbInspection` |
| `geometry`, `ambisonic` | `AudioGeometryOcclusion`, `AudioGeometryOcclusionState`, `AudioGeometryDimension`; `AudioAmbisonicOptions`, `AudioAmbisonicSpace` |
| `spatial_params`, `spatial::prepared_attenuation` | `SpatialParams`, `PreparedSpatialParams`; `PreparedAttenuation`, attenuation admitted into reserved storage |
| `engine`, `DiffractionInternal` | For engine crates: the obstruction of a diffraction angle, the definition inside an `AudioSurfaceMaterial`, the reflect settings document, normalized ambisonic options, `attenuation_gain`, `cone_gain` |

## Key types

- `ListenerSet`: eight fixed slots, starting with listener zero at the
  origin. A voice's `AudioListenerSelection` mask picks slots; each listener
  is spatialized on its own, then weighted and summed.
- `AudioListener2D`, `AudioListener3D`, `AudioRoom`, `AudioPortal` and
  `MultiPositionEmitter` keep their fields private. A setter refuses a bad
  value with `AudioError::InvalidParameter` and keeps the one before; what
  takes two fields, such as a portal between different rooms, is in
  `validate`.
- `HrtfSpatializer`: the render-thread trait every spatializer
  implements; its `latency_frames` stays constant across direction
  changes.
- `RoomGraph<S: RoomSpace>`: which room holds a point and how sound
  reaches another room through portals; rebuilt per dimension from scene
  components on the main thread each update.
- `VoicePaths`: one optional `VoicePath` per listener slot; `None` means
  the listener hears the voice directly.
- `PreparedAudioReverbZones`: an immutable snapshot of soft zone sends
  and room sends; `mix` evaluates every enabled listener into a `ZoneMix`
  of per-listener, per-bus levels.

## Flow

On the main thread the event plugin
(`crates/acacia-audio-event/src/plugin/spatial/rooms.rs`) builds a
`RoomGraph2D` or `RoomGraph3D` from rooms and portals, and compiles zone
overrides into a `PreparedAudioReverbZones` with
`compile_audio_reverb_zones`. The device
(`crates/acacia-audio-device/src/state/spatial/rooms.rs`) turns the graph
into `VoicePaths` for each voice. On the render thread the mixer applies
attenuation, cone, occlusion and the voice's paths per listener, runs the
voice's spatializer, and mixes the reverb sends from `ZoneMix`.

## Invariants and decisions

1. The room graph and its searches stay on the main thread; only
   `VoicePaths` values reach the audio thread.
2. Spatializers, renderer histories, speaker matrices and prepared
   attenuation reserve their bytes under `AudioMemoryCategory::Dsp`
   before they reach render storage.
3. HRTF uses the KEMAR set in `data/kemar.bin`, resampled from 44100 Hz
   when needed and shared per sample rate through `AudioMemory`. Without
   `hrtf`, asking for `AudioSpatializer::HRTF` is an error.
4. At most `MAX_REVERB_BUSES` reverb buses are active at once; a compile
   that would need more fails. `mix` allocates nothing.
5. Reflections follow the zone shape: 3D reflects off `Box` zones to
   several orders, 2D off `Rect` lattices and first-order `Polygon`
   edges; round shapes and 3D `ConvexHull` produce none.
6. `doppler_pitch` clamps the pitch multiplier to 0.5 to 2.0.
7. Cone angles and diffraction angles are radians, in memory and in files.

## Dependencies

- `acacia-audio-core` (memory, layouts, ids), `acacia-audio-effects`
  (`AudioProcessorSnapshotError`), `acacia-zone` (zone geometry, `ZoneLayerMask`),
  `acacia-ecs`, `acacia-core`, `acacia-binary`, `acacia-curve`,
  `acacia-derive`, `acacia-node` and `acacia-api-desc` (dimension
  features); `glam`, `serde`, `postcard`.
- Dependents: `acacia-audio-dsp`, `acacia-audio-voice`,
  `acacia-audio-pcm`, `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-capture`, `acacia-audio-io`, `acacia-audio-event-model`,
  `acacia-audio-bank`, `acacia-audio-device`, `acacia-audio-event`,
  `acacia-audio-import`, `acacia-audio-ffi`, `acacia-audio`.

## Features

- `dimension-2d`, `dimension-3d`: the 2D or 3D listener and room
  components, the room graph and the reverb snapshots for that dimension;
  turned on by the dimension features of `acacia-audio-mixer`,
  `acacia-audio-device`, `acacia-audio-event` and `acacia-audio-ffi`.
- `physics-2d`, `physics-3d`: imply the matching dimension; turned on by
  the physics features of the mixer, device and event crates.
- `authoring`: editor descriptors through `acacia-zone`, `acacia-node`
  and `acacia-binary`; turned on by the mixer, device and event crates.
- `hrtf`: `MeasuredHrtf` and the KEMAR data (`acacia-audio-core/hrtf`);
  turned on by the mixer, device and event crates.

## Testing

- Unit tests in `src/tests/`: `reverb_sends`, `ambisonic`, listener and
  room schema, and `spatial` (attenuation, panning, Doppler, cones,
  listeners, rooms, routes, walls, reflections, emitters, speakers,
  renderers, snapshots, HRTF datasets and memory), under
  `ThreadCountingAllocator`, with `proptest`.
- Steps: `breadth.acacia-audio-spatial.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

