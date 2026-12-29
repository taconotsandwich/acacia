# acacia-rhi-ash

The native Vulkan backend of the RHI: an `RhiBackendFactory` and an
`RhiDevice` written directly on `ash` and `gpu-allocator`, the default
GPU backend on Linux and Windows.

Package: none. Zone: runtime.

## Responsibilities

- Implements `acacia-rhi` on Vulkan: adapters, devices, resources, shaders,
  pipelines, ordered submissions with automatic barriers, readback,
  timestamps, swapchain presentation, and Unix shared textures.
- Owns `AshBackendAbi`: the `ASHA` encoding `acacia-shader-aot` writes
  into SPIR-V artifacts and the device checks before module creation.
- Lends raw handles to Vulkan Video via `VulkanInterop` (`texture_image`,
  `queue_video_frame_sync`) and opens an AV1 decode queue when present.
- Knows nothing of the engine's frame, render graph or ECS; `acacia-gpu`
  selects it and drives it through the RHI traits only.

## Layout

| Module | Responsibility |
|---|---|
| `abi`, `error` | `AshBackendAbi`, `VulkanTarget`, the per-entry `VulkanEntryPointExtension`; `src/abi/codec.rs` encodes and decodes the `ASHA` bytes, `src/abi/error.rs` holds `AshAbiError`, `src/abi/reflection.rs` holds `VulkanShaderReflection`; `AshShaderError` |
| `vulkan::factory`, `instance`, `adapter`, `features`, `limits`, `formats` | `AshBackendFactory`; the instance and its surface extensions; which physical devices are advertised and the `AdapterInfo` and capabilities projected from them; format probing |
| `vulkan::device`, `device_setup`, `device_rhi` | `VulkanDevice` and its `DeviceOwner`: queue family, extensions, enabled features, object tables; the thin `RhiDevice` dispatch |
| `vulkan::allocation`, `memory`, `resources`, `image`, `mappings` | `DeviceAllocator` over `gpu-allocator`, allocations placed by `MemoryIntent`, buffers, textures, views and samplers, RHI-to-Vulkan enum mappings |
| `vulkan::staging`, `direct_writes`, `readback`, `transfer`, `transfer_layout` | The staging pool, host writes applied in place, buffer readback, copy recording and buffer-image layouts |
| `vulkan::shaders`, `shader_reflection`, `shader_interfaces` | Module creation and the checks before it; the reflection baked into the ABI (`bake_ash_shader_reflection` with `authoring`) |
| `vulkan::bindings`, `descriptor_pools`, `pipelines`, `render_pipelines`, `compute`, `pipeline_validation`, `render_pipeline_validation`, `pipeline_mappings` | Bind groups and shared descriptor pools (transient ring and persistent pools), pipeline layouts, compute and graphics pipelines and reflection validation |
| `vulkan::pipeline_cache`, `pipeline_feedback` | The on-disk Vulkan pipeline cache; creation-feedback rows for `ACACIA_PIPELINE_PROFILE` |
| `vulkan::barriers` | Lowers an `AccessPlan` in place with rollback over tracked buffer ranges and image layouts; present and shared ownership |
| `vulkan::recording`, `render`, `render_attachments`, `pass_state`, `queries`, `resolver` | Records one submission's transfer, compute and dynamic-rendering commands; query pools; the `ValidationResolver` over the device tables |
| `vulkan::submission`, `submission_lifetime` | Submit, poll and wait; fences, pooled resettable command pools and in-flight retained resources |
| `vulkan::surface`, `surface_config`, `surface_mappings`, `surface_platform`, `surface_submission`, `surface_types` | Platform surfaces, swapchains, acquisition, two-back present pacing, deferred swapchain retirement |
| `vulkan::sharing` | Textures exported and imported as opaque file descriptors |
| `vulkan::interop`, `video_decode_queue`, `video_sync` | `VulkanInterop` (`texture_image`, `queue_video_frame_sync`); AV1 decode queue; pending video semaphore waits & QF acquires |

## Key types

- `AshBackendFactory`: creates `VulkanInstance` once, lists adapters and
  opens `VulkanDevice` after checking `AdapterRequest` capabilities.
- `VulkanDevice`: the `RhiDevice`; keeps per-kind `Table`s, submission,
  barrier and staging state, descriptor pools, and `Arc<DeviceOwner>`
  (`ash::Device`, `DeviceAllocator`, queue, pipeline cache).
- `AshBackendAbi`: target versions, per-entry bindings and constants, and
  the `VulkanShaderReflection` (payload digest, required features,
  bindings, sampling pairs, interfaces) the device trusts at load.
- `VulkanInterop`: borrowed instance, device, physical device and queue
  handles behind a retained `Arc<dyn RhiDevice>`; `with_render_queue`
  and `with_video_queue` run under the device's submission gate.

## Flow

A submission runs under `api_gate`. With `submit-validation` it is
validated first; completed submissions are reaped; `collect_access_plan`
builds the plan and render-pass hazards are rejected; host-visible
buffers no submission still uses take their writes in place. The
barrier state is lowered (`lower_with_video` primes video-synced
textures to `SHADER_READ_ONLY_OPTIMAL`), `record_submission` records any
video queue-family acquire and one command buffer, and `vkQueueSubmit`
waits on pending video semaphores before signaling a fresh fence. Only
then are barrier state and consumed video syncs committed and the
submission queued. `poll` retires signalled fences in order and
`PollMode::WaitFor` waits with no lock held, then saves pipeline cache.
`present_surface_frame` and `discard_surface_frame` submit and retire
immediately, wait outside `api_gate` on the presentation two frames back,
and then advance the descriptor pool ring; `configure_surface` retires
the old swapchain on a later submission instead of idling the device.

## Invariants and decisions

1. One queue family with graphics and compute, one queue. Every
   submission, present, interop queue use and object creation but
   pipelines (which take the pipeline-cache lock) runs under `api_gate`,
   so barrier state commits in the order the queue runs submissions. A
   decode family shared with rendering reuses that queue.
2. Every native object holds an `Arc<DeviceOwner>`, and every in-flight
   submission retains the objects it records, so `destroy` only removes
   a table entry. `VulkanDevice` waits idle on drop; `DeviceOwner` drops
   the allocator before `vkDestroyDevice`.
3. Advertised adapters offer Vulkan 1.1 or later, dynamic rendering and
   separate depth/stencil layouts; the instance asks for at most 1.2 and
   enables no layers. Others are not listed.
4. A shader is refused unless it is a Vulkan SPIR-V artifact with
   nonzero digests, an `ASHA` ABI of the expected version and interface
   digest, a target inside the device's API and SPIR-V range, only
   capabilities the device enabled, and a payload whose SHA-256 matches
   the baked reflection. Reflection is baked offline, so the runtime
   links no `naga`.
5. What the backend does not implement is `RhiError::Unsupported`, never
   ignored: render and compute pass timestamp writes and occlusion
   queries.
6. The pipeline cache is keyed by vendor, device, driver, cache UUID, OS
   and arch via `DiskPipelineCache`, loaded on header match, and saved
   after 16 creations or two seconds.
7. Memory types follow `MemoryIntent`, falling to the next type on heap
   exhaustion; OOM on a lost device reports `ERROR_DEVICE_LOST`. Shared
   blocks count against `maxMemoryAllocationCount`.
8. `TextureFormat::Nv12` is one non-disjoint `G8_B8R8_2PLANE_420_UNORM`
   image (`MUTABLE_FORMAT`) viewed and copied per plane (`PLANE_0`,
   `PLANE_1`). Its planes share one layout, so barriers take the colour
   aspect; it is advertised for sampling and copies only.
9. Shared descriptor pools omit `FREE_DESCRIPTOR_SET` and reset in whole
   once `live_sets == 0`. `BindGroupLifetime::Transient` allocates from
   the per-frame ring and panics in debug builds if a set outlives two
   ring cycles of completed pass or present submissions;
   `BindGroupLifetime::Persistent` allocates from persistent pools sized
   for 256 PBR sets each.

## Dependencies

- `acacia-rhi`, `acacia-core`, `acacia-paths` (pipeline cache files),
  `acacia-vulkan-host` and `acacia-vulkan-video-capabilities`; `ash`,
  `gpu-allocator`, `spirv`, `sha2`, `postcard`, `serde`,
  `raw-window-handle`, `thiserror`; `naga` with `authoring`.
- Must not depend on another RHI backend (`validate_host_graph`).
- Dependents: `acacia-gpu`, `acacia-video-vulkan`, `acacia-shader-aot`
  and `acacia-shader-test-support` (`authoring`).

## Features

- `submit-validation` (default): runs `OrderedSubmission::validate`
  before lowering. `acacia-gpu` forwards its own `submit-validation`.
- `authoring`: `encode_ash_backend_abi`, `bake_ash_shader_reflection`
  and SPIR-V interface reflection over `naga`, for the shader compiler. A
  tooling feature under `edge-feature-purity`, and refused in runtime
  host graphs by `validate_host_graph`.

## Testing

- Unit tests under `src/tests/`, one module per backend module. The
  `live_device` gate skips without a Vulkan loader or device unless
  `ACACIA_REQUIRE_GPU=1`; `memory_fixtures` hold discrete, integrated,
  CPU and small-BAR memory layouts; the presentation tests open an Xlib
  window through `libloading` on Linux; `src/tests/abi/codec` covers the
  `ASHA` format.
- Steps: `breadth.acacia-rhi-ash`; `gpu.rhi-ash-library` runs the
  library tests on a Linux x86-64 GPU host. `SOURCE_HOSTS` in
  `crates/acacia-dev-catalog/src/gpu_sources.rs` pins the interop tests
  to that host.

## Entry points

- `AshBackendFactory`, registered as the `ash` backend in
  `crates/acacia-gpu/src/selection.rs`.
- `VulkanInterop::from_rhi`, for `acacia-video-vulkan`.
- `decode_ash_backend_abi`, and with `authoring`
  `encode_ash_backend_abi` and `bake_ash_shader_reflection`.
