# acacia-video-ffi

The C ABI that C# scripts use for video: `extern "C"` exports that read
and drive the `<video>` surfaces of `acacia-video` through a surface
token.

Package: `acacia-video`. Zone: runtime.

## Responsibilities

- Exports the element-to-surface lookup, the one-instant snapshot read,
  transport, audio routing and source overrides. Every command goes
  through the typed `VideoSurface` control, reached with
  `acacia_video::engine::video_surface`; the crate holds no playback
  state of its own.
- Video lifecycle events reach C# through the engine event queue, which
  `acacia-video` publishes to; this crate exports no event function.

## Layout

| Module | Responsibility |
|---|---|
| `video_control` | Every export, `with_surface`, and the parked snapshot message |
| `video_abi` | `VIDEO_ABI_VERSION` and `require_video_abi` |
| `ffi_types` | Includes `src/ffi_types_video.rs`, written by `acacia-bindgen` from `api/video.toml` |

## Key types

- `FfiVideoSnapshot`: `VideoSnapshot` flattened into one fixed-layout
  record, with `FfiVideoReadiness`, `FfiVideoPlaybackState`,
  `FfiVideoBackend` and `FfiVideoErrorCategory` codes.
- `DOMAIN_FFI_EXPORTS`: the export table `domain_ffi_exports!` builds.

## Invariants and decisions

1. A surface is named by a `VideoSurfaceToken`. `acacia_video_surface_of`
   finds it from the UI element presenting it, the same token the
   surface's events carry. An element presenting none, or a token that
   resolves to no surface, is `InvalidHandle`, never a quiet no-op.
2. `acacia_video_read_snapshot` reads every field at once, so a position
   is never paired with a state from another instant. The failure text
   cannot fit the record: each read parks it, empty when there is none,
   and `acacia_video_snapshot_message` copies it out.
3. The snapshot checks the caller's ABI version against
   `VIDEO_MANAGED_ABI_VERSION` before touching the output, and a compile-time
   block in `src/video_control.rs` holds every field offset and the
   72-byte size.
4. Malformed arguments are refused: a null or nil clip id, a null
   output slot or a negative buffer length.

## Dependencies

- `acacia-video` without default features but with `audio`, which holds
  the typed bus and priority the audio routing exports set;
  `acacia-ffi-abi`, `acacia-scripting-core`.
- Dependent: `acacia-runtime`, through its `acacia-video` feature.

## Testing

- `src/tests/video_control` drives each export against a world holding a
  `VideoState`; `src/tests/video_events` drains events through
  `acacia_events_drain` and checks the generated codes against the
  engine's.
- Steps: `breadth.acacia-video-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`; C# calls them from
  `dotnet/Acacia/Engine/Video/VideoSurface.cs`.
- `register` retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
