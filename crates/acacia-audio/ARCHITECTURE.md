# acacia-audio

The audio package's facade: the crate games and engine crates depend on
for audio. It re-exports the public surface of the audio sub-crates and
forwards the package features to them, with no logic of its own. It
also carries what spans the whole package: the Android Java sources,
the browser, MIDI and backend tests with their fixtures, and the
examples.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Re-exports, from `src/lib.rs`, the public types, constants and
  functions of 20 audio crates, and sub-crate modules (`stream`, `clip`,
  `command_capture`, `mixer`, `processor`, `state`, `effects`, `event`,
  `inspection`, `live_update`, `plugin`, `schema`, `input`, `output`,
  `config`, `spatial` and `voice`).
- Declares the package's script API in `script`, each item by the path
  of the sub-crate that defines it (including `acacia-audio-device`'s
  concrete `AudioMixer`, `AudioBanks` and `AudioBankLease` aliases), so
  `acacia::audio` is this module and the twin check files the items
  under this crate.
- Forwards every package feature to `acacia-audio-event` and to the
  sub-crates that own it.
- Re-exports `set_android_activity` on Android, which `acacia-runtime`
  calls from `android_main`.
- Holds the Android Java sources under `platform/android/` (audio
  focus, devices and MIDI) that `acacia-build` bundles into an Android
  app.
- Holds the tests that exercise the whole package: browser output and
  input, MIDI output, and the ASIO, JACK, PipeWire and PulseAudio driver
  and runtime scenarios.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The re-exports; nothing else |
| `src/engine.rs` | Cross-crate engine audio plumbing outside the game script API (`AudioState`, `voice_handle`, `monitor_input`, `monitor_voice`, `AudioMixerInternal`, `AudioBanksInternal`, `DiffractionInternal`, `AudioEffectProcessor`, `AudioEffectInternal`, `ModulatorInternal`, the core `engine` traits, and the `engine` functions of the audio crates the editors call) |
| `src/script.rs` | The script API: `AudioError`, clips, clock, effects (by kind and per-kind parameter enums), events (`AudioEventInstance`, `AudioEventScriptExt`, `AudioModulationScriptExt`, `AudioMarker`, `AudioEventStopped` and `AudioSubscription` under `native-scripts`), MIDI, mixer, modulator (`AudioModulator` and its target, combination and waveform), spatial and voice types, the sound handles (`AudioVoice`, and under `native-scripts` `AudioBus`, `AudioVca` and the extension traits that give `AudioEffect`, `AudioAutomation`, `AudioBank`, `AudioMixer`, input sessions and PCM streams their script calls), devices, input sessions, PCM taps, file recording (`wav`), clip, loudness, envelope, spectrum, constant-Q and onset analysis (`analysis` for the last three), source graphs, automation, mixer and bus settings, PCM streams and recordings, and MIDI devices, files and schedules |
| `src/tests/api.rs` | Public signatures and unwind-safety bounds |
| `tests/integration/` | `audio_web_output`, `audio_web_input` (browser fixtures in pinned Chrome for Testing) over the `audio_web` helpers; `midi_output`; `mobile_benchmark` (`mobile-benchmark.test.ts` Android SDK pin checks) |
| `tests/asio_driver.rs`, `tests/asio_runtime.rs`, `tests/jack_driver.rs`, `tests/jack_runtime.rs`, `tests/jack_failures.rs`, `tests/fixtures/jack/native_lifecycle.rs`, `tests/pipewire_driver.rs`, `tests/pipewire_runtime.rs`, `tests/pulseaudio_driver.rs`, `tests/pulseaudio_runtime.rs` | Backend tests and plain-JACK lifecycle harness (`jack_native_lifecycle`), each behind its backend feature |
| `tests/support/` | Backend control and signal helpers, PulseAudio buffering and queries |
| `tests/fixtures/` | Backend servers and drivers (`tests/fixtures/jack/run.py`, `tests/fixtures/pipewire/run.py`, `tests/fixtures/pulseaudio/run.py`); browser pages (`web-input`, `web-output`); mobile probes (`android-input`, `ios-audio`, `mobile-benchmark.ts`, `mobile-benchmark.test.ts`); the managed `audio-parameters` project |
| `examples/` | `browser-audio` (`examples/web_audio/main.rs`), `mobile-audio`, `midi-output-soak`, `mic_probe`, `output_switch` |
| `platform/android/` | Java sources for audio focus, audio devices and MIDI connections |

## Key types

All are defined in the sub-crates; the facade names them in one place.

- `AudioPlugin`: the engine plugin from `acacia-audio-event`.
- `Audio` (`engine::AudioState`) and `AudioMixer`: the control-thread
  resources from `acacia-audio-device` and `acacia-audio-mixer-control`.
- `AudioEvents`, `EventInstance`, `AudioInspection`, `ScopedAudioEdit`:
  the event runtime and inspection from `acacia-audio-event`.
- `AudioClip`, `AudioError`, `AudioMemory`, `AudioBusId`, `AudioVcaId`,
  `AudioOwnerId`, `AudioPriority`, `AudioVoiceId`: the shared vocabulary from `acacia-audio-core`.

## Flow

`acacia-runtime` turns the package on through its `acacia-audio`
feature. When a project includes the package, it adds
`AudioPlugin::without_output` first and `AudioPlugin` once the project
settings are loaded (`crates/acacia-runtime/src/plugins/base/media.rs`).
Games and engine crates then use the re-exported resources and types;
every call lands in the sub-crate that defines it.

## Invariants and decisions

1. The facade holds no logic: `src/lib.rs` is only re-exports, so every
   behaviour lives in the sub-crate that defines it.
2. Default features are empty, so every edge to the facade starts with
   the codecs off. `acacia-runtime` forwards its audio features
   (`audio-vorbis` and the rest), and its default turns the codecs,
   convolution and analysis back on.
3. Feature-gated re-exports follow the feature: spectrum, constant-Q
   and onset types need `analysis`; captures and file recordings need
   `wav`; HRTF datasets need `hrtf`; descriptor registration needs the
   dimension features.
4. The backend runtime scenarios and the browser and MIDI output tests
   are ignored in a default run. The JACK, PipeWire and PulseAudio
   scenarios run against an isolated server owned by their `run.py`
   fixture, never the user's audio server. The scenarios in
   `tests/asio_driver.rs` and `tests/asio_runtime.rs` take whatever ASIO
   drivers are installed. What a real driver does not do on request, such
   as a reset or a refused start, `acacia-audio-mixer` tests on a
   simulated one.

## Dependencies

- Audio: `acacia-audio-core`, `acacia-audio-codec`,
  `acacia-audio-effects`, `acacia-audio-spatial`, `acacia-audio-clock`,
  `acacia-audio-capture-api`, `acacia-audio-analysis`,
  `acacia-audio-pcm`, `acacia-audio-voice`, `acacia-audio-source-graph`,
  `acacia-audio-midi`, `acacia-audio-midi-io`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-audio-capture`, `acacia-audio-io`,
  `acacia-audio-event-model`, `acacia-audio-bank`, `acacia-audio-device`,
  `acacia-audio-event`; `acacia-audio-plugin-api` and `jack-sys` (Linux
  and macOS) in tests.
- Dependents: `acacia-runtime` (its `acacia-audio` feature), `acacia`,
  `acacia-build`, `acacia-tween`, `acacia-tween-ffi`,
  `acacia-video`, `acacia-video-import`,
  `acacia-editor-manifest`, the audio editor crates, and
  `acacia-audio-ffi` in its test features.

## Features

- Codecs (`vorbis`, `wav`, `flac`, `mp3`, `opus`, `qoa`), `convolution`,
  `analysis`, `hrtf`: forwarded to `acacia-audio-event` and, where they
  own code, to the codec, effects, analysis, pcm, voice, source-graph
  and event-model crates.
- `asio`, `jack`, `pipewire`, `pulseaudio`, `web-worklet`, `server`,
  `physics-2d`, `physics-3d`, `dimension-2d`, `dimension-3d`,
  `authoring`: forwarded to `acacia-audio-event`; `graph-authoring` also
  to `acacia-audio-source-graph`.
- `script-bridge`: forwarded to the event and device crates; turned on
  by the `scripting` feature of `acacia-runtime` and the test features
  of `acacia-audio-ffi`.
- `native-scripts`: forwarded to the event and device crates; turned on by the
  `script` feature of `acacia`.
- `test-support`: forwarded to the analysis, event, pcm, voice and
  source-graph crates.

## Testing

- `src/tests/api.rs` checks public signatures and unwind safety.
- `tests/integration/` holds the browser output and input workloads and
  the MIDI output check; the backend tests need their features.
- Steps: `breadth.acacia-audio` (needs node), `web.audio-output-state`,
  `web.audio-input-state`, `isolation.audio-backend-tests-check`, and
  the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

- `AudioPlugin`, through `acacia-runtime`.
- `set_android_activity`, called from `android_main` in
  `acacia-runtime`.
