# acacia-compute

The Rust script surface of the compute package: `ComputeShader`,
`ComputeBuffer` and `AsyncGpuReadback`, the twins of the C# classes in
`Acacia.Engine.Compute`. They are handles into the registries and the
dispatch queue that `acacia-gpu` owns, and every call runs the
`acacia-gpu` function the C ABI in `acacia-compute-ffi` runs.

Package: `acacia-compute`. Zone: runtime.

## Responsibilities

- `ComputeShader::new` turns a loaded baked `Shader` asset into a compute
  shader: `shader_compute_package` from `acacia-shader`, then
  `ComputeShaderRegistry::load_package` from `acacia-gpu`.
- `kernel` and `input` give `acacia-gpu`'s `ComputeKernel` and
  `ComputeInput` handles for a name, which every other call takes.
  `set_float`, `set_int`, `set_vector`, `set_buffer`, `set_texture` and
  `set_storage_texture` go to `ComputeShaderRegistry`.
  `dispatch` and `dispatch_indirect` check the dispatch with
  `check_kernel`, `ComputeDispatchSize::groups` and
  `check_indirect_arguments`, then push it to `ComputeDispatchQueue`.
- `ComputeBuffer::new` and `set_data` go to `ComputeBufferRegistry`.
- `AsyncGpuReadback::request_buffer` queues a `ComputeBuffer` on
  `BufferReadbackQueue` (`GpuComputePlugin` submits at frame end);
  `request_texture` queues a `acacia-rendering-script` `RuntimeRenderTexture` on
  `TextureReadbackQueue` (`GpuPlugin` submits at frame end). Both
  hand back `acacia-gpu`'s `GpuReadbackRequest` and fail with its
  `ReadbackError`, at once for a source that cannot be read back.
- `ComputeShader` implements `acacia_gpu::engine::ComputeShaderRef`, so a
  render graph's `ComputeDispatchDesc` takes one.
- Each call type implements `CallAccess`, so a declared-access script
  names it in `call_read` or `call_write`.
- Holds no state of its own: a value is a registry handle plus the
  registry's `DroppedHandles` list.

## Layout

| Module | Responsibility |
|---|---|
| `compute_shader` | `ComputeShader` and its calls |
| `compute_buffer` | `ComputeBuffer`: shape, `set_data`, and the handle `ComputeShader` binds |
| `async_gpu_readback` | `AsyncGpuReadback`: buffer and render texture readback requests |
| `error` | `ComputeShaderError` and `ComputeBufferError`, mapped from the `acacia-gpu` errors |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `ComputeShader`, `ComputeBuffer`: `self` methods that take the
  `ScriptCtx`, since each value carries the handle of its registry entry.
- `AsyncGpuReadback`: associated functions, like the C# static class.
- `ComputeShaderError`, `ComputeBufferError`: one variant per reason, each
  with what it is about: a resource, kernel, input, offset or size. C#
  lists the same reasons in the same order, which
  `acacia-compute-ffi`'s `errors` gives as numbers.

## Flow

1. A script loads a `Shader` with `Assets::load` and passes the
   handle to `ComputeShader::new`. The package is built inside
   `AssetHandle::asset`, which reads the payload through the asset seam.
   The registry entry keeps the asset's id, by which `acacia-runtime`
   gives it the asset's next package.
2. Input calls write the registry entry. A dispatch is
   queued, never run: `GpuComputePlugin` runs the queue in `PreRender`.
3. Buffer and texture readbacks queue on `BufferReadbackQueue` and
   `TextureReadbackQueue` and submit at frame end (`PostRender` on rendered
   frames or `end_unrendered_frame` on update-only frames) before
   `ComputeRelease` and `TextureRelease`, after this frame's dispatches and
   rendering (allocating pending GPU buffers or targets when needed), so
   both read the current frame's output. The script polls
   `GpuReadbackRequest::done` on later frames, or waits in a
   `BehaviorStep::until`, then reads the bytes.
4. Dropping a value pushes its handle onto the registry's dropped list.
   `GpuComputePlugin` destroys those entries and their GPU objects in
   `ComputeRelease` (frame end, after `BufferReadback`), so a dispatch or
   readback queued before the drop still runs.

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource`,
   `resource_mut` and `resources_mut`, which resolve each resource by
   name, and the shader payload through `AssetHandle::asset`. Nothing
   reads a static of the calling image or takes the whole `World`, so a
   plugin image runs the same calls as the host.
2. A call that writes two resources takes them in one
   `ScriptCtx::resources_mut`, such as `ComputeShader::new` taking the
   registry and the shader module store.
3. No call waits for the GPU: the Rust twins have no blocking
   `ComputeBuffer.GetData`, and a readback is polled.
4. A call type's `CallAccess::READ` claims what its `&ScriptCtx` calls
   reach, and `WRITE` what its `&mut ScriptCtx` calls reach beyond it;
   `acacia-runtime` exposes every claimed resource.
5. `set_data` takes bytes, `count * stride` of them, as the C ABI does.

## Dependencies

- `acacia-core` for `TextureRef`; `acacia-gpu` (`compute`) for the
  registries, queue, checks, readback requests and `DroppedHandles`;
  `acacia-rendering-script` for `RuntimeRenderTexture`; `acacia-shader`
  (`compute`) for `Shader`, `ShaderVariantCache` and
  `engine::shader_compute_package`; `acacia-script-host` (`std`) for
  `ScriptCtx`, `AssetHandle` and `CallAccess`; `acacia-ecs` for the
  resource borrows. External: `glam`, `thiserror`. Dev: `acacia-script-rs`
  for the declared scripts' `#[script]`.
- The crate exists because neither `acacia-gpu` nor `acacia-shader` can
  depend on `acacia-script-host`: its `ui` feature reaches both through
  `acacia-ui-mount`.
- Dependents: `acacia`, under its `acacia-compute` feature.

## Features

None.

## Testing

- `src/tests/compute_shader.rs`, `src/tests/compute_buffer.rs` and
  `src/tests/async_gpu_readback.rs` run each call in a `ScriptHarness`
  with the compute resources inserted, and declared scripts that name the
  call types. The shader tests register a package without a shader
  module, so they need no GPU; a buffer readback's GPU round trip is
  `acacia-gpu`'s `queued_buffer_readback` test.
- Steps: `breadth.acacia-compute`.

## Entry points

- `script`: `ComputeShader`, `ComputeBuffer`, `AsyncGpuReadback`,
  `ComputeShaderError` and `ComputeBufferError`, re-exported by the
  `compute` module of `acacia`.
- The host exposes the resources the calls name in `acacia-runtime`'s
  `build_resource_access_registry`.
