# acacia-compute

The Rust script surface of the compute package: `ComputeShader` and
`ComputeBuffer`, the twins of the C# classes in `Acacia.Engine.Compute`.
They are handles into the registries and the dispatch queue that
`acacia-gpu` owns, and every call runs the `acacia-gpu` function the C ABI
in `acacia-compute-ffi` runs.

Package: `acacia-compute`. Zone: runtime.

## Responsibilities

- `ComputeShader::new` turns a loaded baked `Shader` asset into a compute
  shader: `shader_compute_package` from `acacia-shader`, then
  `create_compute_shader_module` and
  `ComputeShaderRegistry::register_loaded_package` from `acacia-gpu`.
- `find_kernel`, `set_float`, `set_int`, `set_vector` and `set_buffer` go
  to `ComputeShaderRegistry`. `dispatch` and `dispatch_indirect` check the
  dispatch with `check_kernel`, `ComputeDispatchSize::groups` and
  `check_indirect_arguments`, then push it to `ComputeDispatchQueue`.
- `ComputeBuffer::new` and `set_data` go to `ComputeBufferRegistry`.
- Holds no state of its own: a value is a registry handle plus the
  registry's `DroppedHandles` list.

## Layout

| Module | Responsibility |
|---|---|
| `compute_shader` | `ComputeShader` and its calls |
| `compute_buffer` | `ComputeBuffer`: shape, `set_data`, and the handle `ComputeShader` binds |
| `error` | `ComputeShaderError` and `ComputeBufferError`, mapped from the `acacia-gpu` errors |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `ComputeShader`, `ComputeBuffer`: `self` methods that take the
  `ScriptCtx`, since each value carries the handle of its registry entry.
- `ComputeShaderError`, `ComputeBufferError`: the step that failed; a
  missing resource names the resource.

## Flow

1. A script loads a `Shader` with `ScriptCtx::load_asset` and passes the
   handle to `ComputeShader::new`. The package is built inside
   `AssetHandle::asset`, which reads the payload through the asset seam.
2. Parameter and binding calls write the registry entry. A dispatch is
   queued, never run: `GpuComputePlugin` runs the queue in `PreRender`.
3. Dropping a value pushes its handle onto the registry's dropped list.
   `GpuComputePlugin` destroys those entries and their GPU objects in
   `ComputeRelease`, after `ComputeDispatch`, so a dispatch queued before
   the drop still runs.

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource` and
   `resource_mut`, which resolve the resource by name, and the shader
   payload through `AssetHandle::asset`. Nothing reads a static of the
   calling image or takes the whole `World`, so a plugin image runs the
   same calls as the host.
2. The context lends one resource for writing at a time, so `new` runs
   `load_package`'s two halves in turn: it creates the shader module, then
   registers the package with it.
3. The Rust twins have no blocking `ComputeBuffer.GetData`; a script reads
   data back asynchronously. `AsyncGpuReadback.Request(ComputeBuffer)` has
   no twin, because it needs `ComputeBufferRegistry` and `BufferStore`
   lent for writing together.
4. `ComputeShader.SetTexture` has no twin: a Rust `RuntimeTexture` is the
   registry's entry value and holds no handle to bind.
5. `set_data` takes bytes, `count * stride` of them, as the C ABI does.

## Dependencies

- `acacia-gpu` (`compute`) for the registries, queue, checks and
  `DroppedHandles`; `acacia-shader` (`compute`) for `Shader`,
  `ShaderVariantCache` and `engine::shader_compute_package`;
  `acacia-script-host` (`std`) for `ScriptCtx` and `AssetHandle`;
  `acacia-ecs` for the resource borrows. External: `glam`, `thiserror`.
- The crate exists because neither `acacia-gpu` nor `acacia-shader` can
  depend on `acacia-script-host`: its `ui` feature reaches both through
  `acacia-ui-mount`.
- Dependents: `acacia`, under its `acacia-compute` feature.

## Features

None.

## Testing

- `src/tests/compute_shader.rs` and `src/tests/compute_buffer.rs` run each
  call in a `ScriptHarness` with the compute resources inserted. The
  shader tests register a package without a shader module, so they need
  no GPU.
- Steps: `breadth.acacia-compute`.

## Entry points

- `script`: `ComputeShader`, `ComputeBuffer`, `ComputeShaderError` and
  `ComputeBufferError`, re-exported by the `compute` module of `acacia`.
- The host exposes the resources the calls name in `acacia-runtime`'s
  `build_resource_access_registry`.
