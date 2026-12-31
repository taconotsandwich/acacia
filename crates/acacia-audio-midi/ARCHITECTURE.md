# acacia-audio-midi

MIDI 1.0 data and a sample-based MIDI synthesizer: validated messages, a
streaming wire decoder, Standard MIDI File parsing and timing, sample banks
(with DLS Level 1 loading) and the `Sampler` a mixer voice renders.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the MIDI value types every audio crate shares: `MidiMessage`,
  `MidiQueueOptions`, the file model (`MidiFile`, `MidiFileTimeline`) and
  the bank model (`MidiSampleBank`, `MidiInstrument`, `MidiRegion`).
- Owns the synthesizer that turns messages into stereo samples, one
  sample at a time, inside the render thread.
- Holds no device I/O: ports, input queues and scheduled output live in
  `acacia-audio-midi-io`. Holds no voice or mixer: `acacia-audio-mixer`
  wraps a `Sampler` in a voice playhead.

## Layout

| Module | Responsibility |
|---|---|
| `message` | `MidiMessage` (one complete message, SysEx framed by F0/F7, at most `MidiMessage::MAX_BYTES`); `validate` checks status, length and seven-bit data |
| `decoder` | `MidiDecoder`: incremental wire decoding with running status, fragmented SysEx and interleaved real-time bytes; `MidiDecoderStatus` counters |
| `file` | `MidiFile::parse` for formats 0, 1 and 2 under `MidiFileOptions` budgets; `src/file/timeline.rs` lowers one sequence to sample offsets; `src/file/cursor.rs` walks it with seek and looping |
| `bank` | `MidiSampleBank` and its definitions; `src/bank/articulation.rs` holds `MidiArticulation` and `MidiEnvelope`; `src/bank/dls/` parses RIFF DLS Level 1 collections (`wav` only) |
| `sampler` | `Sampler` and its `engine` (note slots, voice choice), `channel` controller state, `note` and `envelope` playback, the scheduled live-input `queue`, `MidiSamplerMonitor` |
| `queue_options` | `MidiQueueOptions`, the capacity and byte bounds of a live-input queue |
| `*/recording` | Serde snapshots (`RecordedBank`, `RecordedMidiSampler`, `RecordedQueue`, ...) for command capture and replay |
| `engine` | For the voices, the C ABI and the editor: a bank's samples and instruments, a file's tracks, a timeline's events |

## Key types

- `MidiSampleBank`: an `Arc` over validated samples (`AudioClip`) and
  instruments, sorted by bank, program and drum flag so `find_instrument`
  can look one up; `sample`, `instrument` and `info` read it by index. Clips that share PCM are counted and serialized once.
- `MidiFileTimeline`: the events of one sequence at sample positions for
  one sample rate, sharing the parsed file's data.
- `Sampler`: a bank, an optional file cursor, a `MidiDecoder` for SysEx,
  a live-input `Queue` of `Packet`s (`MidiMessage` plus `AudioScheduledTime`),
  and the `engine::Engine` that owns preallocated note slots.
  `SamplerInternal` constructs it and seeks it for the crates that own
  voices.
- `MidiSamplerStatus`: the counters a render block publishes through
  `MidiSamplerMonitor` (active, stolen, dropped and unmapped notes, late
  and rejected messages, decoder errors).

## Flow

Control code parses a file or bank and builds a `Sampler` through
`SamplerInternal::new`, which reserves its memory up front. Each render
sample, `Sampler::sample` dispatches file events that are due, then live
packets whose `AudioScheduledTime` has arrived (oldest first on a tie), then
asks the engine for one stereo frame. A file loop resets the engine and
decoder; the file's end turns every note off and clears the queue.
`publish` writes the monitor after a block.

## Invariants and decisions

1. Nothing in the render path allocates. The decoder, note slots, the
   resample scratch and the queue slots are sized at construction;
   consumed packets stay in their slots until a command swaps them out
   for deferred reclamation, so dispatch never frees a message.
2. Every allocation is charged to an `AudioMemory` reservation
   (`MemoryReservation`), and budgets (`MidiFileOptions`,
   `MidiBankOptions`, `MidiSamplerOptions`) are checked before the
   allocation they bound. The unit tests measure this with a counting
   global allocator.
3. On one sample, file events dispatch before live input, so a live
   controller overrides the file's value deterministically.
4. With every slot busy the engine steals by static channel priority
   (on by default, switched by a universal SysEx), then released notes
   first, then the quietest, then the oldest; a layer started by the
   same note-on is never stolen.
5. Parsers are bounded and forward-readable: unknown chunks, header
   extensions and unknown metadata are skipped or kept, malformed input
   is an `AudioError`, never a panic (property tests check both parsers).
6. Without `wav`, `MidiSampleBank::from_dls` returns an unsupported
   format error; DLS sample data is decoded through `acacia-audio-codec`.

## Dependencies

- `acacia-audio-core` (`AudioMemory`, `AudioClip`, `AudioError`, DSP
  buffers and resampling), `acacia-audio-clock` (`AudioScheduledTime`),
  `acacia-audio-codec` (WAV decoding for DLS); `serde`.
- Dependents: `acacia-audio-midi-io`, `acacia-audio-mixer`,
  `acacia-audio-capture`, `acacia-audio-event-model`,
  `acacia-audio-device`, `acacia-audio-event`, `acacia-audio-ffi` and
  `acacia-audio`, which re-exports the bank and queue types.

## Features

- `wav`: turns on DLS loading (`acacia-audio-codec/wav`). Turned on by
  the `wav` features of `acacia-audio-mixer`, `acacia-audio-device`,
  `acacia-audio-event` and `acacia-audio-ffi`.
- `test-support`: re-exports `bank::articulation`, `bank::recording`
  and, with `wav`, `bank::dls` at the root for cross-crate tests, and
  turns on `acacia-audio-clock/test-support`. Turned on by the
  `test-support` features of
  `acacia-audio-mixer`, `acacia-audio-capture`, `acacia-audio-device` and
  `acacia-audio-event`.

## Testing

- Unit tests in `src/tests/`, attached to `bank`, `decoder`, `file`,
  `sampler` and `file/timeline/recording`: banks, `dls`, files, and the
  `bank_memory` and `file_memory` allocation tests over
  `acacia_benchmark_support::ThreadCountingAllocator`; `proptest` for
  malformed input. `midi_dls_external_bank_import` is ignored and reads
  the bank named by `ACACIA_MIDI_DLS_PATH`.
- `src/tests/sampler.rs` drives the engine with raw messages, renders
  notes, envelopes and file events sample by sample, and restores
  captured samplers through serde; `src/tests/decoder.rs` restores a
  saved partial message.
- The sampler is also exercised through its owners:
  `crates/acacia-audio-ffi/tests/integration/midi_sampler.rs` and the
  other `midi*` modules there, and the `midi_sampler` bench of
  `acacia-audio-event`.
- Steps: `breadth.acacia-audio-midi.full`,
  and the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

- `SamplerInternal::new`, called by `acacia-audio-device` when it
  prepares a MIDI voice; `MidiSampleBank::new` and `from_dls`,
  `MidiFile::parse`.
