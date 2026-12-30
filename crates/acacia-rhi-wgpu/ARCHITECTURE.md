# acacia-rhi-wgpu

The portable `acacia-rhi` backend over `wgpu`: Metal on Apple targets,
Vulkan or Direct3D 12 on Windows, Vulkan on Linux and Android, and
WebGPU in the browser.

Package: none. Zone: runtime.

## Responsibilities

- Implements `RhiBackendFactory` (`WgpuBackendFactory`) and `RhiDevice`
  on wgpu: object creation, submission, polling, buffer mapping,
  timestamps and surfaces.
- Accepts only WGSL shader artifacts tagged for wgpu, validates them with
  `naga` and owns their backend ABI (`WgpuBackendAbi`).
- Leaves validation rules to `acacia-rhi`; this crate translates values
  and keeps native objects alive.
- Has no shared textures: those `RhiDevice` methods keep their
  `Unsupported` defaults.

## Layout

| Module | Responsibility |
|---|---|
| `factory` | `shared_instance` (one pre-enumerated native `wgpu::Instance`) and `WgpuBackendFactory`: omits `InstanceFlags::DEBUG` unless `WGPU_DEBUG` opts in, and caches each factory's last enumeration per surface so `open_device` opens the adapter its index named |
| `device`, `lifecycle` | `WgpuDevice`: a `Table` per object kind, the API gate, deferred destruction, `poll`, `map_buffer` and `MapPoller`; `graphics_api` |
| `capabilities`, `formats`, `binding_map`, `descriptor_map` | wgpu features, limits, formats and descriptors to and from the RHI; `requested_limits` |
| `resources`, `pipelines`, `pipeline_shader`, `pipeline_bindings` | Object creation after the RHI validators; pipelines check reflected shader bindings against their layouts |
| `shader_artifact`, `shader_reflection`, `abi`, `error` | WGSL artifact checks, entry interfaces and overrides from `naga`; `decode_wgpu_backend_abi`, `encode_wgpu_backend_abi`, `WgpuAbiError` and `WgpuShaderError` |
| `commands`, `passes`, `pass_commands` | `submit`: validation, transfers as queue writes, render and compute passes |
| `resolver` | `ValidationResolver` and `SubmissionCatalog` over the tables |
| `surface`, `timestamps` | Surfaces with synchronous frame acquisition; timestamp resolve and readback |
| `pipeline_cache`, `vulkan_interop` | The Vulkan pipeline cache kept on disk through `DiskPipelineCache`; the video decode query through `acacia-vulkan-video-capabilities` |

## Key types

- `WgpuBackendFactory`: the factory `acacia-gpu` and the test harnesses
  open devices through.
- `WgpuBackendAbi`: what a WGSL artifact carries beside its source: the
  `ShaderAbiCore` entry points, `WgpuOverrideMap`s from logical pipeline
  constants to emitted override names, and the immediate data size and
  stages.

## Flow

1. `submit` takes the API gate, validates the submission when
   `submit-validation` is on, then walks the operations in order.
2. A transfer becomes a `wgpu::Queue` write. wgpu runs a queue write
   before every command buffer submitted after it, so the stream first
   submits the open encoder; one RHI submission can become several native
   submissions. Passes encode into the current encoder.
3. The last native submission index is stored against the issued
   `SubmissionId`, and `on_submitted_work_done` raises the completed
   counter.
4. `poll` drops deferred native objects whose submission has completed,
   waiting outside the API gate on `PollMode::WaitFor`. `map_buffer`
   registers `map_async` on first poll, checks `PollType::Poll`, and waits
   for both the mapping and `request.after`: on native targets through
   `MapPoller` outside the API gate, and on the web through
   `on_submitted_work_done` on the browser's event loop.

## Invariants and decisions

1. A shader must name `BackendId::WGPU` and
   `ArtifactFormatId::WGPU_WGSL`, carry nonzero digests and an ABI whose
   interface digest matches the descriptor, and pass `naga` validation
   with the capabilities the device enabled. The ABI header uses
   `WGPU_SHADER_ABI_VERSION` and records the pinned wgpu major version
   (`WGPU_API_MAJOR`). The decoder checks both.
2. Devices open at every limit the adapter reports (`requested_limits`),
   not wgpu's downlevel defaults; multiview and immediate data stay
   closed unless their features are on.
3. `buffer_idle` always answers `false`: wgpu does not report which
   submissions use a buffer, so callers stage their writes.
4. `destroy` removes the handle at once and keeps the native object until
   the latest submission at that moment completes. A buffer reserved for
   readback, a texture of an acquired surface frame and a surface with an
   acquired frame cannot be destroyed.
5. On `wasm32` the factory and device data sit in a `SendWrapper`:
   browser GPU handles belong to the thread that created them.
6. The pipeline cache exists only on Vulkan adapters with the
   `PIPELINE_CACHE` feature, keyed by adapter info, OS and architecture.
7. No external textures: `fast.external-texture` forbids
   `ExternalTexture` and its WGSL spellings in every crate, because wgpu
   leaves them unimplemented on Vulkan and GLES.
8. No multi-planar texture: `all_texture_formats` leaves out
   `TextureFormat::Nv12`, so validation refuses one. No video decoder
   writes this backend's images, so video reaches it as CPU planes.
9. On native targets `shared_instance` keeps one process-wide
   `wgpu::Instance`, never dropped, and runs one adapter enumeration inside
   initialization so the Vulkan loader unloads drivers without physical
   devices before any device opens. Returned adapters are discarded so
   later enumerations see GPU changes; `last_enumeration` stays per
   factory. On `wasm32` each factory owns its own instance in `SendWrapper`.
10. `InstanceFlags::DEBUG` is omitted by default (retaining `VALIDATION` in
    debug builds off Android) and enabled only when `WGPU_DEBUG` requests
    it. Vulkan loader 1.4.341.0's `loader_get_icd_and_device` walks global
    instance and device lists under `loader_global_instance_list_lock` alone
    while `vkCreateInstance`, `vkEnumeratePhysicalDevices`,
    `vkCreateDevice` and `vkDestroyDevice` mutate them under `loader_lock`
    alone. Without `DEBUG`, `wgpu-hal` skips `VK_EXT_debug_utils`, losing
    driver-side object names and debug-utils messenger output while keeping
    `wgpu` validation and labels in `wgpu` error messages. Even without
    `DEBUG`, `vkGetDeviceProcAddr` and `vkCreateSwapchainKHR` enter
    `loader_get_icd_and_device` and can still race `vkCreateDevice` or
    `vkDestroyDevice`, and the first call of one Vulkan backend can overlap
    a live device of another backend.

## Dependencies

- `acacia-rhi`, `acacia-core`; `acacia-paths` off the web;
  `acacia-vulkan-video-capabilities` on Linux, Android and Windows.
  External: `wgpu` with per-target backends, `naga` (`wgsl-in`),
  `thiserror`.
- Dependents: `acacia-gpu` (optional on macOS, Linux and Windows,
  required elsewhere), `acacia-shader` and `acacia-shader-aot` with
  `authoring`, and the tests of `acacia-material`,
  `acacia-shader-test-support` and `acacia-rendering3d-shader-aot`.

## Features

- `submit-validation` (default): runs `OrderedSubmission::validate` and
  the access walk on every submission. `acacia-gpu` forwards its own
  `submit-validation` to it.
- `authoring`: exports `encode_wgpu_backend_abi` for the shader compilers.

## Testing

- `src/tests/`, a module per source module. `src/tests/surface` runs on
  wgpu's `noop` backend; `src/tests/commands` compiles only without
  `submit-validation`.
- `src/tests/headless_tests/` opens a real adapter through one
  `test_factory` over the shared native `wgpu::Instance`.
  `ACACIA_GPU_TEST_ADAPTER` picks hardware or software; `ACACIA_REQUIRE_GPU`
  turns a missing adapter into a failure.
- Steps: `breadth.acacia-rhi-wgpu`; `gpu.ordered-compute-readback` and
  `gpu-software.ordered-compute-readback` run
  `ordered_compute_copy_readback_matches_independent_oracle_and_negative_control`
  by exact name; `gpu.wgpu-timestamps` and `gpu-software.wgpu-timestamps`
  run `factory::tests::` and `timestamps::tests::`.

## Entry points

- `WgpuBackendFactory::new`, registered as a backend by `acacia-gpu`.
- `shared_instance` (native targets), returning the process-wide
  pre-enumerated `wgpu::Instance` with Acacia's default flags.
- `graphics_api` names the API a wgpu device runs on.
