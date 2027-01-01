# acacia-compute-ffi

The C ABI that C# scripts use for GPU compute: compute buffers, compute
shaders built from baked shader assets, and asynchronous readback.

Package: `acacia-compute`. Zone: runtime.

## Responsibilities

- Creates, fills, reads and destroys buffers in `ComputeBufferRegistry`;
  requests, polls, reads and releases readbacks in `ReadbackRegistry`.
- Instantiates a compute shader from a loaded baked `Shader` asset, gives
  the slots of its kernels and inputs by name, sets inputs and queues
  dispatches on `ComputeDispatchQueue`, with fixed workgroup counts or
  counts read from a compute buffer.
- Holds no GPU logic: the registries, queue and dispatch system belong to
  `acacia-gpu` and are installed by its `GpuComputePlugin`. The exports
  validate through the `acacia-gpu` functions the Rust twins in
  `acacia-compute` call: the registry's input writes, `check_kernel`,
  `ComputeDispatchSize::groups`, `check_indirect_arguments` and
  `check_texture_readback`. An error becomes `set_last_error` text and a
  number C# reads to throw a typed exception.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The export table and `register` |
| `buffers` | Compute buffer and readback exports |
| `errors` | `shader_call` and `buffer_call`, which keep the reason a call failed with for `acacia_compute_shader_last_error` and `acacia_compute_buffer_last_error`, and its number |
| `shader` | Instantiate, kernel and input lookup, dispatch, indirect dispatch, destroy |
| `parameters` | Float, int, vector, buffer, sampled texture (`FfiTextureRef`) and storage texture (`RuntimeRenderTexture`) inputs |
| `test_fixtures` | With `test-fixtures`: `acacia_test_compute_shader_install` and `acacia_test_compute_render_texture_create` for managed binding tests |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-compute-ffi` table, twenty-five exports (including `acacia_compute_shader_set_storage_texture`, `acacia_readback_request_texture` and `acacia_compute_shader_dispatch_indirect`).

## Invariants and decisions

1. Its descriptors live in `crates/acacia-bindgen/api/compute.toml`.
2. A dispatch is queued, never run in the call; `acacia-gpu` drains the
   queue in `PreRender` before `FrustumCull`. Both dispatch exports check
   the kernel and the inputs it uses through one `queue_dispatch`; the indirect
   one also runs `check_indirect_arguments` on its buffer and offset. A
   negative count reads as zero, which `ComputeDispatchSize::groups` refuses.
   A kernel or input crosses as the bits of its shader and its slot there.
3. A buffer read syncs from the GPU first when a device is present;
   buffer and readback reads copy as much as fits.
4. Readback requests queue pending `ReadbackRegistry` slots onto
   `BufferReadbackQueue` or `TextureReadbackQueue` for frame-end
   (`PostRender` or `end_unrendered_frame`) submission after the frame's
   dispatches and rendering. `acacia_compute_buffer_destroy` and
   `acacia_compute_shader_destroy` defer bound destroys onto `DroppedHandles`
   for `ComputeRelease`, so a buffer disposed after a same-frame readback
   request stays alive until copied, and a shader disposed after a
   same-frame dispatch until the dispatch runs. A readback request without
   those queue resources, or any non-destroy call with no world bound,
   returns `InternalError`; `acacia_compute_buffer_destroy`,
   `acacia_compute_shader_destroy` and `acacia_readback_release` route
   off-thread finalizer calls (no bound world) through each registry's
   `queue_finalized`, returning `Ok` when queued or when the owning registry
   already dropped and `InternalError` for unknown handles. Non-finite
   parameters, nil texture references, mismatched storage formats or
   multisampled render textures return `InvalidArgument`.
5. Readback exports, `acacia_compute_buffer_get_data` among them, run in
   `acacia-rendering-ffi`'s `readback_call`, so every readback and screen
   capture fails through the one `acacia_readback_last_error`.

## Dependencies

- `acacia-gpu` and `acacia-shader` (`compute`; `instantiate` builds the
  package with `acacia_shader::engine::shader_compute_package`), `acacia-core`,
  `acacia-rhi`, `acacia-rendering-ffi`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-ecs`. Dependents: `acacia-runtime`.

## Features

- `test-fixtures`: the `acacia_test_compute_*` exports the managed test
  suite calls. Off in shipped builds; turned on by `test-fixtures` of
  `acacia-runtime`.

## Testing

- `src/tests/compute/mod.rs`: argument errors, non-finite parameters,
  texture and storage texture binding validation, missing-binding dispatch
  refusals, truncating reads, readback without GPU resources, indirect
  dispatch kernel checks, a shader destroyed after a same-frame dispatch
  living until frame end, and the error number of each refusal.
- `tests/integration/readback.rs`: round trips an unaligned buffer and
  `RuntimeRenderTexture`s (`Rgba8UnormSrgb`, `Rgba16Float`) through GPU readback.
- `dotnet/Acacia/Engine/Tests/ComputeShaderTextureBindingTests.cs`: C#
  `SetTexture`, `SetStorageTexture` and set-time refusals in
  `fast.dotnet-engine-tests`.
- Steps: `breadth.acacia-compute-ffi`, `gpu.compute-ffi-readback`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked through `bindings/output/ffi_retain.rs`
  and wrapped in C# under `dotnet/Acacia/Engine/Rendering`.
- `register` calls `retain_domain_ffi_exports`;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
