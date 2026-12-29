# acacia-compute-ffi

The C ABI that C# scripts use for GPU compute: compute buffers, compute
shaders built from baked shader assets, and asynchronous readback.

Package: `acacia-compute`. Zone: runtime.

## Responsibilities

- Creates, fills, reads and destroys buffers in `ComputeBufferRegistry`;
  requests, polls, reads and releases readbacks in `ReadbackRegistry`.
- Instantiates a compute shader from a loaded baked `Shader` asset, sets
  its parameters by name and queues dispatches on `ComputeDispatchQueue`,
  with fixed workgroup counts or counts read from an `IndirectArguments`
  buffer.
- Holds no GPU logic: the registries, queue and dispatch system belong to
  `acacia-gpu` and are installed by its `GpuComputePlugin`. The exports
  validate through the `acacia-gpu` functions the Rust twins in
  `acacia-compute` call: the registry's parameter writes and
  `check_kernel`, `ComputeDispatchSize::groups` and
  `check_indirect_arguments`; their errors become `set_last_error` text.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The export table and `register` |
| `buffers` | Compute buffer and readback exports |
| `shader` | Instantiate, find kernel, dispatch, indirect dispatch, destroy |
| `parameters` | Float, int, vector, buffer and texture parameters |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-compute-ffi` table, twenty-one exports (including `acacia_readback_request_texture` and `acacia_compute_shader_dispatch_indirect`).

## Invariants and decisions

1. Its descriptors live in `crates/acacia-bindgen/api/compute.toml`.
2. A dispatch is queued, never run in the call; `acacia-gpu` drains the
   queue in `PreRender` before `FrustumCull`. Both dispatch exports check
   the kernel through one `queue_dispatch`; the indirect one also runs
   `check_indirect_arguments` on its buffer and offset. A negative count
   reads as zero, which `ComputeDispatchSize::groups` refuses.
3. A buffer read syncs from the GPU first when a device is present;
   buffer and readback reads copy as much as fits.
4. A readback request without `GpuDevice` and `BufferStore`/`TextureStore`,
   or any call with no world bound, returns `InternalError`; non-finite
   parameters or multisampled render textures return `InvalidArgument`.

## Dependencies

- `acacia-gpu` and `acacia-shader` (`compute`; `instantiate` builds the
  package with `acacia_shader::engine::shader_compute_package`), `acacia-core`,
  `acacia-rhi`, `acacia-rendering-ffi`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-ecs`. Dependents: `acacia-runtime`.

## Testing

- `src/tests/compute/mod.rs`: argument errors, non-finite parameters,
  truncating reads, readback without GPU resources, indirect dispatch
  kernel checks.
- `tests/integration/readback.rs`: round trips an unaligned buffer and
  `RenderTexture`s (`Rgba8UnormSrgb`, `Rgba16Float`) through GPU readback.
- Steps: `breadth.acacia-compute-ffi`, `gpu.compute-ffi-readback`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked through `bindings/output/ffi_retain.rs`
  and wrapped in C# under `dotnet/Acacia/Engine/Rendering`.
- `register` calls `retain_domain_ffi_exports`;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
