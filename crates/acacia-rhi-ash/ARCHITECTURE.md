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
| `abi`, `error` | `AshBackendAbi`, `VulkanTarget`, `VulkanEntryPointExtension`; `src/abi/codec.rs` (`ASHA` codec), `src/abi/error.rs` (`AshAbiError`), `src/abi/reflection.rs` (`VulkanShaderReflection`); `AshShaderError` |
| `vulkan::factory`, `instance`, `adapter`, `features`, `limits`, `formats` | `AshBackendFactory`; the shared `VulkanInstance` and surface extensions; adapter filtering, `AdapterInfo`, capabilities and format probing |
| `vulkan::device`, `device_setup`, `device_rhi` | `VulkanDevice` and `DeviceOwner`: queue family, extensions, enabled features, object tables; `RhiDevice` dispatch |
| `vulkan::allocation`, `memory`, `resources`, `image`, `mappings` | `DeviceAllocator` over `gpu-allocator`, `MemoryIntent` placement, buffers, textures, views, samplers and enum mappings |
| `vulkan::staging`, `direct_writes`, `readback`, `transfer`, `transfer_layout` | Staging pool, in-place host writes, buffer readback, copy recording and buffer-image layouts |
| `vulkan::shaders`, `shader_reflection`, `shader_interfaces` | Shader module validation and creation; baked reflection (`bake_ash_shader_reflection` with `authoring`) |
| `vulkan::bindings`, `descriptor_pools`, `pipelines`, `render_pipelines`, `compute`, `pipeline_validation`, `render_pipeline_validation`, `pipeline_mappings` | Bind groups, shared descriptor pools (transient ring and persistent pools), pipeline layouts, compute and graphics pipelines and reflection checks |
| `vulkan::pipeline_cache`, `pipeline_feedback` | On-disk Vulkan pipeline cache; creation-feedback rows for `ACACIA_PIPELINE_PROFILE` |
| `vulkan::barriers`, `recording`, `render`, `render_attachments`, `pass_state`, `queries`, `resolver` | `AccessPlan` barrier lowering with rollback; transfer, compute and dynamic-rendering recording; query pools; `ValidationResolver` |
| `vulkan::submission`, `submission_lifetime` | Submit, poll and wait; fences, pooled resettable command pools and in-flight retained resources |
| `vulkan::surface`, `surface_config`, `surface_mappings`, `surface_platform`, `surface_submission`, `surface_types` | Platform surfaces, swapchains, acquisition, two-back present pacing, deferred swapchain retirement |
| `vulkan::sharing`, `interop`, `video_decode_queue`, `video_sync` | Opaque-FD shared textures; `VulkanInterop` (`texture_image`, `queue_video_frame_sync`), AV1 decode queue, pending video semaphore waits and QF acquires |

## Key types

- `AshBackendFactory`: shares one pre-enumerated `VulkanInstance` across
  the process, lists adapters and opens `VulkanDevice` after checking
  `AdapterRequest` capabilities.
- `VulkanDevice`: the `RhiDevice`; keeps per-kind `Table`s, submission,
  barrier and staging state, descriptor pools, and `Arc<DeviceOwner>`
  (`ash::Device`, `DeviceAllocator`, queue, pipeline cache).
- `AshBackendAbi`: target versions, per-entry bindings and constants, and
  `VulkanShaderReflection` (payload digest, required features, bindings,
  sampling pairs, interfaces) trusted at load.
- `VulkanInterop`: borrowed instance, device, physical device and queue
  handles behind a retained `Arc<dyn RhiDevice>`; `with_render_queue` and
  `with_video_queue` run under `api_gate`.

## Flow

A submission runs under `api_gate`. With `submit-validation` it validates
first; completed submissions are reaped; `collect_access_plan` builds the
plan and rejects render-pass hazards; idle host-visible buffers take writes
in place. Barriers lower (`lower_with_video` primes video-synced textures to
`SHADER_READ_ONLY_OPTIMAL`), `record_submission` records video queue-family
acquires and one command buffer, and `vkQueueSubmit` waits on pending video
semaphores before signaling a fence. Only then do barrier state and video
syncs commit and the submission queues. `poll` retires signaled fences in
order; `PollMode::WaitFor` waits outside `api_gate`, then saves the pipeline
cache. `present_surface_frame` and `discard_surface_frame` submit and retire
immediately, wait outside `api_gate` on the present two frames back, then
advance the descriptor pool ring; `configure_surface` retires the old
swapchain on a later submission instead of idling the device.

## Invariants and decisions

1. One queue family with graphics and compute, one queue. Every submission,
   present, interop queue use and object creation except pipelines (which
   take the pipeline-cache lock) runs under `api_gate`, so barrier state
   commits in queue order. A decode family shared with rendering reuses that
   queue.
2. Every native object holds an `Arc<DeviceOwner>`, and every in-flight
   submission retains recorded objects, so `destroy` only removes a table
   entry. `VulkanDevice` waits idle on drop; `DeviceOwner` drops the
   allocator before `vkDestroyDevice`.
3. Advertised adapters offer Vulkan 1.1 or later, dynamic rendering and
   separate depth/stencil layouts; the instance asks for at most 1.2 and
   enables no layers. Others are not listed.
4. `VulkanInstance::shared` holds one process-wide instance, never dropped.
   Initialization runs one `vkEnumeratePhysicalDevices` call before
   publishing so the Vulkan loader unloads drivers without physical devices
   before any device opens; physical device handles are discarded so later
   enumerations see GPU changes. Failed initialization is not cached and the
   next call retries. Loader 1.4.341.0's `loader_get_icd_and_device` reads
   global instance and device lists under `loader_global_instance_list_lock`
   alone while `vkCreateDevice` and `vkDestroyDevice` mutate them under
   `loader_lock` alone, so `vkGetDeviceProcAddr` and `vkCreateSwapchainKHR`
   can still race device creation or destruction, and the first call of one
   Vulkan backend can overlap a live device of another backend.
5. Shaders must be Vulkan SPIR-V with nonzero digests, an `ASHA` ABI of the
   expected version and interface digest, a target inside the device's API
   and SPIR-V range, only enabled capabilities, and a payload matching the
   baked SHA-256. Reflection bakes offline, so runtime links no `naga`.
6. Unimplemented operations return `RhiError::Unsupported`, never ignored:
   pass timestamp writes and occlusion queries.
7. The pipeline cache keys on vendor, device, driver, cache UUID, OS and
   arch via `DiskPipelineCache`, loads on header match, and saves after 16
   creations or two seconds.
8. Memory types follow `MemoryIntent`, falling to the next type on heap
   exhaustion; OOM on a lost device reports `ERROR_DEVICE_LOST`. Shared
   blocks count against `maxMemoryAllocationCount`.
9. `TextureFormat::Nv12` is one non-disjoint `G8_B8R8_2PLANE_420_UNORM`
   image (`MUTABLE_FORMAT`) viewed and copied per plane (`PLANE_0`,
   `PLANE_1`). Its planes share one layout, so barriers take the colour
   aspect; it is advertised for sampling and copies only.
10. Shared descriptor pools omit `FREE_DESCRIPTOR_SET` and reset in whole
    once `live_sets == 0`. `BindGroupLifetime::Transient` allocates from the
    per-frame ring and panics in debug builds if a set outlives two ring
    cycles of completed pass or present submissions;
    `BindGroupLifetime::Persistent` allocates from pools of 256 PBR sets.

## Dependencies

- `acacia-rhi`, `acacia-core`, `acacia-paths` (pipeline cache),
  `acacia-vulkan-host`, `acacia-vulkan-video-capabilities`; `ash`,
  `gpu-allocator`, `spirv`, `sha2`, `postcard`, `serde`,
  `raw-window-handle`, `thiserror`; `naga` with `authoring`.
- Must not depend on another RHI backend (`validate_host_graph`).
- Dependents: `acacia-gpu`, `acacia-video-vulkan`, `acacia-shader-aot`,
  `acacia-shader-test-support` (`authoring`).

## Features

- `submit-validation` (default): runs `OrderedSubmission::validate` before
  lowering (`acacia-gpu` forwards its own `submit-validation`).
- `authoring`: `encode_ash_backend_abi`, `bake_ash_shader_reflection` and
  `naga` SPIR-V reflection for shader compilers. Tooling feature under
  `edge-feature-purity`; refused in runtime graphs by `validate_host_graph`.

## Testing

- Unit tests under `src/tests/`, one module per backend module.
  `live_device` skips without a Vulkan loader or device unless
  `ACACIA_REQUIRE_GPU=1`; `memory_fixtures` cover discrete, integrated, CPU
  and small-BAR layouts; presentation tests open an Xlib window via
  `libloading` on Linux; `src/tests/abi/codec` covers `ASHA`.
- Steps: `breadth.acacia-rhi-ash`; `gpu.rhi-ash-library` runs library tests
  on a Linux x86-64 GPU host (`SOURCE_HOSTS` in
  `crates/acacia-dev-catalog/src/gpu_sources.rs` pins interop tests there).

## Entry points

- `AshBackendFactory` (`ash` backend in `crates/acacia-gpu/src/selection.rs`).
- `VulkanInterop::from_rhi` (for `acacia-video-vulkan`).
- `decode_ash_backend_abi`; with `authoring`, `encode_ash_backend_abi` and
  `bake_ash_shader_reflection`.
