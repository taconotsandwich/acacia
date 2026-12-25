# acacia-video-ffmpeg

FFmpeg for the editor and the importer: read, check and poster-frame
whatever media an author drops into a project, and transcode it into the
one profile the engine plays.

Package: `acacia-video`. Zone: tooling.

## Responsibilities

- Wraps `ffmpeg-next` (system FFmpeg found through pkg-config) behind the
  vocabulary of `acacia-video`: `VideoSource`, `VideoMetadata`,
  `VideoFrame`, `VideoError`.
- Answers what a file is and whether it imports: `inspect` (headers
  only), `inspect_video_profile_path` (pixel layout), `probe`,
  `validate` (every packet) and `poster_frame_from_path`, each with a
  byte and a path form.
- Re-encodes author media into AV1 and Opus in WebM, 8-bit 4:2:0 at
  48 kHz with at most two channels (`transcode`, `transcode_path`).
- Is not a playback backend: `FfmpegDecoder` implements `VideoDecoder`
  but the crate has no `DecodeBackend`, so no `BackendRegistry` reaches
  it.

## Layout

| Module | Responsibility |
|---|---|
| `build.rs` | On Linux, links each FFmpeg library by its versioned file name (invariant 11) |
| `src/lib.rs` | The public entry points, `check_deadline`, error wording per stream |
| `decoder` | `FfmpegDecoder`: libswscale to `YUV420P`, timing through `FrameTimeline`, seek by decoding forward, colour mapping and the HDR refusal |
| `decoder::source` | `FfmpegSource`: a path for any `VideoSource`, spooled to a temporary file when it has none; `init_ffmpeg` |
| `decoder::inspect`, `decoder::geometry`, `decoder::audio` | `SourceInspection`, `SourceVideoProfile` and `read_video_stream`; display matrix and aspect into `DisplayGeometry`; audio validation through libswresample |
| `transcode` | `TranscodeOptions`, `TranscodeReport`, `PROFILE_VERSION`, the two-pass run and the size `fit` |
| `transcode::video`, `transcode::audio` | The AV1 leg (`AV1_ENCODERS`, `GOP`) with colour signalling in `transcode::video::color`; the Opus leg (`OPUS_ENCODERS`, `SAMPLE_RATE`, `MAX_CHANNELS`) |
| `transcode::encoder_lifecycle` | `SerializedVideoEncoder` |

## Key types

- `SourceInspection`: what the container states, read without opening a
  codec: size, rate, duration, audio, stream count and `metadata_bytes`,
  with `pixels` and `decode_work` for the importer's limits.
- `FfmpegDecoder`: decodes any codec the linked FFmpeg carries into the
  engine's planar frames, for validation and poster frames.
- `TranscodeOptions`, `TranscodeReport`: size ceilings, soundtrack,
  deadline, interrupt and a frame-progress callback in; the encoders that
  ran, the output size and the frame and sample counts out.
- `SerializedVideoEncoder`: an opened video encoder whose open and drop
  hold the process-wide `AV1_ENCODER_LIFECYCLE` lock, because SVT-AV1
  keeps a process-global table without synchronization.
  `acacia-video-fixtures` encodes through it too.

## Flow

The importer (`acacia-video-import`) calls `inspect_path` and judges the
stated size before any codec opens, then, when the mode depends on it,
`inspect_video_profile_path` for an AV1 source. A preserved source may be
checked by `validate_path_with_deadline`; anything else goes through
`transcode_path`. The editor (`acacia-video-editor`) reads `probe_path`
for the inspector and `poster_frame_from_path` for thumbnails.

`transcode` opens the input from the `FfmpegSource` path, sizes the
output with `fit` and opens the first AV1 encoder in `AV1_ENCODERS` that
the FFmpeg build carries. It writes the WebM header with
`max_interleave_delta` at zero, encodes the whole soundtrack, reopens the
input and encodes the picture, then writes the trailer. Deadline and
interrupt are checked between packets.

## Invariants and decisions

1. No game links FFmpeg: the crate exists so that claim can be checked.
   Its dependents are the editor, the importer and the fixture
   generator, and the player roots are checked by
   `quality.engine-copyleft` (below).
2. Inspection opens no codec. A header claiming a huge picture would size
   decoder state and a scaler, so limits are judged on what is stated
   first. `inspect` and `FfmpegDecoder` share `read_video_stream`, so
   they cannot disagree on rate, duration or geometry.
3. Never two FFmpeg decoders live at once: they corrupt each other in
   this build. Audio is validated before the video decoder opens, the
   transcoder drops its probing video decoder before the audio pass, and
   the soundtrack is encoded in full before the first picture.
4. `PROFILE_VERSION` is `CANONICAL_VIDEO_ARTIFACT_VERSION`.
   `acacia-video-import` asserts its value at compile time against the
   profile its importer version names, so changing the profile forces a
   version change and a re-import.
5. Encoders are discovered, not configured: the first in the list that
   opens is used, and `TranscodeReport` names it, since builds without
   SVT-AV1 produce different bytes.
6. Output dimensions are even and never upscaled; scaling keeps the
   aspect ratio. Colour matrices other than BT.601 and BT.709 are refused
   by the transcoder; PQ and HLG are refused by the decoder, as by the
   engine's own backend.
7. The decoder times and seeks like `acacia-video`'s AV1 backend: it
   places frames on `FrameTimeline`, measures each duration from the next
   presentation time, and drops frames after a keyframe seek until the
   one covering the target.
8. `interrupt_handle` is `None`: `ffmpeg-next` leaks the callback that
   `input_with_interrupt` registers, once per open. Threading stays at
   libavcodec's default, outside the engine's `DecodeBudget`.
9. A zero-byte source is `VideoError::Empty` on every entry point, byte
   or path.
10. `init_ffmpeg` runs before any decoder, encoder or probe opens, the
    fixture generator's too, and refuses an FFmpeg library whose major
    version is not the one the bindings were generated from: they read its
    structures at fixed offsets.
11. On Linux `build.rs` asks for `libavcodec.so.<major>` and its siblings,
    the major versions pkg-config reports. `ffmpeg-sys-next` asks for
    `-lavcodec`, which any library folder earlier on the search path could
    answer with another FFmpeg. With `FFMPEG_DIR` set the bindings do not
    come from pkg-config, so nothing is added and invariant 10 judges.

## Dependencies

- `acacia-video` with default features off; `ffmpeg-next` with `codec`,
  `format`, `software-resampling` and `software-scaling`; `uuid` names
  spooled files; `pkg-config` serves `build.rs`.
- Must not be reachable from `acacia`, `acacia-runtime` or
  `acacia-runtime-cdylib`: `just deps copyleft` (`quality.engine-copyleft`)
  runs cargo-deny with `.config/deny-player.toml` over those roots, which
  bans `ffmpeg-next` and `ffmpeg-sys-next`.
- Dependents: `acacia-video-import`, `acacia-video-editor` (`host`),
  `acacia-video-fixtures` (`generator`).

## Testing

- `src/tests/` mirrors the modules. Fixtures are read in place, not
  copied, so both decoders judge the same bytes:
  `crates/acacia-video/src/decode/fixtures/stereo_audio.webm` and
  `crates/acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4`. `decoder` checks timing and seeks against the engine
  backend through `default_registry`; `transcode` checks the artifact
  inspects as the playable profile and validates end to end;
  `encoder_lifecycle` races SVT-AV1 opens and drops when it is present.
- On Linux, `the_test_executable_does_not_export_the_dav1d_c_abi` reads
  the test binary with `goblin`, so the rav1d linked through
  `acacia-video` cannot shadow FFmpeg's libdav1d.
- Steps: `breadth.acacia-video-ffmpeg`.

## Entry points

- `inspect`, `inspect_path`, `inspect_video_profile_path`, `probe`,
  `probe_path`, `validate`, `validate_path` and their `_with_deadline`
  forms, `poster_frame_from_bytes`, `poster_frame_from_path`,
  `transcode`, `transcode_path`, `FfmpegDecoder::from_bytes`.
