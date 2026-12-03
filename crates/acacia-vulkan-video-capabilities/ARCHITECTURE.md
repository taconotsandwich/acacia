# acacia-vulkan-video-capabilities

The Vulkan Video decode-profile probe shared by the two Vulkan-capable
RHI backends: it answers `RhiDevice::video_decode_profile_support` from
an existing Vulkan instance and physical device.

Package: none. Zone: runtime.

## Responsibilities

- Turns the `acacia-vulkan-host` queries into the RHI's answer: a
  `Fact<bool>` per `VideoDecodeProfile`, or an `RhiError::Backend` for a
  Vulkan call that failed.
- Sits below `acacia-rhi-ash` and `acacia-rhi-wgpu` so neither links the
  other. A release player links exactly one backend crate, which the
  release-graph check in `acacia-build` (`RHI_BACKEND_PACKAGES`) enforces.
- Creates no Vulkan object; the backend lends its handles for one
  synchronous call.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `video_decode_profile_support` and its private helpers; `src/tests/mod.rs` holds the unit tests |

## Key types

- `video_decode_profile_support`: the one public function. It clamps the
  API version to Vulkan 1.3 and matches on `VideoDecodeProfile`, whose
  only profile is `Av1Main8Bit420`.

## Invariants and decisions

1. Missing prerequisites are an exact `false`, not an error: the video
   queue dependencies, the three AV1 decode extensions and an AV1 decode
   queue family are checked before the capability query runs.
2. A profile result in `is_unsupported_video_profile_result` is an exact
   `false`; any other failure is `RhiError::Backend` with
   `BackendId::VULKAN`, shaped like the ash backend's own Vulkan errors.
3. The caller guarantees the handles are live and that `api_version`
   does not exceed what the loader and device offer; the function is
   `unsafe` for that reason.

## Dependencies

- `acacia-rhi` (result types), `acacia-vulkan-host` (queries), `ash`.
- Dependents: `acacia-rhi-ash` and `acacia-rhi-wgpu`
  (`crates/acacia-rhi-wgpu/src/vulkan_interop.rs`, through wgpu's Vulkan
  HAL on Linux, Android and Windows).

## Testing

- `src/tests/mod.rs` checks the mapping from Vulkan results to exact
  support and backend errors without a device.
- Steps: `breadth.acacia-vulkan-video-capabilities`; on a device through
  `gpu.rhi-ash-library`.

## Entry points

None.
