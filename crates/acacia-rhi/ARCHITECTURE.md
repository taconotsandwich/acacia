# acacia-rhi

The backend-neutral graphics contract: the values, handles, commands and
device traits that `acacia-gpu` builds engine services on and that each
backend crate translates to one native API.

Package: none. Zone: runtime.

## Responsibilities

- Owns the descriptors for every GPU object, the typed handles that name
  them, the command packets of a submission and the `RhiBackendFactory`
  and `RhiDevice` traits a backend implements.
- Owns the rules every backend applies the same way: requirement checks
  against adapter capabilities, descriptor and submission validation, the
  access plan of a submission, and the generational object table.
- Holds no ECS, application, asset loader, window, shader compiler or
  native graphics API code. It runs nothing on a device.

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `RhiBackendFactory` (enumerate adapters, open a device), `RhiDevice` (create, destroy, submit, poll, map, surfaces, shared textures and decoder-owned NV12 planes on macOS with the read-only `NV12_PLANE_USAGE` contract), `AdapterRequest`, `SubmissionId`, `PollMode`, `BufferReadback` |
| `adapter`, `requirements` | `AdapterInfo`, `GraphicsCapabilities`, `GraphicsFeatures`, `GraphicsLimits`, `Fact`, `BackendId`, `AdapterSelection`; `GraphicsRequirements` and its checks in `src/requirements/policy.rs` |
| `handle`, `table` | `Handle<T>`, its typed aliases and `ObjectHandle`; `Table<T>`, the object storage every backend keeps its native objects in |
| `resource`, `binding`, `pipeline`, `surface` | Buffer, texture, view, sampler, bind group (`BindGroupLifetime`), pipeline and surface descriptors; `TextureFormat` and its facts in `src/resource/format/facts.rs` |
| `command` | `OrderedSubmission` of `CommandPacket`s, each a list of `FrameOperation`s: render, compute and transfer packets |
| `validation` | Descriptor and submission validation over a `ValidationResolver`; split by binding, pipeline, render, resource and transfer |
| `access` | `collect_access_plan` (an `AccessPlan` of buffer and texture uses in command order) and `take_direct_writes` |
| `shader`, `shader_reflection` | `ShaderDescriptor`, `ShaderArtifact` tagged by `BackendId` and `ArtifactFormatId`, `ShaderAbi`; reflected binding types |
| `sharing` | `SharedTextureMemory`, `SharedMemoryHandle`, `MachSendRight` (macOS), `validate_shared_texture_descriptor` |
| `transfers`, `timestamps`, `error` | `TransferStatistics` and the hidden `TransferCounters`; `TimestampReadback`; `RhiError`, `CommandValidationError`, `DescriptorValidationError`, `UsageMismatchError` and `SurfaceIssue` |

## Key types

- `RhiDevice`: an open device behind `Arc<dyn RhiDevice>`. Every object
  it creates comes back as a `Handle`; `submit` takes an
  `OrderedSubmission` and returns a `SubmissionId` that `poll`,
  `map_buffer` and `read_buffer` wait on.
- `Handle<T>`: 64 bits, slot index low and generation high, typed by a
  marker (`BufferHandle`, `TextureHandle`, ...). `ObjectHandle` erases
  the type for `destroy`.
- `OrderedSubmission`: one queue submission. Its `CommandPacket`s keep
  their boundaries through submission; operations are numbered across
  packets, so errors and `CommandPosition`s name one place.
- `GraphicsCapabilities`: features, limits, per-format capabilities and
  the timestamp period an adapter reports. Every check in the crate reads
  it, never the backend. `GraphicsCapabilities::webgpu` is the floor every
  WebGPU device meets, the wgpu backend's starting features among it.
- `Fact<T>`: an adapter fact with its quality (`Exact`, `Estimated`,
  `Inferred`, `Unavailable`), so callers know what a backend measured.

## Flow

1. Opening: `RhiBackendFactory::enumerate_adapters` reports `AdapterInfo`
   per adapter; `open_device` takes an `AdapterRequest`, widens its
   `GraphicsRequirements` with `normalized_for_device_request` and checks
   them with `validate_against` before the native device opens.
2. Submitting: a backend with its `submit-validation` feature on calls
   `OrderedSubmission::validate` with the adapter's capabilities and
   itself as the `ValidationResolver`. The native backends then call
   `collect_access_plan` with themselves as the `SubmissionCatalog`, and
   `take_direct_writes` splits off the buffer writes the host applies in
   place; the rest of the plan drives their barriers and staging.
3. Completing: `poll` reports `SubmissionProgress`; a `BufferReadback`
   maps its range once its `after` submission has completed.

## Invariants and decisions

1. Generation zero is never live: `Handle::from_parts` and
   `Handle::from_bits` refuse it, and `Handle::PLACEHOLDER` carries it.
   `Table` owns the liveness check, so a stale handle fails with
   `RhiError::InvalidHandle` the same way in every backend. Its
   `generation_tag` fills the top byte of each generation, so a handle of
   one kind never resolves in another kind's table; the low 24 bits count
   and skip zero when they wrap.
2. Validation lives here, not in the backends, so every backend accepts
   and rejects the same descriptors and submissions.
3. Packet boundaries survive submission, so a backend may encode
   independent packets concurrently without changing their queue order.
4. `RhiDevice::destroy` invalidates a handle at once; the backend keeps
   the native object until every earlier submission that used it is done.
5. `MemoryIntent` describes access, not placement. Only a `MAP_*` usage
   requires host-visible memory, and `MAP_READ` requires
   `MemoryIntent::CpuReadback`. `TransientAttachment` never makes creation
   fail. `AddressSpace` is descriptive; validation never branches on it.
6. `take_direct_writes` applies a write in place only to a buffer the host
   can reach, that no running submission uses, over a range no earlier
   command of the submission touches. Every other write is staged and
   copied in submission order; texture writes are always staged.
7. `BackendId::VULKAN` names the API, not a crate: a SPIR-V artifact
   tagged with it loads in whichever backend speaks Vulkan.
8. A shared texture shares only memory between processes; no fence or
   semaphore crosses, and each process orders its own use. Its descriptor
   must pass `validate_shared_texture_descriptor`.
9. `RhiDevice::as_any` is the only route to a backend's native objects;
   an integration downcasts only to the backend it supports.
10. A `map_buffer` visitor may run under the backend's locks and must not
    call back into the device.
11. `table`, `validation` and `TransferCounters` are `#[doc(hidden)]`
    plumbing for backend crates.
12. `TextureFormat::Nv12` is the one multi-planar format: two-plane 8-bit
    4:2:0, the layout hardware video decoders write. Its texture is one
    single-sample, single-mip, single-layer 2D picture with even extents
    and no view formats. It is viewed, bound and copied one plane at a
    time (`TextureAspect::Plane0`, `Plane1`), as `R8Unorm` and `Rg8Unorm`
    at the plane's own extent (`plane_format`, `plane_subsampling`), never
    whole and never texture to texture. It has no colour-attachment size,
    so no render pipeline targets it.

## Dependencies

- `acacia-core` without default features, for `DevicePreference` and
  `SoftwareAdapterPolicy`. External: `bitflags`, `raw-window-handle`,
  `serde`, `thiserror`.
- It depends on no backend and not on `acacia-gpu`: both depend on it.
- Dependents: `acacia-rhi-wgpu`, `acacia-rhi-ash`, `acacia-rhi-metal`,
  `acacia-vulkan-video-capabilities`, `acacia-gpu`, `acacia-shader`, the
  `-shader-aot` crates and most rendering crates, which name its
  descriptors directly.

## Testing

- Unit tests in `src/tests/`, a module per source module;
  `src/tests/validation/` splits by validator area over the shared
  `support` and `command_support` resolvers, and `src/tests/access/`
  covers the access walk and direct writes. No test needs a device.
- Step: `breadth.acacia-rhi`.

## Entry points

- The traits backends implement: `RhiBackendFactory`, `RhiDevice`,
  `ValidationResolver` and `SubmissionCatalog`.
