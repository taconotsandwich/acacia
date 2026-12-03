# acacia-vulkan-host

Vulkan Video facts read straight from `ash`: which device extensions AV1
decode needs, which queue families decode AV1, and what a device reports
for the AV1 Main 8-bit 4:2:0 profile.

Package: none. Zone: runtime.

## Responsibilities

- Owns the AV1 decode extension list (`AV1_DECODE_EXTENSIONS`), the
  queue-family scan, the video queue version rule and the capability
  query, so the engine backend and the CI probe read devices the same way.
- Creates no instance and no device, and knows nothing of the RHI: it
  takes `ash` handles its caller owns and returns plain Vulkan values.

## Layout

| Module | Responsibility |
|---|---|
| crate root | Every item; `src/tests/mod.rs` holds the unit tests |

## Key types

- `VideoQueueFamily`: one queue family's flags, queue count and codec
  operations; `decodes_av1` asks for a queue, `VIDEO_DECODE_KHR` and
  `DECODE_AV1` together.
- `Av1DecodeCapabilities`: the video, decode and AV1 capability values
  copied out of the query's output chain.

## Invariants and decisions

1. `query_av1_video_capabilities` returns `ERROR_EXTENSION_NOT_PRESENT`
   for a device without every extension in `AV1_DECODE_EXTENSIONS`, so
   the query never runs on a device that cannot read its structures.
2. `is_unsupported_video_profile_result` names the five profile results
   that mean "not supported"; any other error is a failure.
3. `video_queue_dependencies_available` accepts Vulkan 1.3, or 1.1 with
   `VK_KHR_synchronization2`.
4. The functions that touch handles are `unsafe`: the caller keeps the
   instance, physical device and loader live for the call.

## Dependencies

- `ash` only. `dependency_contract` lists it among the utility crates of
  `ci_tools_do_not_link_engine_crates`, which may depend on no other
  workspace crate, so the dev tools can link it.
- Dependents: `acacia-vulkan-video-capabilities`, `acacia-rhi-ash`
  (decode queue setup) and `acacia-dev-probe`.

## Testing

- `src/tests/mod.rs` covers the unsupported-profile results, the version
  rule and `decodes_av1` without a device.
- Steps: `breadth.acacia-vulkan-host`; on a device through
  `gpu.rhi-ash-library`.

## Entry points

None.
