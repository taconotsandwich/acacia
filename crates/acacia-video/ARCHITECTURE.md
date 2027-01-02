# acacia-video

Video playback: the `VideoClip` asset, the decode backend registry with
its software AV1 decoder, playback sessions with audio sync, and the
`<video>` UI element that presents them.

Package: `acacia-video`. Zone: runtime.

## Responsibilities

- Owns the clip asset and loader, the `DecodeBackend` and `VideoDecoder`
  contracts, the registry that picks a backend per clip, rav1d (AV1) and
  ropus (Opus) over a Symphonia demuxer, transport, A/V sync, events and
  the UI presenter.
- Plays AV1 with Opus in WebM, Matroska or MP4; other media reaches it
  only through the importer. Hardware backends and the C ABI live in
  `acacia-video-vulkan`, `acacia-video-videotoolbox`, `acacia-video-ffi`.

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `VideoPlugin`: state, loader, settings, UI hooks, shutdown hook |
| `clip`, `source`, `artifact`, `format` | `VideoClip` and `VideoClipLoader` (`VIDEO_LOADER_EXTENSIONS`); `VideoSource` with `MemorySource` and `FileSource`; the `AVTR` envelope the importer writes; `VideoCodec`, `VideoContainer`, `VideoAudioCodec` |
| `decode` | `VideoDecoder`, `VideoFrame`, `FramePayload`, `GpuNv12Frame`, `Yuv420Planes`, `FrameColor`, `DisplayGeometry`; `default_registry`, `install_backends`; `registry`, `budget` (`DecodeBudget`), `limits`, `timing` (`FrameTimeline`), `seek` (`SeekLanding`), `convert`, `opus` |
| `decode::av1`, `decode::container` | `Av1Backend` over rav1d (`native` wraps its dav1d API); `Demuxer` over Symphonia, a bounded Matroska header reader, MP4 `av1C` recovery, OBU helpers |
| `session`, `stream`, `worker` | `PlaybackSession` (transport, `PlaybackClock`, hot reload); `StreamState`, one decode worker thread per surface; reaping detached workers |
| `audio_route`, `audio_stream`, `audio_settings` | The mixer voice and Opus soundtrack worker (`audio`); per-surface `VideoAudioSettings` |
| `instance`, `control`, `snapshot`, `filesystem` | `VideoState`, `VideoSurfaceId`, the `VideoSurface` handle; the commands on `VideoState`, `VideoSurfaceError`; `VideoSnapshot`; `FilesystemSources`, `VideoFilesystemSettings` |
| `events`, `error` | `VideoEvent`, `VideoEventQueue`, `flush_video_events`; `VideoPlaybackError`, `VideoErrorCategory`, `VideoPresentationError` |
| `ui`, `authoring` | `VideoUIExtension` and `video_ui_bind_pump` (`ui`); `video_authoring_fragment` |
| `contract`, `workloads` | The media contract, docs only; benchmark workloads (`benchmarks`, tests) |
| `src/engine.rs` | Engine-facing clip loading, metadata, poster decoding, ABI code conversions and backend selection helpers |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `BackendRegistry`: backends in preference order under a
  `BackendPolicy`. `open` returns a decoder and a `Selection` naming the
  chosen `BackendId` and why each earlier one was `Declined`.
- `PlaybackSession`: one playing clip, owning transport, clock, stream
  and voice but no surface identity; `VideoState` maps surfaces to
  sessions and holds the per-world `DecodeBudget`.

## Flow

1. `engine::video_clip_from_bytes` strips the artifact envelope and reads
   `VideoMetadata` through `Av1Backend` directly (`open_canonical`).
2. Each frame acacia-ui runs `VideoUIExtension` over the `<video>`
   elements: apply markup changes, resolve `src` (catalog, then a path
   `FilesystemSources` approves) or the clip `set_source` named, open a
   `PlaybackSession` into `VideoState` and `tick` it: the clock moves (the
   mixer's sample cursor with `audio`) and `StreamState` points at its frame.
3. `StreamState::for_clip` reserves a `DecodeLease`, then
   `VideoClip::open_decoder` asks `default_registry`; the decoder runs on
   a worker thread behind bounded channels.
4. `video_ui_bind_pump` (in `UIDynamicFramePumps`) hands changed planar or GPU
   NV12 frames to acacia-ui-paint (`shaders/ui/ui_image.wgsl`); the update asks
   `FrameDemand` for the windows that show them. `flush_video_events` copies
   events into `Events<VideoEvent>` and the `EngineEventQueue`.

Choosing a decoder: `default_registry` is built once per process from
the backends passed to `install_backends`, in that order, then
`Av1Backend`. `BackendRegistry::open` skips what the policy disallows
(recorded as `Unsupported::Disabled`), asks each `DecodeBackend::probe`
with a `DecodeRequest` built from the clip's metadata, and keeps the
first whose `open` succeeds. `acacia-runtime` installs
`acacia-video-vulkan` on Linux and Windows (on the renderer's native
Vulkan device) and `acacia-video-videotoolbox` on macOS (it serves arm64
macOS, iOS and visionOS); `BackendId::WebCodecs` has no implementation.
A device or clip the hardware backend declines falls through to rav1d.

## Invariants and decisions

1. Exactly one terminal backend, last: `BackendRegistry::new` refuses
   none, several, or one ahead of others. `Av1Backend` probes the media
   only, so what it declines no device plays; the importer asks
   `BackendRegistry::terminal` before preserving a source.
2. Backend crates depend on this one, so the registry cannot name them.
   `install_backends` runs once, before the first `default_registry`;
   installing twice or late is an error, not a no-op.
3. Forcing (`BackendPolicy::force`; `ACACIA_VIDEO_BACKEND` for
   `default_registry`) removes the fallback: a forced backend that fails
   is an error, never a quiet rav1d decode. Conformance runs force.
4. Frames carry 8-bit 4:2:0 planar pixels (`FramePayload::Yuv420Planar`)
   or GPU `Nv12` exchange handles (`FramePayload::GpuNv12`). The shader
   converts colour; `VideoFrame::to_yuv420_planes` reads GPU frames back
   for CPU paths, and `to_rgba8` routes them through it.
5. Every backend runs its timestamps through `FrameTimeline`, and a seek
   drops the frames that end before its target (`SeekLanding`).
6. At most `DecodeBudget::MAX_DECODERS` decoders per `VideoState`, each
   told a fixed thread count and reserved before opening; past the cap a
   surface fails with the retryable `Capacity` category.
7. Teardown never blocks: a dropped `StreamState` detaches an unfinished
   worker, which keeps its lease until it exits; `worker::reap` joins it.
8. Filesystem reads are denied by default. Roots come only from
   `VideoFilesystemSettings` (the `video_filesystem` project setting) or
   `engine::video_allow_filesystem_root`, never from the environment.
9. A compile-time assertion in `src/lib.rs` holds the event, backend
   capability and artifact versions equal to `VIDEO_MANAGED_ABI_VERSION`.
10. On Linux `decode::av1::native` hides rav1d's `dav1d_*` symbols, so an
    FFmpeg in the same process resolves its own libdav1d.
11. Markup and CSS alone place the picture and pick its posters.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-events`,
  `acacia-gpu` (default features off), `acacia-loader`, `acacia-binary`;
  `ui` adds `acacia-ui-mount`, `acacia-ui-paint`, `acacia-ui-style`,
  `acacia-ui-api`, `acacia-api-desc`, `acacia-window`; `audio` adds
  `acacia-audio`; `benchmarks` adds `acacia-node`.
- Never FFmpeg: `just deps copyleft` (`quality.engine-copyleft`) bans
  `ffmpeg-next` from what a game ships. No other `acacia-video-*` crate (a cycle).
- Dependents: `acacia-runtime` (adds `VideoPlugin`, not with `server`),
  `acacia` (as `video`), the other `acacia-video-*` crates, `acacia-dev-docs`.

## Features

- `ui`, `audio` (default): the presenter; mixer routing, the audio clock, and
  the `AudioBusId` and `AudioPriority` a surface's voice takes
  (`VideoAudioSettings::bus`/`priority`, `VideoState::set_audio_bus`/
  `set_audio_priority`, and the C ABI numbers of both in `engine`). `acacia-runtime` and `acacia` take the defaults;
  among the video crates only `acacia-video-import` and `acacia-video-ffi`
  (`audio`) and `acacia-video-editor`'s `world-view` (both) turn them on.
- `authoring`: the data-only `authoring` module, for `acacia-video-editor`,
  `acacia-video-import`, `acacia-dev-docs` and `acacia-editor-integration`.
- `benchmarks`, `counter-benchmarks`: `workloads` and the examples
  `benchmarks.toml` runs; the second adds the measuring allocator that the
  examples with its counts install.

## Testing

- `src/tests/` mirrors the modules; `src/tests/decode/av1` checks fixture
  hashes against `src/decode/fixtures/manifest.json`. `stress_soak` runs the
  generator at `ACACIA_VIDEO_FIXTURE_GENERATOR_PATH` with `--large`.
  `tests/installed_backends.rs` and `tests/late_backend_install.rs` are own
  binaries because installation is process-wide.
- `tests/integration/`: authoring manifest and `#[ignore]`d `video_presentation` (`ui`).
- `src/decode/fixtures/`: the WebM matrix, its rav1d `references` and
  the importer's `author` media, written by `acacia-video-fixtures`, and
  two committed MP4 clips in `contracts`.
- Steps (no breadth step): `video.playback-core` after
  `video.fixture-generator`; `video.packed-lifecycle`;
  `isolation.video-featureless-lint`, `isolation.video-ui-only-lint`,
  `isolation.video-audio-only-lint`; through `gpu.video-presentation`,
  `video.packaged-contract`, `video.decode-conformance`. Benchmarks: `video`.

## Entry points

- `VideoPlugin` (`VideoUIExtension`, `video_ui_bind_pump`, `video-playback` shutdown), `install_backends`; benchmark examples.
- `script`: opt-in script surface re-exporting `VideoState` (the commands and `snapshot`, each taking the `VideoSurface` handle `surface_of` finds from a UI element), `VideoClip`, `VideoSnapshot`, `VideoEvent`, errors and enums; `engine`: clip loading, ABI codes, selection helpers and the `VideoState` operations other engine crates perform (`video_open`, `video_observe`, `video_allow_filesystem_root`, ...).
