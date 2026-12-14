# acacia-video-vulkan

AV1 hardware decoding through Vulkan Video (`VK_KHR_video_decode_av1`) on
the renderer's own logical device, as a `DecodeBackend` for the registry
in `acacia-video`.

Package: `acacia-video`. Zone: runtime.

## Responsibilities

- Owns `VulkanBackend`, its only public item: the device probe, an AV1
  OBU parser that lowers headers into Vulkan standard-header structs
  (Vulkan Video takes parsed headers, not an elementary stream), the
  video session with its DPB, and GPU copies into an `Nv12` exchange ring.
- Builds only on Linux and Windows (`#![cfg]` in `src/lib.rs`); elsewhere
  the crate is empty. On macOS `acacia-video-videotoolbox` decodes.
- Creates no Vulkan device and no demuxer of its own: it borrows the
  `VulkanInterop` of `GpuDevice::vulkan_interop` and demuxes through
  `OpenedAv1Track` from `acacia-video`.
- Must not turn on the `wgpu` feature of `acacia-gpu`, which would move
  every device of the build off the native backend it borrows
  (`vulkan_video_leaves_acacia_gpu_on_the_native_backend` in
  `acacia-dev-policy`).

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `VulkanBackend`: `DecodeBackend` with `BackendId::Vulkan`; probes the device once, checks media in `probe`, refuses in `open` before demuxing |
| `decoder` | `VulkanDecoder`, the `VideoDecoder`: packets to `Parser` to `Session`, frame timing through `FrameTimeline`, seek, interrupt |
| `av1` | `Parser` over OBUs (`obu`, `bitstream`): sequence and frame headers (`sequence`, `frame`, `frame_refs`, `frame_type`), coding parameters (`params`, `motion`), tile groups (`tiles`), `ReferenceSlots` (`reference`), `StdSequenceHeader` and `StdPictureInfo` (`std_video`) |
| `probe` | `probe_vulkan` to `ProbeSupport`; format choice in `src/probe/formats.rs`, `DpbLayout` in `src/probe/layout.rs`, queue families and `Readback` in `src/probe/queues.rs` |
| `session` | `Session`, one `VkVideoSessionKHR` and every object it owns: creation (`create`), DPB slots (`dpb`), command recording (`commands`), bounded submission (`submit`), cross-family copy (`handoff`), NV12 exchange ring (`ring`), images and buffers (`resources`), `limits`, `profile`, `SessionError` |
| `barrier` | `PipelineBarrier2`: the core or KHR entry point of `vkCmdPipelineBarrier2` |

## Key types

- `ProbeSupport`: device facts `probe_vulkan` proved once: the decode
  queue family, `Readback`, `VideoCapabilities`, `OutputMode` (DPB and
  output distinct or coincident), `DpbLayout`, picture and reference
  `ImageFormat`. Every `Session` is built from it.
- `Session`: one video session per active sequence header. `decode`
  takes a `DecodeSubmission` and publishes to the `Nv12` ring;
  `show_existing` republishes a showable slot; `reset` follows a seek.
- `ReferenceSlots`: AV1's eight reference names mapped to DPB slots.

## Flow

1. `VulkanBackend::new` runs `probe_vulkan` in Vulkan Video's dependency
   order: physical extensions, a queue family with AV1 decode, profile
   capabilities, synchronization2, enablement on the logical device and
   its recorded video queue, the readback queue, DPB slot counts, then
   formats. A failure is `Unsupported::NoDeviceSupport` naming the check.
2. `probe` accepts AV1 in WebM, Matroska or MP4 with playable audio and a
   coded size inside the device range; `open` hands the stored decline
   back before it touches the source.
3. `VulkanDecoder::open` parses the track's codec configuration and
   creates a `Session`; a different sequence header in a packet replaces
   it (`activate_sequence`).
4. Per packet `Parser::parse_packet` yields `ParsedFrame::Coded` or
   `ParsedFrame::ShowExisting`. `Session::decode` uploads the packet,
   resolves the references, takes a free DPB slot, acquires a spare
   `Nv12` ring slot when shown, records decode and two-plane GPU copy
   (queueing `queue_video_frame_sync` and QF release when needed), waits
   on its fence, and wraps the published `ExchangeFrame` in
   `FramePayload::GpuNv12` with `cicp_frame_color`.
5. A seek moves the demuxer, resets the session and parser, and discards
   frames that end before the target.

## Invariants and decisions

1. The backend borrows the renderer's device. Every submission goes
   through `VulkanInterop::with_video_queue` or `with_render_queue`, under
   the gate that serializes the renderer's own submissions.
2. A device decline never leaves a half-opened reader or Vulkan object:
   the probe runs once in `VulkanBackend::new`, and `open` checks it
   first.
3. Scope is AV1 Main, 8-bit, 4:2:0, base layer, no film grain. Other
   sequences are `ParseError::UnsupportedSequence`; `require_base_layer`
   refuses a scalable packet before any state changes; a picture that
   applies grain fails. All map to `VideoError::Unsupported`.
4. Frames remain GPU-resident in a three-image `TextureFormat::Nv12`
   exchange ring (`Nv12Ring`). The decode queue copies planes directly and
   releases to the render queue when families differ (waited via
   `VulkanInterop::queue_video_frame_sync`); if the decode family cannot
   transfer, `Handoff` copies on the render queue and acquires the DPB
   picture back before the next decode.
5. Decoded output pictures use identity-mapped `G8_B8R8_2PLANE_420_UNORM`
   (distinct DPB references also accept `G8_B8_R8_3PLANE_420_UNORM`),
   requested with no image create flags. `backing_image_extent` pads images
   to even sizes; the session and picture resources keep the exact coded
   extent.
6. `DPB_SLOT_COUNT` slots back the eight reference names and a setup
   slot, as separate images or one layered image (`DpbLayout`). A
   `showable` picture stays on GPU (directly in DPB for `Coincide`, or
   in a per-slot backup `ImageResource` for `Distinct`) for
   `show_existing_frame`, until no reference name holds its slot.
7. One submission is in flight at a time. The fence wait polls the
   interrupt flag every `FENCE_POLL` up to `FENCE_DEADLINE`; a `Session`
   dropped with its fence unsignaled leaks its objects and the device
   owner instead of destroying resources the GPU may still use.
8. Output must equal rav1d exactly: `BACKEND_TOLERANCES` in
   `acacia-video-fixtures` declares 0 for `BackendId::Vulkan`, and an
   ignored test asserts the declared number is the one measured.

## Dependencies

- `acacia-video` (default features off): the registry types, decode
  traits, `OpenedAv1Track`, `FrameTimeline`, `cicp_frame_color`. On Linux
  and Windows `acacia-gpu` (`GpuDevice`), `acacia-rhi-ash`
  (`VulkanInterop`) and `acacia-rhi`; `ash`, `thiserror`.
- Must not enable `acacia-gpu/wgpu` (`fast.dev-tests-policy`).
  `acacia-video` cannot depend on it (a cycle).
- Dev: `acacia-video-fixtures` (conformance suite, committed fixtures,
  rav1d references), `acacia-core`.
- Dependents: `acacia-runtime` on Linux, under its `acacia-video`
  feature.

## Testing

- `src/tests/` mirrors the modules. `av1` parses the contract clips and
  `hardware_decode_256.webm` from `crates/acacia-video/src/decode/fixtures/`;
  `decoder`, `probe`, `session` and `src/tests/session/limits/` need no device.
- `backend` and `conformance` share one native-Vulkan `GpuDevice`
  (`gpu_or_skip`), skipped without one unless `ACACIA_REQUIRE_GPU=1`.
  `src/tests/backend/device.rs` reads the device's support apart from the
  probe, so a decline is checked against what the device reports.
- `conformance` runs the `ConformanceSuite` of `acacia-video-fixtures`
  over `committed_fixtures` on a registry the test builds, forcing
  `BackendId::Vulkan`, then `BackendId::Av1Software` to prove fallback.
  A device without AV1 turns each fixture into a named decline.
- Steps (no breadth step): `gpu.video-vulkan-decode` on linux-x86_64,
  with `src/tests/backend.rs`, `src/tests/conformance.rs`,
  `src/tests/session/resources.rs` and `src/tests/session/ring.rs` pinned
  in `crates/acacia-dev-catalog/src/gpu_sources.rs`;
  `gpu.video-vulkan-av1-hardware` runs the ignored tests
  (`decoding_is_complete_on_supported_hardware`,
  `the_declared_vulkan_tolerance_is_the_delta_this_hardware_measured`)
  where the `vulkan-av1-decoder` probe finds a decoder.
- `examples/decode_cost.rs` measures per-frame decode time for `rav1d`
  and Vulkan across 720p, 1080p and 2160p (`video-decode-cost` in
  `benchmarks.toml`).

## Entry points

- `VulkanBackend::new`, passed to `BackendRegistry::new` or
  `install_backends` ahead of `Av1Backend`. `acacia-runtime` installs it
  on Linux once the renderer's device exists; this crate's tests build
  registries of their own with it.
