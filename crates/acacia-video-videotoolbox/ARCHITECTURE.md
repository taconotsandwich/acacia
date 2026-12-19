# acacia-video-videotoolbox

AV1 hardware decoding through Apple's VideoToolbox: a `DecodeBackend` a
host can install ahead of the software AV1 backend of `acacia-video`.

Package: `acacia-video`. Zone: runtime.

## Responsibilities

- Implements `DecodeBackend` and `VideoDecoder` for AV1 over the
  VideoToolbox, CoreMedia and CoreVideo frameworks, declared by hand in
  `src/ffi/bindings.rs` on top of `objc2-core-foundation`.
- Demuxes nothing itself: it opens the track with `OpenedAv1Track` and
  reads packets from the `Demuxer` of `acacia-video`, and hands back the
  engine's `VideoFrame` as 8-bit planar YUV 4:2:0.
- Builds the decoder only for arm64 Apple targets other than tvOS and
  watchOS; everywhere else `backend` returns `None`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `backend`, the constructor behind the target gate |
| `hardware` | `VideoToolboxBackend`: `probe` and `open`; compiled in tests on every host so its refusals stay covered |
| `decoder` | `VideoToolboxDecoder`: feeds packets to the session, reorders output by presentation time, places frames on the `FrameTimeline`, seeks through `SeekLanding` |
| `ffi` | `Session` over a `VTDecompressionSession`: format description from the `av1C` record, hardware-only decoder specification, NV12 output, decode, finish, flush; `is_av1_hardware_decode_supported` |
| `ffi::bindings`, `ffi::pixel` | The framework declarations; `RawFrame` and the retained NV12 `CVPixelBuffer` and its Metal import or planar copy, with colour read from the buffer's attachments |

## Key types

- `VideoToolboxBackend`: `BackendId::VideoToolbox`. `is_terminal` is
  false, so a `BackendRegistry` always keeps `Av1Backend` behind it.
- `VideoToolboxDecoder`: one hardware `Session`, the shared demuxer and
  timeline, and an `InterruptFlag` it exposes through
  `interrupt_handle`.
- `Session`: owns the native session and the `OutputState` queue the
  output callback fills behind a `Mutex`.

## Flow

1. `VideoToolboxBackend::probe` declines a codec other than AV1, a
   container other than WebM, Matroska or MP4, audio that is not
   `is_playable`, and then, unless `VTIsHardwareDecodeSupported` accepts
   AV1, answers `Unsupported::NoDeviceSupport`.
2. `open` asks the device again; `VideoToolboxDecoder::open` opens the
   track through `OpenedAv1Track::open_with` and needs an
   `AV1CodecConfigurationRecord` (first byte `0x81`) to build the
   `Session`.
3. `next_frame` sends demuxed packets to `Session::decode`, which returns
   after the callback has run. Output waits in a reorder buffer until
   more than `REORDER_DEPTH` pictures are held, then leaves earliest
   presentation time first; at the end of the stream `Session::finish`
   drains the delayed pictures.
4. The callback retains the pixel buffer. On the decoder thread, a macOS
   renderer can import its IOSurface as two planes. A missing renderer or
   a refused import takes the locked `Yuv420Planes` copy path. Both use the
   same `FrameTimeline`.
5. `seek` moves the demuxer, flushes the session, clears the reorder
   buffer, and `SeekLanding` drops frames until the one covering the
   target.

## Invariants and decisions

1. One target gate, repeated in `src/lib.rs` and the target-specific
   dependencies of `Cargo.toml`. Below that floor the crate builds no
   decoder and imports no framework entry point, instead of a strong
   import that could fail while the process loads.
2. Hardware only. The decoder specification names
   `RequireHardwareAcceleratedVideoDecoder` by its string value, so no
   launch-time dependency on the exported key that older iOS and tvOS
   lack. A device without AV1 hardware declines; VideoToolbox never
   decodes in software here.
3. The session offers both NV12 formats (`420v`, `420f`), so VideoToolbox
   never rescales samples between ranges; the format that arrives sets
   `ColorRange`. PQ and HLG transfer functions are refused as
   `VideoError::Unsupported`, like the software backend.
4. `REORDER_DEPTH` is 16 because AV1 signals its initial display delay in
   four bits: past sixteen held pictures, the earliest cannot still be
   preceded by one inside the hardware decoder.
5. `flush` waits for every asynchronous frame before clearing the queue,
   so no pre-seek picture arrives after a seek.
6. Each imported plane holds the pixel buffer until Metal retires it, so
   the decoder pool cannot overwrite pixels a submission still samples.
   The frame and its consumer belong to the renderer that opened the backend.
7. `Session` is `Send` and not shared. One decoder thread calls it, the
   callback reaches only the guarded queue, and `Drop` invalidates the
   native session before the callback state is freed.
8. `DecodeOptions::threads` does not apply: VideoToolbox schedules one
   hardware engine and exposes no thread pool.

## Dependencies

- `acacia-video` (no default features): the backend contract, demuxer,
  timeline and frame types. `objc2-core-foundation` on the supported
  Apple targets. `acacia-gpu` provides the renderer and `acacia-rhi` owns
  the macOS Mach send right.
- Not depended on by `acacia-video`, which would be a cycle; its
  registry learns of this backend only through `install_backends`.
- `acacia-runtime` installs it on macOS when the video package is active.

## Testing

- `src/tests/`: the target gate and probe refusals on every host;
  `decoder` checks the reorder release; `conformance` judges the backend
  with the `ConformanceSuite` of `acacia-video-fixtures` against
  `BACKEND_TOLERANCES` over `committed_fixtures`, and prints a named
  not-run row on a host without the backend; `seek_contract` holds it and
  `Av1Backend` to the same seek answers on the clips in
  `crates/acacia-video/src/decode/fixtures/contracts/`. Tests that need the decoder
  are ignored with the `apple-hardware-av1-decoder` capability.
- `tests/integration/main.rs` is a binary of its own because
  `install_backends` is process-wide: it installs the backend and checks
  that `default_registry` chooses `BackendId::VideoToolbox` for
  `hardware_decode_256.webm`.
- Steps: `breadth.acacia-video-videotoolbox`; on arm64 macOS where the
  `apple-hardware-av1-decoder` probe passes, the optional
  `video.videotoolbox-decoder` (the ignored lib tests) and
  `video.videotoolbox-registry`, which runs
  `a_host_that_installs_this_backend_decodes_through_the_hardware_rather_than_through_rav1d`
  by exact name.

## Entry points

- `backend`, the value a host passes to `install_backends`.
