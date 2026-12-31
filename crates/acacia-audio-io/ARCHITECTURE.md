# acacia-audio-io

The platform side of audio: output streams that pull PCM from the mixer,
microphone capture sessions, device lists and the platform audio session,
on desktop, iOS, Android and the Web. Games reach it through
`acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Opens, switches, recovers and closes the output device, renders the
  `MixerEngine` ahead of the device on a worker, and converts to the
  device's rate, channels and sample format at the callback.
- Owns microphone permission (`AudioInput`), capture sessions
  (`AudioInputSession`), input monitoring through a streaming voice, and
  recording input to PCM or, with `wav`, to a file.
- Enumerates devices and reports list and default changes
  (`AudioDevices`); tracks interruptions and route changes of the
  platform audio session (`AudioSessionChange`).
- Holds no mixing, voices or effects: it drives `acacia-audio-mixer` and
  feeds it through the queues `acacia-audio-clock` defines.

## Layout

| Module | Responsibility |
|---|---|
| `output` | `open_output`, `OutputLifetime` (native: owner thread with switch, mode and recover requests; web: browser context), `AudioOutputStream`, `AudioOutputFormat`, `OutputError`, `OutputProbeError`, the default-device probe |
| `output::prepared`, `output::worker`, `output::mode` | `RenderProducer` renders blocks into an `rtrb` ring that `PreparedConsumer` reads; `RenderWorker`, `RenderWake` and `WorkerControl` park, pump and count worker turns; `OutputAccess` shares one mixer between worker, owner and manual rendering |
| `output::device`, `output::convert`, `output::selection` | `DeviceConsumer`, the callback side, and CPAL stream building; rate and format conversion at the device boundary; device selection |
| `output::phase`, `output::web`, `output::web_stream`, `output::lifetime` | Apple PHASE output; browser output on the main thread or in an AudioWorklet (`src/output/web_stream/worklet.js`, `src/output/worker/shared.js`); `ThreadOwner` (`ThreadOwnerError`) keeps a thread-bound stream on its own thread |
| `input` | `AudioInput` (permission with `PermissionError`, open, managed sessions, `watch`), per-platform backends `native`, `android` (`AndroidInputError`, `InputRecoveryError`), `ios`, `web`, plus `convert`, `monitor`, `permission`, `processing` (voice processing) and `session` |
| `devices` | `AudioDevices`, `DeviceLookupError`, a watcher thread parked on Apple, Windows, Android and Linux notifications with a polling fallback whenever coverage is incomplete; one module per platform; `change` holds the change types |
| `session` | `Session`, one per `DspClock` (`Session::for_clock`): suspension, device and capture epochs, iOS, Android and web controllers; `notice` holds `AudioSessionChange` |
| `runtime_control` | `AudioRuntimeControl`: memory, runtime mailbox, generation, autoplay and render resources shared by the game and the output |
| `device_config`, `device_pcm` | Stream config choice and sample-format ranking; fixed-storage conversion of CPAL PCM to `f32` |
| `apple_io`, `android` | The shared iOS I/O unit per clock; Android activity and JNI access (`set_android_activity`, `AndroidAudioError`) |
| `workloads` | `wait_until` for tests and benchmarks |
| `engine` | For the C ABI and the plugin: sessions the input keeps for managed callers, `watch_input`, `lock_input_session`; `enumerate_devices` and `take_device_change`; `monitor_input` and `monitor_voice`, which play a session through a voice of a `MonitorHost` (scripts call `AudioInputSessionScriptExt` of `acacia-audio-device`) |

## Key types

- `OutputLifetime`: owns the output for its lifetime and answers switch,
  mode, route and recovery requests; returns `OutputResources` (clock,
  command sender, reclaim receiver, format) to the caller.
- `OutputAccess`: the mixer lock shared by the render worker, the owner
  and manual rendering (`render_into`); the device callback never takes
  it and reads only `DeviceConsumer`.
- `AudioRuntimeControl`: the handle the game side and the output share
  for one runtime, including its generation counter.
- `AudioInput`: an ECS resource; `open` returns an independent
  `AudioInputSession` that keeps its device alive until dropped.
- `Session`: the platform audio session bound to one clock.

## Flow

1. `open_output` selects a device and config (`select_stream_config`),
   prepares the mixer at its configured rate, and starts a
   `RenderWorker` that keeps two blocks of the callback size ready.
2. The device callback takes ready blocks from `PreparedConsumer`,
   converts them in `OutputCursor`, returns spent blocks, wakes the
   worker and advances the public `DspClock`.
3. The worker parks without a timer (or arms one single-shot main-thread
   timeout on non-worklet web) and wakes on spent blocks, larger
   callbacks, queued commands or mailbox updates, generation, clock or
   session flips, and leaving manual mode, then renders and reports latency.
4. A device error or session change bumps the device epoch; the owner
   rebuilds the stream (`RecoveredOutput`) or switches it, retiring the
   failed callback before its replacement advances the clock.
5. Input callbacks write through a lock-free producer into the mixer's
   capture ring; readers, monitors and recordings consume it.

## Invariants and decisions

1. The device callback never locks the mixer and never allocates: it
   only tries the consumer lock, and storage is reserved against
   `AudioMemory` before a stream starts.
2. The mixer keeps its configured rate; conversion to the device happens
   at the device boundary, so a device change never retimes DSP.
3. Only the installed output consumes runtime updates or publishes to the
   inherited clock; a candidate stream may only warm itself.
4. Thread-bound platform objects (`cpal::Stream`, browser contexts) live
   on the thread that made them, owned through `ThreadOwner` or the web
   owner thread. `ThreadOwner` declares itself unwind safe: only its
   `Drop` touches the thread handle. The iOS `Session` holds one, and
   `SessionRuntime` requires the bound.
5. The web output starts only after a user gesture resumes the
   `AudioContext`; `web_autoplay_resumed` follows the context clock.
6. An Android capture fails with `AndroidInputError` up to its thread's
   edge, where it becomes text: `AudioError::Device` before the capture is
   ready, the lost-capture report after.
7. `WEB_WORKLET_RUSTFLAG` lists the flags an AudioWorklet build needs:
   atomics and one shared, imported memory.

## Dependencies

- `acacia-audio-mixer` (engine, config, input ring), `acacia-audio-clock`
  (clock, transport, session state), `acacia-audio-voice` (streaming
  voices, diagnostics), `acacia-audio-pcm`, `acacia-audio-effects`,
  `acacia-audio-spatial`, `acacia-audio-core`, `acacia-ecs`; `cpal`,
  `rtrb`, `thiserror`, and per-target `objc2-*`, `coreaudio-rs`, `jni`,
  `windows`, `web-sys`.
- Must not be a dependency of `acacia-audio-mixer` or the crates below
  it: that would be a cycle.
- Dependents: `acacia-audio-device` (runtime state and plugin),
  `acacia-audio` (re-exports), `acacia-audio-midi-io`, `acacia-audio-ffi`,
  `acacia-audio-event`.

## Features

- `wav`: `AudioInputSession::start_file_recording`. `script-bridge`:
  managed sessions retained by `AudioInputSessionId`. `asio`, `jack`,
  `pipewire`, `pulseaudio`: the backends of `acacia-audio-mixer`.
  `web-worklet`: AudioWorklet output on wasm with atomics. All are turned
  on by `acacia-audio-device`; `acacia-audio-ffi` also turns on `wav` and
  `script-bridge`.
- `benchmarks`: `instrument_output_deadlines` for the `output_deadlines`
  example. `test-support`: `workloads`, `testing` and test hooks for the
  tests of `acacia-audio-device`, `acacia-audio-event`,
  `acacia-audio-midi-io` and `acacia-audio-ffi`.

## Testing

- Unit tests in `src/tests/`, per module, under
  `ThreadCountingAllocator`. Tests that need a real device, a Windows
  endpoint, PHASE or a Swift toolchain are ignored. The worklet bridge
  tests run `src/output/worker/shared.js` and
  `src/output/web_stream/worklet.js` under `node`;
  `tests/fixtures/device-notifications` holds the macOS device fixture.
- Steps: `breadth.acacia-audio-io.full`,
  `breadth.acacia-audio-io.device` (runs
  `audio_output_device_smoke_opens_default_stream` by name on a host
  with an output device), `isolation.audio-default-lint`,
  `isolation.audio-2d-lint`, `isolation.audio-3d-lint`,
  `isolation.audio-ffi-lint`, `isolation.audio-wasm-lint`,
  `isolation.audio-io-android-lint`, `isolation.audio-io-ios-lint`,
  `isolation.audio-backend-tests-check`,
  `formal.reachability.benchmark-workloads`. The Android and iOS lints
  take the features the runtime ships; they run no test.

## Entry points

- `open_output`, `AudioInput`, `AudioDevices`, `Session::for_clock`,
  `probe_default_audio_output_device`; `set_android_activity`, which the
  runtime calls from `android_main`.
- `examples/output_deadlines.rs` (`benchmarks`): output deadline
  measurements.
