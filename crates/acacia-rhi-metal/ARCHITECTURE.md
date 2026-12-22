# acacia-rhi-metal

The native Metal backend of the RHI: an `RhiBackendFactory` and an
`RhiDevice` written directly on the `objc2` Metal bindings, the default
GPU backend on macOS.

Package: none. Zone: runtime.

## Responsibilities

- Implements the `acacia-rhi` contract on Metal: adapters, resources,
  precompiled shader libraries, pipelines, ordered submissions, readback,
  timestamp and occlusion queries, `CAMetalLayer` presentation, and
  textures shared with another process through IOSurfaces.
- Owns the Metal shader ABI (`MetalBackendAbi`): the `MTLA` encoding that
  `acacia-shader-aot` writes beside each metallib and the device checks
  before it loads the library.
- Off macOS the crate is only the ABI codec; `macos` builds on macOS.
- Knows nothing of the engine's frame, render graph or ECS; `acacia-gpu`
  drives it through the RHI traits only.

## Layout

| Module | Responsibility |
|---|---|
| `abi`, `error` | `MetalBackendAbi`, `MetalTarget`, `MetalEntryPointExtension` and its slot maps; `src/abi/codec.rs` validates, encodes and decodes the `MTLA` bytes, `src/abi/error.rs` holds `MetalAbiError`; `MetalShaderError` |
| `acquisition` | `Acquisition`: one blocking drawable request at a time on a worker thread, with a latest-generation mailbox |
| `macos::factory`, `capabilities`, `formats` | `MetalBackendFactory`; the `AdapterInfo`, limits and features projected from each `MTLDevice`; format mapping and per-format capabilities |
| `macos::device` | `MetalDevice`: the object tables, submission state, staging pool and the thin `RhiDevice` dispatch under `api_gate` |
| `macos::resources`, `resource_creation`, `resource_validation` | Native wrappers, creation and deferred destruction of every object, storage modes chosen from `MemoryIntent` |
| `macos::bindings`, `pipelines`, `pipeline_mapping`, `pipeline_validation`, `compute`, `render`, `render_support` | Slot binding per entry point, function specialization, pipeline state creation, and compute and render pass encoding |
| `macos::commands`, `submission`, `direct_writes`, `resolver` | Submit, poll and readback; host writes applied in place; the `ValidationResolver` and `SubmissionCatalog` over the device tables |
| `macos::transfer`, `transfer_layout`, `transfer_formats` | Blit encoding, staging uploads and buffer-texture copy layouts |
| `macos::timestamps` | Counter sample buffers, clock calibration, sampling and the ordering event that keeps counter writes after earlier passes |
| `macos::surface` | AppKit surfaces, layer configuration and frame acquisition |
| `macos::sharing` | IOSurfaces shared by Mach send right and read-only NV12 plane views that hold the decoder buffer through retirement, tested with tight and padded IOSurface rows |

## Key types

- `MetalBackendFactory`: lists every device from `MTLCopyAllDevices` and
  opens a `MetalDevice` with one command queue after checking the
  request's requirements against the adapter's capabilities.
- `MetalDevice`: the `RhiDevice`. One `Table` per object kind, the
  in-flight command buffers, the staging pool, the destroyed objects
  still awaiting their last submission, and the lost-device reason.
- `MetalBackendAbi`: target platform and minimum macOS version, plus per
  entry point the emitted symbol, the buffer, texture and sampler slot of
  each binding (`MetalBindingMap`), the sizes and immediates buffer
  slots, workgroup metadata, and the live and baked function constants.
- `Acquisition`: runs `nextDrawable` on the `acacia-metal-acquire`
  thread so a blocked acquire never blocks the caller; a reconfigured
  surface bumps the generation and drops stale results.
- `TimestampSupport`: the counter set, sampling mode and clock
  calibration measured when the device opens.

## Flow

A submission runs under `api_gate`: `check_lost`, then `reap_completed`
retires finished command buffers; with `submit-validation` the
submission is validated; `collect_access_plan` builds the plan and
`take_direct_writes` takes the writes to idle Shared or Managed buffers.
One command buffer encodes every packet in order through blit, compute
and render encoders, uploading other writes through staging buffers.
Frames to present are scheduled on that command buffer, the direct
writes are copied in place, and the command buffer is committed; the
buffers it used are marked with its submission ID. `poll` retires
command buffers in submission order by status and recycles their
staging buffers; `PollMode::WaitFor` waits on the command buffer with
no lock held.

## Invariants and decisions

1. One command queue. `api_gate` is held through every `RhiDevice` call
   except while `poll` or `map_buffer` waits for the GPU, so encoding and
   commit order match submission order and the wrappers in `resources`
   are messaged from one thread at a time.
2. The backend records no barriers: resources use Metal's default hazard
   tracking and command buffers retain their references. The access plan
   serves direct writes and each buffer's last submission.
3. `destroy` keeps the object in `deferred` until the latest submission
   at that moment completes. Surface-frame textures end only through
   present or discard; a surface with an acquired frame is not destroyed.
4. A command buffer that ends in error marks the device lost for good:
   submit, poll and readback then report `DeviceLost`.
5. A shader is refused unless it is a Metal artifact in the
   `METAL_LIBRARY` format with nonzero package, artifact and interface
   digests, an `MTLA` ABI of the expected version whose interface digest
   matches, a native macOS target no newer than the running OS, and a
   nonempty payload. The library is loaded from those bytes; the backend
   compiles no Metal source at runtime.
6. Pipeline creation must restate every baked constant with the value it
   was compiled with and may set only the entry point's
   `function_constant_ids`, so a backend swap cannot change what a
   recipe means.
7. Bind groups are not argument buffers: each binding is set at the slot
   the ABI names, array lengths go through the sizes buffer as `u32`
   (larger sizes are refused) and immediates through their own slot.
8. Surfaces need an AppKit window handle and are created on the main
   thread; only the acquisition worker configures the layer afterwards.
   A `nextDrawable` timeout surfaces as `SurfaceIssue::Timeout`.
9. Timestamps are offered only when counter sampling is available and
   the CPU and GPU clocks calibrate; otherwise `TIMESTAMP_FEATURES` are
   removed from the adapter's capabilities. Counter writes are ordered
   after earlier passes by a shared event signalled and waited inside
   the same command buffer, not by a CPU wait.
10. `video_decode_profile_support` answers `Fact::unavailable`, and
    `all_formats` leaves out `TextureFormat::Nv12`, so none is created.
11. A shared texture travels as a Mach send right plus a Metal layout
    record; the importer refuses one exported by a device with another
    registry ID. No ownership transfer is needed between processes.
12. Host-reachable buffers are read in place once their last submission
    completes, with Managed storage synchronized by a blit first; private
    buffers need `COPY_SRC` and are copied to a Shared staging buffer.

## Dependencies

- `acacia-rhi` (the contract), `acacia-core` (shared enums such as
  `CompareFunction`); `parking_lot`, `raw-window-handle`, `thiserror`,
  `tracing`; on macOS the `objc2` crates for Metal, Quartz Core, AppKit,
  IOSurface and Foundation, and `dispatch2`.
- Must not depend on another RHI backend: `validate_host_graph` in
  `acacia-build` rejects a runtime host graph with a second backend crate.
- Dependents: `acacia-gpu` (macOS, `crates/acacia-gpu/src/selection.rs`)
  and `acacia-shader-aot` (`authoring`,
  `crates/acacia-shader-aot/src/package/metal.rs`).

## Features

- `submit-validation` (default): runs `OrderedSubmission::validate`
  before encoding. `acacia-gpu` forwards its own `submit-validation`.
- `authoring`: exposes `encode_metal_backend_abi` for the shader
  compiler. A tooling feature under `edge-feature-purity`, and refused
  in runtime host graphs by `validate_host_graph`.

## Testing

- Unit tests under `src/tests/`, one module per source module.
  `src/tests/abi/codec` and `src/tests/acquisition` run on every host;
  the device tests under `src/tests/macos/` open the first Metal device
  and expect one. The timestamp tests skip native sampling on a device
  without counter support unless `ACACIA_REQUIRE_GPU=1`;
  `src/tests/macos/commands` runs only without `submit-validation`.
- Steps: `breadth.acacia-rhi-metal`.

## Entry points

- `MetalBackendFactory`, registered as the `metal` backend in
  `crates/acacia-gpu/src/selection.rs`.
- `decode_metal_backend_abi`, and with `authoring`
  `encode_metal_backend_abi`.
