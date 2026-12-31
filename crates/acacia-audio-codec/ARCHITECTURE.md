# acacia-audio-codec

Audio decoding: the `AudioDecoder` trait, one decoder per codec, the asset
loaders that turn encoded files into `AudioClip`s, the imported-clip
header, container probing and the reader plumbing streaming playback uses.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns decoding WAV, Vorbis, FLAC, MP3, Opus and QOA to interleaved `f32`
  frames, each behind a Cargo feature, and the asset loaders for them.
- Owns the imported audio header (`IMPORTED_AUDIO_MAGIC`) that
  `acacia-audio-import` writes and the loaders read, and `probe`, the
  container inspection the importer runs.
- Owns the memory admission of a streaming decoder (`PreparedDecoder`),
  the live read-size cap (`ReadLimit`), per-round I/O accounting
  (`IOMeasure`) and the stream buffer policy (`AudioStreamBufferOptions`).
- Holds no ring buffers, decode workers, voices or mixing; the streaming
  rings and workers live in `acacia-audio-voice` and above.

## Layout

| Module | Responsibility |
|---|---|
| `stream` | Module root; holds the private `clip_loader` with `load_clip`, the `AssetLoader::load` body every codec loader shares |
| `stream::decoder` | `AudioDecoder`, `codec_enabled`, `open_bytes`; `src/stream/decoder/storage.rs` holds `PreparedDecoder` and its `ReservedDecoder` wrapper |
| `stream::source` | `StreamSource` (bytes or path), the crate-private `DecoderSource`, `ReadLimit` and its `LimitedReader` (`src/stream/source/limit.rs`) |
| `stream::io` | `IOMeasure`, `IOCost`, `measured` and the `MeasuredReader` wrapper around files |
| `stream::buffers`, `stream::buffered` | `AudioStreamBufferOptions`, `AudioStreamBufferStatus`, `threshold_frames`; `decode_buffered` and `scan_frames` over `DECODE_CHUNK_FRAMES` chunks |
| `stream::imported` | `parse_imported_audio`, `write_imported_audio_header`, `ImportedAudioBytes` |
| `stream::probe` | `probe` and `AudioProbe`; Ogg page and Opus head parsing shared with the decoders |
| `stream::wav`, `stream::vorbis`, `stream::opus`, `stream::qoa` | `WavDecoder` (`hound`), `VorbisDecoder` (`lewton`), `OpusDecoder` (`ogg` and `ropus`), `QoaDecoder` (in-crate), each with its loader |
| `stream::symphonia`, `stream::mp3` | `SymphoniaDecoder` and `SymphoniaLoader` for FLAC and MP3; the private `mp3` module opens the MPEG reader and probes MP3 for every feature set |

## Key types

- `AudioDecoder`: decode into a caller buffer, seek to a frame, report
  rate, channels and total frames. Every codec and `ReservedDecoder`
  implement it; consumers hold a `Box<dyn AudioDecoder>`.
- `PreparedDecoder`: a streaming decoder admitted against `AudioMemory`
  before it reaches the worker queue. `open` builds the codec decoder and
  wraps it in a `ReservedDecoder`, which releases the reservation after
  the codec's buffers drop.
- `StreamSource`: the encoded bytes in memory or a file path. A decoder's
  readers, including those reopened for seeks, share one `ReadLimit`.
- `AudioStreamBufferOptions`: ring length, decode chunk, read size, refill and
  prebuffer percentages for streamed clips; `validate` enforces the
  documented ranges. `StreamBufferOptionsInternal::capacity_frames` turns
  it into a ring size.
- `ImportedAudioBytes`: the parsed imported header and encoded payload.
- `AudioProbe`: codec, rate, channels and frame count from headers alone.

## Flow

1. Loading: the catalog picks a loader by extension (`WavLoader`,
   `VorbisLoader`, `SymphoniaLoader`, `OpusLoader`, `QoaLoader`), which
   calls `load_clip`. Bytes without the imported header decode whole.
   An imported clip's header names its codec, which wins over the
   loader's, since a conversion profile may have changed it. A `Buffer`
   clip decodes whole through `decode_buffered`; a `Streaming` clip
   becomes `engine::streaming_encoded_clip`, still encoded. WAV clips also
   get their `AudioClipMetadata`; ambisonic clips get their format.
2. Streaming: a voice builds `PreparedDecoder::new` with the clip's codec,
   source and known format, which reserves the working set under
   `AudioMemoryCategory::Streams`, then calls `open` with the live read
   size. Decode workers call `decode` and `seek`; file reads pass through
   `LimitedReader` and `MeasuredReader`, so an `IOMeasure` scope counts a
   worker round's filesystem calls.

## Invariants and decisions

1. A codec whose feature is off fails with `UnsupportedFormat` from
   `open_bytes` and `PreparedDecoder::new`. `AudioCodec` itself is
   unconditional, and `probe` reads every container in every feature
   set, so importing and packing a codec never depends on decoding it.
2. Only `IMPORTED_AUDIO_VERSION` of the 40-byte imported header loads.
   Header rate and channels that disagree with the payload are an error,
   and an ambisonic clip must have four channels.
3. Memory is admitted before I/O: `PreparedDecoder::new` reserves the
   reader, block buffers and seek overlap per codec before opening the
   file, so a budget miss rejects without touching the disk. Opaque codec
   library tables are outside the reservation.
4. `decode_buffered` decodes in fixed chunks, rejects more than
   `MAX_AUDIO_CHANNELS`, checks every size for overflow and fails instead
   of truncating when a frame limit is exceeded.
5. Opus always decodes at 48 kHz (`OUTPUT_SAMPLE_RATE`), so `probe`
   reports that rate; pre-skip is dropped and the end granule trims the
   final packet.
6. A live `ReadLimit::set` applies to every reader of the decoder at once;
   bytes already read stay valid.

## Dependencies

- `acacia-audio-core` (`AudioClip`, `AudioCodec`, `AudioError`,
  `AudioMemory`), `acacia-core`, `acacia-loader` for `AssetLoader`, and
  `acacia-audio-effects` only for `cost::Stopwatch`.
- External: `symphonia` and `symphonia-bundle-mp3` always (MP3 probing);
  `hound`, `lewton`, `ropus` and `ogg` behind their features.
- Must not depend on `acacia-audio-voice`, `acacia-audio-mixer` or any
  crate that depends on it: that is a cycle.
- Dependents: `acacia-audio-voice`, `acacia-audio-analysis`,
  `acacia-audio-source-graph`, `acacia-audio-midi`, `acacia-audio-bank`,
  `acacia-audio-mixer`, `acacia-audio-device`, `acacia-audio-event`
  (registers the loaders in `crates/acacia-audio-event/src/plugin.rs`),
  `acacia-audio-import`, `acacia-audio-ffi`, `acacia-audio` and the audio
  editor crates.

## Features

- `wav`, `vorbis`, `flac`, `mp3`, `opus`, `qoa`: each compiles one
  decoder and loader; `wav` also turns on `acacia-audio-core/wav`.
  Off by default. In a game, `acacia-runtime`'s `audio-wav`,
  `audio-vorbis`, `audio-flac`, `audio-mp3`, `audio-opus` and `audio-qoa`
  forward through `acacia-audio`, and `acacia-build` picks them per
  project. `acacia-audio-import` turns all six on.

## Testing

- Unit tests in `src/tests/stream/`, one module per codec plus `probe`,
  `imported`, `io`, `source`, `buffered`, `buffers` and `decoder_memory`,
  over fixtures in `src/tests/stream/fixtures/`. The Opus tests encode a
  stereo stream with `ropus` and `ogg`, and the QOA tests build their
  streams by hand. A test global allocator
  (`ThreadCountingAllocator`) lets `decoder_memory` and `source` check
  that reservations match live allocations.
- `examples/timing_meter.rs` measures `Stopwatch` and `IOMeasure`
  overhead through `acacia-benchmark-support`.
- Steps: `breadth.acacia-audio-codec.full`,
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint`,
  `isolation.audio-wasm-lint`, `formal.reachability.benchmark-workloads`.

## Entry points

- The codec loaders, registered by `acacia-audio-event`'s plugin.
- `PreparedDecoder::new` and `open_bytes` for decoders; `probe` and
  `write_imported_audio_header` for the importer.
