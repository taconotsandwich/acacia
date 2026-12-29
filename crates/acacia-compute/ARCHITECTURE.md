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
- `find_kernel`, `set_float`, `set_int`, `set_vector`, `set_buffer`,
  `set_texture` and `set_storage_texture` go to `ComputeShaderRegistry`.
  `dispatch` and `dispatch_indirect` check the dispatch with
  `check_kernel`, `ComputeDispatchSize::groups` and
  `check_indirect_arguments`, then push it to `ComputeDispatchQueue`.
- `ComputeBuffer::new` and `set_data` go to `ComputeBufferRegistry`.
- `AsyncGpuReadback::request_buffer` runs
  `ComputeBufferRegistry::request_readback`; `request_texture` queues a
  `acacia-rendering-script` `RenderTexture` on `TextureReadbackQueue`,
  which `GpuPlugin` submits in `Phase::PostRender`. Both hand back
  `acacia-gpu`'s `GpuReadbackRequest`.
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
- `ComputeShaderError`, `ComputeBufferError`: the step that failed; a
  missing resource names the resource.

## Flow

1. A script loads a `Shader` with `ScriptCtx::load_asset` and passes the
   handle to `ComputeShader::new`. The package is built inside
   `AssetHandle::asset`, which reads the payload through the asset seam.
2. Parameter and binding calls write the registry entry. A dispatch is
   queued, never run: `GpuComputePlugin` runs the queue in `PreRender`.
3. A buffer readback uploads the buffer's pending data, submits the copy
   and maps it on a worker thread. A texture readback is queued on
   `TextureReadbackQueue` and submitted by `GpuPlugin` in `PostRender`
   before `TextureRelease`, allocating a GPU target first when nothing has
   drawn to the texture, so it reads the picture of the frame in which it
   was requested. The script polls `GpuReadbackRequest::done` on later
   frames, or waits in a `BehaviorStep::until`, then reads the bytes.
4. Dropping a value pushes its handle onto the registry's dropped list.
   `GpuComputePlugin` destroys those entries and their GPU objects in
   `ComputeRelease`, after `ComputeDispatch`, so a dispatch queued before
   the drop still runs.

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource`,
   `resource_mut` and `resources_mut`, which resolve each resource by
   name, and the shader payload through `AssetHandle::asset`. Nothing
   reads a static of the calling image or takes the whole `World`, so a
   plugin image runs the same calls as the host.
2. A call that writes two resources takes them in one
   `ScriptCtx::resources_mut`: `ComputeShader::new` the registry and the
   shader module store, `request_buffer` the buffer registry and the
   `BufferStore`.
3. No call waits for the GPU: the Rust twins have no blocking
   `ComputeBuffer.GetData`, and a readback is polled.
4. A call type's `CallAccess::READ` claims what its `&ScriptCtx` calls
   reach, and `WRITE` what its `&mut ScriptCtx` calls reach beyond it;
   `acacia-runtime` exposes every claimed resource.
5. `set_data` takes bytes, `count * stride` of them, as the C ABI does.

## Dependencies

- `acacia-core` for `TextureRef`; `acacia-gpu` (`compute`) for the
  registries, queue, checks, readback requests and `DroppedHandles`;
  `acacia-rendering-script` for `RenderTexture`; `acacia-shader`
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
  `acacia-gpu`'s `request_readback` test.
- Steps: `breadth.acacia-compute`.

## Entry points

- `script`: `ComputeShader`, `ComputeBuffer`, `AsyncGpuReadback`,
  `ComputeShaderError` and `ComputeBufferError`, re-exported by the
  `compute` module of `acacia`.
- The host exposes the resources the calls name in `acacia-runtime`'s
  `build_resource_access_registry`.
