# acacia-audio-midi-io

The platform side of MIDI: port lists and access, input ports, scheduled
output ports, a control-thread MIDI scheduler and MIDI file playback, all
timed against the audio runtime's DSP clock.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns MIDI device I/O on every target: `midir` on Linux, Windows, macOS
  and iOS, JNI calls into `com.acacia.audio.MidiConnection` on Android,
  Web MIDI on `wasm32`, and an unavailable backend elsewhere.
- Owns control-side scheduling of MIDI messages on a `DspClock`
  (`MidiScheduler`, `MidiOutput`) and lazy dispatch of a parsed file
  (`MidiFilePlayback`).
- Does no synthesis and no MIDI parsing of its own: messages, the wire
  decoder and file timelines come from `acacia-audio-midi`. Never sends
  or receives MIDI on the audio callback.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `MidiHost`, `MidiDevices` (access state, request, port lists), `MidiPortInfo`, `MidiDirection`, `MidiAccessStatus` |
| `backend` | The `Output` sink trait and one backend per target: `native` (`midir`), `android` (JNI), `web` (`access`, `port`, `message`), `unavailable`; `registry` keeps open connections by id on Android, the web and in tests |
| `input` | `MidiInput`, `MidiInputOptions`, `MidiInputEvent`; `src/input/queue.rs` is the lock-free `Producer`/`Reader` pair over two `rtrb` rings of preallocated slots |
| `output` | `MidiOutput` and `MidiOutputStatus`; a worker per port (`native` thread, `web` timer) drives `pump`; `failure` stores the last error in reserved memory |
| `schedule` | `MidiScheduler`, `MidiScheduleId`, `MidiDispatch`, `MidiQueueStatus` |
| `file` | `MidiFilePlayback`: a `MidiFileTimeline` dispatched one due event per poll, made by the sealed `MidiFileTimelineScriptExt` |
| `runtime` | `Runtime`: the clock, schedule generation and runtime generation every queue checks before work |

## Key types

- `MidiHost`: what the audio runtime provides, a `ScheduleHost` plus its
  `AudioMemory` and runtime lifecycle. `acacia-audio-device` implements
  it for its `AudioState`.
- `MidiScheduler`: a bounded queue of `MidiMessage`s, each with a
  `AudioScheduledTime`; `pop_due` returns the due message with the earliest
  deadline, ties in admission order, with its scheduled and actual
  samples.
- `MidiOutput`: a device connection, a `MidiScheduler` under a mutex and
  one worker that polls it and sends what is due.
- `MidiInput`: the backend callback decodes bytes into ring slots; a
  control thread reads or polls complete messages with their DSP sample.

## Flow

Output: a control thread calls `MidiOutput::schedule` or `send`; the
worker's `pump::step` checks the runtime is still active and the sink
ready, pops one due message, releases the lock and sends it, recording
sent and failed counts. Input: the backend calls `Producer::push` with
raw bytes; the `MidiDecoder` emits complete messages into free slots,
stamped with the DSP sample, and the `Reader` hands slots back after
`read` or `poll`. File playback: `MidiFilePlayback::pop_due` delivers at
most one due event per call in timeline order, honoring local pause,
seek and looping.

## Invariants and decisions

1. Every queue, ring slot, worker and stored error reserves its memory
   from the host's `AudioMemory` before use; input slots are allocated
   at open, so the input callback never allocates.
2. All timing is on the DSP clock. A paused clock holds every deadline;
   a past deadline dispatches at once and is counted late.
3. A retired audio runtime (its generation changed) stops every queue:
   input drops bytes, scheduling fails and the output worker stops.
4. A full input ring drops the message and counts it; it never blocks
   the backend callback.
5. `MidiOutput::cancel` returning true guarantees the message is not
   sent; `close` discards the queue and waits for an in-flight send.
6. Enumerating ports never requests permission; only
   `MidiDevices::request_access` does, and native backends need none.

## Dependencies

- `acacia-audio-midi` (messages, decoder, file timelines),
  `acacia-audio-clock` (`DspClock`, `AudioScheduledTime`, `ScheduleHost`),
  `acacia-audio-io` (`AudioRuntimeControl`, Android JNI helpers),
  `acacia-audio-core`; `rtrb`, `midir`, `jni`, `web-sys`.
- Dependents: `acacia-audio-device` (implements `MidiHost`),
  `acacia-audio-ffi` (the C ABI over devices, scheduler and file
  playback) and `acacia-audio`, which re-exports the public types.

## Features

- `script-bridge`: adds byte-level scheduling (`MidiOutputInternal`,
  `MidiScheduleIdInternal`, `MidiSchedulerInternal::schedule_bytes`) for
  the C ABI. Turned on by `acacia-audio-ffi` and by the `script-bridge`
  feature of `acacia-audio-device`.
- `test-support`: makes internal modules public for cross-crate tests;
  turned on by the `test-support` feature of `acacia-audio-device`.

## Testing

- Unit tests in `src/tests/midi.rs` and `src/tests/midi/` (decoding,
  input, output, schedule, file playback, registry), run against the
  `TestHost` in `src/tests/support/host.rs`; the memory modules
  (`input_memory`, `output_memory`, `schedule_memory`) count
  allocations with `acacia_benchmark_support::ThreadCountingAllocator`.
  The input tests build a `MidiInput` around a queue with no backend
  connection, so its handle is checked without a MIDI device.
  `native_virtual_ports_round_trip_input_and_scheduled_output` is
  ignored: it needs a CoreMIDI or ALSA sequencer service.
- Steps: `breadth.acacia-audio-midi-io.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

- `MidiDevices`, `MidiInput::open`, `MidiOutput::open`,
  `MidiScheduler::new` and `MidiFilePlayback::new`, each taking a
  `MidiHost`; reached by games through `acacia-audio` and by C# through
  `acacia-audio-ffi`.
