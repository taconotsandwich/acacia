# acacia-gpu

The engine's GPU layer over `acacia-rhi`: it opens a device on a backend the build links, wraps RHI
handles in shared objects with a wgpu-shaped API, and provides the ECS resources renderers share.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Links the native backend of each desktop target (`acacia-rhi-metal` on macOS, `acacia-rhi-ash` on Linux
  and Windows) and `acacia-rhi-wgpu` everywhere else or by feature; ranks adapters and opens the `GpuDevice`.
- Owns the object API renderers record with (`Buffer`, `Texture`, `CommandEncoder`, `RenderPass`, ...),
  submitted as RHI `CommandPacket`s.
- Owns the shared GPU resources (stores, pools, `PipelineCache`, uploads, surfaces, readback) and, with
  `compute`, script-facing compute shaders.
- Compiles no shaders: a `ShaderModuleDescriptor` carries a compiled `ShaderArtifactPackage`.

## Layout

| Module | Responsibility |
|---|---|
| `selection`, `adapter` | `GraphicsConfig`, `LinkedBackend`, `linked_backend`, adapter ranking and `SelectionDiagnostics`; the software-adapter policy read from `ACACIA_GPU_TEST_ADAPTER` |
| `device` | `GpuDevice`: object creation, `write_buffer`, `submit`, `submit_ordered`, polling, `read_buffer`; completion tracking in `src/device/completion.rs` |
| `api` | Shared RHI objects, descriptors, `CommandEncoder`, `RenderPass`, `ComputePass`, `ShaderArtifactPackage` |
| `handle`, `buffer_store`, `texture_store`, `bind_group_store`, `shader_module_store`, `sampler_cache` | `GpuBufferId`, `GpuTextureId` and the other handle aliases; the ECS stores that own the objects behind them in a crate-private `SlotMap` |
| `buffer_pool`, `texture_pool` | Reuse of released buffers and textures; `evict_stale` drops idle ones; `alias_scope` (`TextureAliasScope`, `BufferAliasScope`) handles intra-frame reuse of retired handles with matching descriptors, which stay checked out until released |
| `pipeline_cache` | `PipelineCache`: shared bind group layouts, pipelines keyed by descriptor, the background compiler |
| `frame_upload_batch`, `upload_snapshot`, `frame_slots`, `streamed_buffer` | CPU writes: one transfer packet per frame, uploads skipped when bytes match, per-frame copies of rewritten buffers |
| `surface` | `Surface` and `SurfaceFrame`; the swapchain format for a `ColorSpace` and the presentation mode for a window's `PresentMode`; presentation inside a submission |
| `texture_exchange`, `shared_texture` | `TextureProducer`, `TextureConsumer`, `ExchangeView` (`Whole` / `TwoPlane` for `Nv12`) on one device; on macOS `GpuDevice::import_nv12_surface` pairs a decoder surface's own R8/RG8 plane textures in one immutable slot, sampled in place; exported texture memory |
| `readback`, `timestamp_query` | `ReadbackRegistry` (`ReadbackEntry`), `TextureReadbackQueue` (`execute_texture_readbacks`), `BufferReadbackQueue` (`execute_buffer_readbacks`), script `GpuReadbackRequest`, `read_texture_rgba8`, `read_exchange_nv12`; `TimestampQueryPool` |
| `texture_format`, `runtime_texture`, `runtime_render_texture`, `runtime_info` | Script-facing `TextureFormat` (color and depth variants), `RuntimeTextureRegistry` (`RuntimeTextureEntry`, whose pixels read and write as the linear `Vector4` a shader reads, `RuntimeTextureError`, pixel-write `revision`), and `RuntimeRenderTextureRegistry` (`RuntimeRenderTextureEntry`, `RuntimeRenderTextureError`, pass/blit/compute-storage `revision` via `mark_written`); internal `GraphicsRuntimeInfo` |
| `compute_shader`, `compute_buffer`, `dropped_handles` | `DroppedHandles`, `FinalizerRouter`, `RegisteredDroppedHandles`, `FinalizeOutcome` for owners and off-thread finalizers that cannot reach their registry; with `compute`: `ComputeShaderRegistry`, `ComputeKernel` and `ComputeInput` handles, with `input_name` for the WGSL name an input was found by, `ComputeInputError`, `ComputeQueueError`, `reload_package`, `ComputeBufferRegistry` (at most `MAX_COMPUTE_BUFFER_BYTES`), `ComputeDispatchQueue` (`PendingDispatch`, `ComputeDispatchSize`, `check_indirect_arguments`, `execute_compute_dispatches`, `record_compute_dispatch_into_pass`) |
| `plugin` | `GpuPlugin`, `GpuComputePlugin`, and headless-safe `drain_dropped_textures_system` / `drain_dropped_compute_objects_system` |
| `src/script.rs`, `src/engine.rs` | Opt-in script re-exports; engine-only state (`RuntimeRenderTextureState`, `RuntimeTextureState`) and RHI/u8/depth/storage format conversions, the number each texture error has in C# |
| `test_helpers` | Hidden: the process-wide test device (`try_init_gpu`), `ACACIA_REQUIRE_GPU`, probe classification, `GpuFacts` (the adapter identity tests and benchmarks record), exit teardown, `CompilerBlock` (holds the background compiler so a test sees pipelines pending) |

## Key types

- `GpuDevice`: a cloneable ECS resource over one `RhiDevice`. Clones share the device, its latest
  submission, completion progress and device-lost flag; `GpuDeviceId` is the same for every clone.
- `Buffer`, `Texture` and the other `api` objects: clones share one RHI handle, destroyed by `destroy` or
  the last drop. Equality is identity.
- `CommandBuffer`: one `CommandPacket` plus the objects its commands
  reference, held until `submit` has handed the packet to the backend.
- `GraphicsConfig`: the backend preference, `AdapterSelection` and `BackendRequirements` a device opens with.

## Flow

1. Opening: `GpuDevice::new_with_config` resolves `GraphicsConfig` to a
   linked backend. It enumerates adapters and rejects those reporting
   another `BackendId`, those `software_adapter_admits` refuses and those
   whose capabilities miss the requirements. It ranks the rest by power
   preference, device class and fact quality, then opens the first that
   succeeds. Every attempt lands in `SelectionDiagnostics`; when none
   opens the result is `GpuError::NoAdapter`.
2. Submitting: a `CommandEncoder` records; `finish` gives a `CommandBuffer`. `submit` sends one packet,
   `submit_ordered` several in one `OrderedSubmission`. A frame marked by
   `schedule_present_with_submission` presents in the first submission that references its texture.
3. Each frame under `GpuPlugin`: `Phase::PreRender` evicts idle pooled objects (3 frames) and runs `ComputeDispatch`; `Phase::Render` submits
   `FrameUploadBatch`; `TextureReadback`, `BufferReadback`, `TextureRelease` and `ComputeRelease` run as frame-end systems (`Phase::PostRender` on rendered frames and `end_unrendered_frame` on update-only frames, with `TextureReadback` before `TextureRelease` and `BufferReadback` before `ComputeRelease`); idle frames skip mutable writes.
4. Completion: `poll`, `wait_for` and `poll_wait` record progress; texture
   exchange sampling starts one lazy `gpu-submission-completions` waiter.

## Invariants and decisions

1. A backend the build does not link is an error, not a fallback:
   `GpuError::UnlinkedBackend`.
2. `RhiError::DeviceLost` from any call sets the flag every clone reads
   through `is_device_lost`; completion queries fail from then on.
3. One process-wide `pipeline-compiler` thread (inline on wasm32) serves
   every device, which bounds transient driver memory. A lookup inside
   `PipelineCache::rendering` returns `GpuError::PipelineNotReady` until the
   pipeline exists; `warmup` and `with_pipeline_waiting` wait instead.
   `invalidate_shader` drops a module's compilations, queued ones included.
4. A `PipelineCache` serves the first device it is used with and refuses
   any other. Bind group layouts are shared by their sorted entries.
5. A write to a buffer no submission uses lands in place in host-visible memory; any other write is staged
   behind the frames still reading. `FrameSlots` and `StreamedBuffer` hand each frame a copy the GPU is done
   with. A backend that does not track buffer use reports every buffer busy, so slots grow to their limit.
6. `FrameUploadBatch` keeps each destination buffer alive until it
   submits, and consumes its writes even when validation fails.
7. Texture exchange: `texture_exchange_over` builds `ExchangeView::TwoPlane`
   (`Plane0`/`R8Unorm`, `Plane1`/`Rg8Unorm`) for `Nv12` and `Whole`
   otherwise. `mark_lent` protects published frames outside `latest`; a
   slot waits for sampling submissions to finish before reuse (2–3 slots).
8. `ReadbackRegistry::attach_texture` and `ReadbackEntry::from_buffer_read` submit their GPU copies before returning,
   so later writes, destruction or presentation come after; only mapping runs on an `acacia-gpu-readback` thread. Without threads the request fails.
9. `GraphicsRuntimeInfo` holds no device or command handle: callers reading it cannot submit work.
10. A surface in linear color space keeps an sRGB swapchain format; gamma takes the same layout without sRGB. A surface is configured in its window's `PresentMode` when it is made, and a mode it lacks falls back in the order `PresentMode` documents, which always holds `Fifo`.
11. An indirect dispatch reads its three `u32` workgroup counts from a compute buffer, any of which can hold them,
    at a 4-byte aligned offset. `check_kernel` checks active buffer, sampled and storage texture bindings when
    a dispatch is queued, and `check_indirect_arguments` runs at queue and dispatch time; `compute_dispatch_system`
    skips a failing dispatch, logs each `(shader, binding, reason)` once, and leaves the rest to run. The C ABI
    and the Rust twins in `acacia-compute` validate parameters and dispatches through these same functions.
12. The script `GpuReadbackRequest` maps on a worker thread and frees its data when dropped; its bytes
    come in a new vector or, with `get_data_into`, in one the caller reuses. Every failed readback has a `ReadbackError`.
13. Dropped script owners and off-thread finalizers push handles onto their registry's `DroppedHandles` (routed by 16-bit generation salt through `FinalizerRouter`, unregistering on drop): `drain_dropped_compute_objects_system` destroys compute objects and readbacks in `ComputeRelease`, `drain_dropped_textures_system` destroys textures in `TextureRelease`, and `RenderCorePlugin` drains readbacks before captures and in `PostRender`.
14. Scripts choose texture sizes and `TextureStore::create` panics on a size the RHI refuses, so
    `RuntimeTextureRegistry::create` returns a `RuntimeTextureError` for a zero side, a non-runtime format,
    a byte size past `usize`, a side past the given `GraphicsLimits` or pixels the allocator refuses.
    Render textures check sides too, and neither registry makes a GPU texture past the device's limit.
15. A compute storage texture binding is write-only and 2D, of a format every backend stores to
    (`texture_format_supports_storage`); it takes a single-sample texture of that format. Sampled bindings hold
    any `TextureRef`; asset ones resolve in the host and release in `ComputeRelease`. Direct dispatch binds the
    named render texture; graph dispatch binds the write of that name, else that render texture.
16. `ComputeKernel` and `ComputeInput` are a shader and a slot in its lists of names, which `reload_package` only adds to, so handles outlive a reload.

## Dependencies

- `acacia-rhi` and one or two backends per target; `acacia-core`, `acacia-ecs`, `acacia-app`.
  External: `bytemuck`, `thiserror`, `pollster`, `tracing`; `web-time` and `web-sys` on wasm32.
- `dependency_contract` keeps `acacia-zone` off it (`zone_core_forbids`).
- Dependents: about fifty crates, among them `acacia-render`,
  `acacia-render3d`, `acacia-shader`, `acacia-material`, `acacia-ui`,
  `acacia-runtime`, `acacia`, the `-shader-aot` and editor crates.

## Features

- `submit-validation` (default): enables the backends' `submit-validation`.
- `compute`: the compute modules and `GpuComputePlugin`; turned on by
  `acacia-shader`, `acacia-compute`, `acacia-runtime` and `acacia`.
- `wgpu-alternative`: links `acacia-rhi-wgpu` beside the native backend so `GraphicsConfig::backend` can
  pick either at run time. Inert where wgpu is the only backend.
- `wgpu`: also makes wgpu the default backend. Features unify across a
  build, so `vulkan_video_leaves_acacia_gpu_on_the_native_backend` checks
  that `acacia-video-vulkan` never turns it on.
- `editor-backend`: `wgpu-alternative` plus `new_with_backend_factory`,
  so editor renderers and their Play children select the same backend set.
- `test-fixtures`: enables `new_with_backend_factory` and `test_helpers::backend` for downstream managed test harnesses.

## Testing

- `src/tests/`, a module per source module; `src/tests/support/backend.rs` opens a `GpuDevice` on a mock
  backend (`Fixture`, `Fixture::with_resources`, `Fixture::with_memory` for in-memory buffer and texture
  round-trips, `Fixture::with_limits`, `Fixture::with_formats` for an adapter reporting given texture
  formats, `Fixture::with_surface` for surfaces that record their configurations). `acacia-render` includes
  the same file for its device-free tests, and `test-fixtures` exposes it as `test_helpers::backend`.
- `tests/integration/main.rs` is the one integration binary, counting
  allocations with `ThreadCountingAllocator`; `benches/gpu_hot_paths.rs`.
- Steps: `breadth.acacia-gpu` (needs a GPU adapter) skips the tests of each file that calls
  `try_init_gpu`; `gpu.acacia-gpu-library` runs all library tests with `compute`; `gpu.texture-readback`,
  `gpu.transfer-statistics`, `gpu.upload-copies`, `gpu.phase-gate` and `gpu.stress` run one integration
  module each; `gpu.ordered-backend-recording` runs
  `linked_backend_preserves_concurrently_recorded_packet_order` by exact name.

## Entry points

- `GpuPlugin` (`try_build`, `insert_device`), `GpuComputePlugin`, `GpuDevice::new_with_config`.
- `script`: opt-in script surface (`TextureFormat`, `RuntimeTextureError`, `RuntimeRenderTextureError`, `ComputeKernel`, `ComputeInput`, `GpuReadbackRequest`, `ReadbackError`).
