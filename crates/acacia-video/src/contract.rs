//! What Acacia's media playback guarantees, and what it does not.
//!
//! This module carries no code. It is the v1 media contract: the surface
//! games and tools may rely on, stated where the constants it quotes live so
//! that moving one is visibly moving the other. Anything not stated here is
//! not promised.
//!
//! The six versioned surfaces that carry this contract, and the rule that
//! moves them together, are in section 13.
//!
//! # 1. Supported targets
//!
//! Desktop build targets are Windows, Linux, and macOS. A release claim also
//! requires a completed packaged-player qualification report for its exact
//! candidate revision on each advertised target. Registration of a test is not
//! deployment evidence. Mac ARM64 and Linux x86-64 have qualification hosts;
//! Windows packaged playback remains unqualified until a Windows host passes.
//! macOS ships Apple Silicon only --
//! `Platform::MacOs` maps to `aarch64-apple-darwin` and there is no x86_64 game
//! target, so Intel Macs are out of scope. That removes the x86 assembly path,
//! nasm, and universal binaries from the macOS build.
//!
//! Android, consoles, and browser targets are not v1 targets. WebCodecs is
//! measured rather than shipped; see section 4.
//!
//! # 2. The guaranteed profile
//!
//! **AV1 video, Opus audio.** One profile, no compatibility profile, no second
//! format path.
//!
//! Runtime soundtracks are mono or stereo Opus. The eight-channel author-input
//! ceiling allows surround sources to be converted; it does not promise
//! multistream Opus playback. Automatic import preserves only runtime-compatible
//! media and otherwise transcodes or explicitly refuses it. Strict preservation
//! rejects incompatible profiles before publication. The existing
//! `reject_unsupported_profile = false` setting explicitly opts out of that guard.
//!
//! Runtime supports compatible Matroska/WebM and MP4 sources as well as the
//! canonical transcoded artifact. Preserved artifacts pass the runtime container
//! and picture validator, plus the soundtrack channel-profile check. FFmpeg
//! belongs to the importer and does not ship in the player.
//!
//! **What the importer accepts is a host capability, not a guarantee.**
//! Editor-side FFmpeg is system-linked, so Acacia guarantees none of H.264,
//! HEVC, VP9, GIF, AAC, Opus, or author-side AV1 decoding. Every one of them is
//! present or absent according to how that machine's FFmpeg was built, and the
//! import refusal names the codec rather than implying the format is
//! unsupported everywhere. Only the engine-side AV1 and Opus profile is
//! guaranteed, because that is the one Acacia carries itself.
//!
//! # 3. rav1d is the permanent software baseline
//!
//! The registry enumerates the backends compiled in for the target, probes each
//! against the device, and takes the first that reports support. **rav1d is the
//! terminal backend and is never skipped.** `BackendRegistry::new` refuses a
//! backend list with no terminal backend, with more than one, or with the
//! terminal one anywhere but last, where it would silently shadow everything
//! after it.
//!
//! This inverts the usual arrangement, and the inversion is the point. Apple
//! exposes no AV1 decoder at all below M3 --
//! `VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1)` returns false and
//! `VTDecompressionSessionCreate` fails with `kVTCouldNotFindVideoDecoderErr`
//! on every M1 and M2. There is no platform-decoder baseline for AV1. Software
//! decode is therefore the guarantee and hardware is the optimization. The
//! hardware backends reclaim CPU; they do not enable anything rav1d cannot do.
//!
//! A host installs the hardware backends it linked through
//! `acacia_video::install_backends`, once, before the first clip opens. The
//! core crate cannot name the backend crates because they depend on it, so the
//! direction is inverted here too: the machine tells the registry what it has
//! rather than the registry reaching for it. Installing twice, or installing
//! after a registry has already been built, is an error rather than a silent
//! no-op, because either one means a clip is already playing on a registry that
//! does not match the list.
//!
//! The runtime is that host for every player on Linux. Once its renderer's
//! device exists it installs Vulkan Video on that device. The first app with a
//! device in a process installs, and any later app in the same process plays
//! through that list. Players elsewhere decode with rav1d.
//!
//! Selection is observable and overridable. `VideoSnapshot` carries which
//! backend was chosen and why the others declined, as structured data.
//! `ACACIA_VIDEO_BACKEND` forces one, parsed as a pure function over the value
//! so an unknown name is an error rather than a silent default. **Forcing
//! removes the fallback on purpose**: a conformance run that quietly completed
//! on the software decoder would report the hardware backend as passing.
//!
//! A decline at probe is a device limit. A failure at open is a bug. They are
//! recorded separately, and a third answer is recorded separately again: a
//! backend that is compiled in but finds no device, or is switched off by
//! policy, is **absent** rather than declining. The distinction is load-bearing
//! for the conformance suite, which credits a decline on hostile media as a
//! correct refusal. Crediting a machine with no decoder for refusing a broken
//! clip would put hardware evidence in the report for hardware that does not
//! exist.
//!
//! A backend whose real answer is only knowable by opening -- FFmpeg, whose
//! support depends on how the build was configured -- accepts at probe and is
//! allowed to fail at open.
//!
//! # 4. Per-backend hardware coverage and validation status
//!
//! Stated plainly, because the honest answer is the deliverable here rather
//! than a favourable one.
//!
//! **Any hardware backend whose conformance suite did not run against real
//! hardware stays opt-in at freeze, and this contract names it as unvalidated
//! rather than implying support.** Being switched off is reported as
//! `Unsupported::Disabled` rather than by omission, so a device report
//! distinguishes "this machine cannot" from "we have not proven it yet".
//!
//! Every backend is judged against the same committed fixtures, with the same
//! rav1d-recorded references, by the same suite. The shipped per-backend
//! tolerance is `BACKEND_TOLERANCES` in `acacia-video-fixtures`, and every
//! entry below states where its number came from.
//!
//! ## rav1d (software)
//!
//! **Validated, always on, terminal fallback**
//!
//! The full conformance suite over every committed fixture. Measured on an
//! Apple M4: 20 of 20 fixtures passed, 0 failed, maximum sample delta 0.
//! rav1d reproduces the references it recorded with no sample differing at
//! all.
//!
//! ## VideoToolbox
//!
//! **Validated on Apple silicon, opt-in**
//!
//! The suite in `acacia-video-videotoolbox`, run on an Apple M4: 20 of 20
//! fixtures passed, 0 failed, maximum sample delta 0 against the rav1d
//! references, and the tolerance the shipped table declares is the delta that
//! run derived rather than a number asserted beside it. A separate
//! installation test
//! shows the shipping registry selecting VideoToolbox rather than falling
//! through to rav1d, and the hardware decoder returning a frame. The M1/M2
//! negative case -- probe reports unsupported, registry falls to rav1d, no
//! error reaches the player -- is **not** confirmed on that hardware, because
//! no M1 or M2 was reachable.
//!
//! ## Vulkan Video
//!
//! **Validated on AMD and NVIDIA, installed by the runtime on Linux**
//!
//! The suite in `acacia-video-vulkan`, forcing Vulkan through its registry
//! policy, run on an AMD Radeon RX 9070 XT under RADV (GFX1201, Mesa 26.2.4):
//! 20 of 20 fixtures passed, 0 failed, maximum sample delta 0 against the
//! rav1d references, and the tolerance the shipped table declares is the delta
//! that run derived. That device takes the separate-images DPB path, one image
//! per slot, and reads pictures back on its graphics queue family.
//!
//! An RTX 3090 on driver 580.65.06, Vulkan 1.4.312, decodes the six-frame
//! 256x256 AV1 fixture and the post-seek frame matching rav1d exactly,
//! per-plane tolerance zero. That device reports no optional video capability
//! flags, so it takes the layered-DPB path, and its `minCodedExtent` is
//! 128x128. It was measured by the backend's own hardware comparison rather
//! than the shared suite, because it was reachable then and is not now.
//!
//! ## WebCodecs
//!
//! **Measured, not a backend, and not a shipping route in v1**
//!
//! A committed browser runner serves a page on loopback and asks the browser
//! itself. On headless Chromium 145 on Apple M4: `av01.0.04M.08` is refused
//! with `prefer-hardware`, accepted with `prefer-software`, accepted with
//! `no-preference`, Opus accepted, secure context true. Safari and an M1 were
//! not reachable.
//!
//! **WebCodecs is not a backend, and that was measured rather than assumed.**
//! Three things stand in the way, and only the third is structural.
//!
//! First, rav1d does not build for wasm32: `cargo check -p acacia-video
//! --no-default-features --target wasm32-unknown-unknown` produces 39 errors,
//! fifteen `E0432` for `libc::ptrdiff_t`, `intptr_t`, and `uintptr_t`, and
//! twenty-four downstream `E0425` and `E0689`. `libc` defines all three only
//! under `wasi/`. Second, that is the only blocker in the dependency closure:
//! the same check over `acacia-core`, `acacia-ecs`, `acacia-app`,
//! `acacia-binary`, and `acacia-loader` succeeds, and symphonia and ropus both
//! produce wasm32 metadata. Third, and decisively, `DecodeBackend::probe` and
//! `VideoDecoder::next_frame` are synchronous, while `isConfigSupported` and
//! WebCodecs decode output are asynchronous. A WebCodecs backend needs an
//! asynchronous decode contract in the core crate, added for a target the
//! contract does not ship.
//!
//! **So on the web there is no software floor beneath WebCodecs**, and the
//! contract for that target is a refusal with a named error rather than a
//! fallback. The earlier plan asked for a WASM rav1d fallback to take over when
//! `isConfigSupported` returns false; no such path exists, and `rav1d-safe`,
//! the safe SIMD fork, is AGPL-3.0-only or commercial, which a game engine
//! cannot take.
//!
//! # 5. Licensing and patents
//!
//! AV1 and Opus use royalty-free licensing frameworks. That is not a guarantee
//! of zero distribution obligations or freedom from third-party patent claims.
//! Preserve required copyright, licence and patent notices for the actual
//! shipped dependency graph. Opus's terms include notice conditions and
//! expressly do not assure non-infringement of third-party rights:
//! <https://opus-codec.org/license/>.
//!
//! The player includes MPL-2.0 components such as Symphonia. MPL is file-level
//! copyleft: distribution requires source availability for covered files and
//! preservation of applicable notices. It permits combination with proprietary
//! code; it does not require an entire game to become open source. See
//! <https://www.mozilla.org/en-US/MPL/2.0/FAQ/>.
//!
//! FFmpeg is confined to authoring/import builds. The player dependency gate
//! enforces the repository's licence policy, not a blanket absence of copyleft,
//! and cannot establish patent clearance. Release packaging must retain the
//! notices and source-access information required by the resolved dependencies.
//!
//! # 6. Media limits
//!
//! Decoder/header checks bound the corresponding dimensions, timing, tracks
//! and parser work before the guarded decode allocations. They do not precede
//! every allocation: `VideoClip::from_bytes` first copies the entire borrowed
//! compressed payload into owned memory, then opens its decoder. Clip clones
//! and decoder readers share that allocation. The ordinary asset loader is
//! therefore whole-source resident, not zero-copy archive-range playback.
//!
//! v1 assumes controlled authored assets whose compressed residency is budgeted
//! by the application. There is no per-source or aggregate compressed-residency
//! admission ceiling. Arbitrarily large or untrusted source loading is outside
//! this guarantee until such a policy is implemented. Header/decode ceilings
//! below are safety limits, not supported real-time workload dimensions.
//!
//! Author-input limits use `crates/acacia-video/src/decode/limits.rs` defaults:
//!
//! | Limit | Ceiling |
//! |---|---|
//! | `MAX_WIDTH` | 7680 |
//! | `MAX_HEIGHT` | 4320 |
//! | `MAX_PIXELS_PER_FRAME` | `MAX_WIDTH * MAX_HEIGHT` |
//! | `MAX_FRAME_RATE` | 240.0 |
//! | `MAX_DURATION_SECONDS` | 14400.0 (four hours) |
//! | `MAX_STREAMS` | 16 |
//! | `MAX_AUDIO_CHANNELS` | 8 |
//! | `MAX_AUDIO_SAMPLE_RATE` | 192000 |
//! | `MAX_SOURCE_METADATA_BYTES` | 1048576 (author input) |
//! | `MAX_DECODE_WORK` | 1e12 |
//!
//! Runtime Matroska `Tags` payloads have a separate 64 KiB structural limit.
//! Rich author metadata can be normalized by transcoding; strict preservation
//! must satisfy the runtime guard. Successful publication is atomic.
//!
//! **Two of these are not stated by any header, and they are the two that
//! matter.** Total pixels is what an allocation actually costs, so a 30000x1200
//! source passes a width and a height ceiling raised for panoramas and is still
//! refused on area. Decode work -- duration times frame rate times pixels --
//! bounds a *request* rather than a *frame*: a 4K clip four hours long states
//! nothing out of range anywhere and is still more decoding than an import may
//! ask for.
//!
//! **Decoded frame bytes is deliberately not a separate ceiling.** It is pixels
//! times 1.5 for every profile the engine decodes, so a second limit over it
//! would be the pixel ceiling written again in different units, and two
//! ceilings over one fact is how they come to disagree.
//!
//! **A container that misstates its size is judged on the size it carries.**
//! `avformat_find_stream_info` parses the AV1 sequence header, so patching
//! Matroska's `PixelWidth` does not change what reaches the limits. A lying
//! container cannot smuggle a larger allocation past a ceiling.
//!
//! Output dimensions refuse a value below 2, because AV1 4:2:0 has no whole
//! chroma plane for a one-pixel dimension.
//!
//! # 7. Threading model and surface concurrency budget
//!
//! The release qualification workload is four concurrent 1920x1080 AV1/Opus
//! sessions plus four Balanced time-stretched voices, 48 kHz stereo, 512-frame
//! render blocks, with pause, seek, rate changes and thirty scene replacements.
//! The manual driver uses the production render worker's USER_INTERACTIVE QoS
//! on macOS. Thread CPU time is reported for diagnosis; wall time is the gate.
//! On a named qualification host it requires zero render calls over 10.667 ms,
//! zero soundtrack underrun frames, exactly four peak decoder leases, and at
//! most 50 ms for each complete scene unload. Unload timing begins before stop,
//! drop, lease release and worker reaping. The test fails on these limits.
//! This manual-output mixer workload is distinct from the packaged native-output
//! test; it is not a physical loopback or a general OS callback deadline guarantee.
//! Limits beyond this workload require additional host-specific qualification.
//! The allocation-accounting soaks remain narrower tests, not substitutes for it.
//!
//! **The budget is stated in decode threads and enforced as a product.** It is
//! not one thread per surface, and the premise that it was is the thing
//! measurement corrected: `re_rav1d` defaults `n_threads` to zero, which it
//! reads as every logical processor, and it does that per decoder. Measured on
//! a 27-processor host, one open decoder took the process from 2 threads to 29,
//! and three took it to 83. libavcodec's default is the same shape. That
//! default is right for a command-line transcoder, which is the only thing
//! running; it is wrong for a game, which also renders, mixes, and runs a job
//! system on the same cores, and it is wrong per surface rather than once.
//!
//! Single-stream throughput is not what the budget protects. dav1d clears 1080p
//! at over 100 fps on one 2016 phone core, so one thread per decoder plays the
//! canonical profile with headroom; the threads are for latency and for 4K.
//! What it protects is the machine from being handed to video several times
//! over.
//!
//! `DecodeBudget::threads_per_decoder` is half the host's parallelism divided
//! by `DecodeBudget::SHARED_BETWEEN`, which is 4, floored at one, and fixed
//! before any decoder opens, because rav1d takes `n_threads` at construction
//! and cannot be resized. `DecodeThreads` makes "never zero" a type-level fact,
//! since zero is exactly the value that means unbounded.
//!
//! `DecodeBudget::MAX_DECODERS` is 8, and it is larger than `SHARED_BETWEEN` on
//! purpose. The two bound different things. The decoder cap bounds the cost
//! each decoder carries whether or not it is playing -- a demuxer, a reference
//! frame buffer, and a worker thread, none of which shrink on a small machine
//! -- and eight is past any authored document and short of a runaway. The
//! thread share has to be fixed before any decoder opens, so it is set for the
//! case that happens rather than for the cap: documents with more than four
//! playing at once exist, and they oversubscribe by the difference rather than
//! making every ordinary document decode on one thread.
//!
//! **The floor wins over the budget, deliberately.** A decoder with no thread
//! is not a decoder, so a host too small to give each one a thread
//! oversubscribes rather than refusing to play.
//!
//! **The budget lives on `VideoState`, not process-wide.** The count it caps is
//! a property of a document: a world is what holds surfaces, and a cap shared
//! between worlds would make one document's video wall refuse another's. The
//! thread share is sized from the host either way, so two worlds that both play
//! video do cost twice the threads -- which is the editor previewing a game,
//! where there really are two players. That is named rather than hidden.
//!
//! The installed backend list is the opposite case and is process-wide, because
//! which decoders a machine has is a property of the machine and the build
//! rather than of a world.
//!
//! Past the cap, opening a surface fails with `VideoErrorCategory::Capacity`
//! and **is retryable**: another surface stopping is what frees the room.
//! Nothing is wrong with the media or the device, and the contract says so by
//! giving that case its own category.
//!
//! The budget is checked before a decoder opens rather than after, because a
//! decoder opened and then refused room would have spawned its threads only to
//! tear them down again, which is the spike the budget exists to prevent.
//!
//! **Frames are bounded by count, not by bytes.** A 4K frame is 11.9 MiB of
//! planes where a 64x64 one is 6 KiB, so a byte ceiling generous enough for one
//! document's picture refuses another's outright. Outside its backend, one
//! surface holds at most five decoded frames: the two the bounded response
//! channel accepts, the one `StreamState::current` shows, and the two the
//! worker owns while advancing to a target. It cannot get further ahead than
//! that, because `mpsc::sync_channel` blocks the worker's send rather than
//! queueing behind it. That is 40 frames engine-wide at `MAX_DECODERS`.
//!
//! A backend's reorder window is additional and bounded by that backend.
//! VideoToolbox keeps sixteen copied pictures and may momentarily own the
//! seventeenth while selecting the earliest timestamp, so its conservative
//! per-surface bound is twenty-two owned frames -- 176 engine-wide, about 522
//! MiB at 1080p or 2.04 GiB at 4K. Native codec working memory, including the
//! hardware DPB drained during a seek, is device-owned rather than one of these
//! published frames.
//!
//! **Dropping a stream is bounded.** A stream is dropped from the video system,
//! on the frame that took its surface away, so an unbounded join is an
//! unbounded hitch. The order is interrupt, disconnect, wait, walk away. A
//! worker that does not answer within the shutdown budget is detached rather
//! than waited for; it owns everything it still needs, including its budget
//! lease, so it finishes its call, finds its request channel gone, and returns.
//! The lease rides with the worker for exactly that reason: held by the stream
//! it would return the room the moment the stream dropped, while a detached
//! worker still ran the threads that room paid for.
//!
//! **FFmpeg is outside the budget rather than faking parity with it.** It is
//! editor-only and one-shot.
//!
//! # 8. Timing and seek semantics
//!
//! Stated once, by `FrameTimeline`:
//!
//! - Presentation time is track-relative. A track that starts late does not
//!   present late.
//! - A frame arriving with no timestamp is placed at the nominal rate,
//!   continuing the sequence rather than collapsing to zero.
//! - Time never goes backwards and never stands still.
//! - An unusable duration becomes the nominal one.
//! - A seek restarts the sequence.
//!
//! **No reordering is performed.** Output is in presentation order already --
//! that is rav1d's contract and libavcodec's -- so a reorder buffer here would
//! be a second opinion about something neither decoder is guessing at.
//!
//! **A clip is as long as its longest track.** Both backends are
//! container-first. An earlier divergence where the AV1 backend preferred the
//! video track's duration was closed, because a conformance run finding the two
//! disagreeing would be reporting a preference difference as a decoding one.
//!
//! **Seek coverage rule.** After a seek to a target, the presented frame must
//! satisfy `pts + duration > target`, not merely `pts <= target`, which the
//! pre-seek frame also satisfies.
//!
//! One contract, two mechanisms, and the difference is forced rather than
//! stylistic: FFmpeg's own frame durations are unreliable, so it times a frame
//! from the following frame's presentation stamp, while the AV1 backend carries
//! the container's per-packet duration through the reorder. The cross-backend
//! test opens the same file through both and compares duration and every
//! frame's pts and duration within 1.5 ms.
//!
//! **Frames tile the clip**: in order, never overlapping, and covering it to
//! the end. A frame that began before its predecessor finished would be shown
//! twice, and a clip whose frames stop short of its stated length ends on a
//! held picture.
//!
//! The tiling is near-exact rather than exact, and that is a known media fact
//! kept as a documented finding rather than treated as a defect. Matroska
//! states both timestamps and block durations in whole milliseconds, so a rate
//! that does not divide a millisecond cannot tile its own timeline exactly. The
//! slack allowed is one container tick, which is tight enough to catch frames
//! stopping halfway and narrow enough that changing a fixture's rate cannot
//! turn the test into a hidden assumption about nominal frame duration.
//!
//! # 9. Colour policy
//!
//! Decoders output planar I420. **The GPU does the conversion; the CPU never
//! does.** Three `R8Unorm` plane textures are uploaded and converted in
//! `shaders/ui/ui_image.wgsl` (the `PLANAR_YUV` variant). There is no packed-RGBA path in the v1 pipeline
//! and no producer for one; `upload_surface_rgba` was deleted rather than given
//! a sibling.
//!
//! Chroma planes are sized to their own visible extent, so all three planes
//! take the same normalized coordinate and the sampler performs the 2x
//! upsampling. The decoder's row padding never reaches the shader.
//!
//! The transfer function is applied explicitly by `transfer_to_linear` rather
//! than by asking the sampler to treat the texture as sRGB. Three `R8Unorm`
//! planes carry no colour space, so the curve has exactly one site.
//!
//! Engine output primaries are BT.709.
//!
//! Primaries are converted as well as the curve. `gamut_conversion_matrix`
//! takes linear source light into `FrameColor::OUTPUT_PRIMARIES`, and the
//! matrices are derived from the published chromaticities rather than copied:
//! each set's RGB-to-XYZ matrix is built from its primaries and D65 white, and
//! the result is `XYZ_to_sRGB * RGB_to_XYZ`. Both spaces are D65, so no
//! chromatic adaptation is involved and every matrix maps white to white
//! exactly. Out-of-gamut light is clipped rather than mapped, because inventing
//! a rendering intent is a decision this lane has no evidence to make and
//! clipping is at least the decision the display would make.
//!
//! The terminal AV1 decoder accepts explicit BT.709 and BT.601-family matrix
//! coefficients (BT.470BG/BT.601). Only unspecified matrix metadata receives the
//! resolution-based fallback. Explicit BT.2020 NCL/CL, identity, FCC, SMPTE240
//! and other unsupported coefficients are rejected, never silently read as 709.
//! Import must normalize a supported conversion or refuse the source.
//!
//! Primaries are a separate property from the YUV matrix. BT.2020 primary
//! conversion exists but does not imply support for BT.2020 matrix coefficients
//! or HDR. `ColorPrimaries::Bt601` still combines several primary sets and uses
//! identity conversion; exact distinction between those sets is deferred.
//!
//! `wgpu::ExternalTexture` is deliberately not used in v1.
//! `BindingType::ExternalTexture` is `unimplemented!()` -- a panic, not a
//! fallback -- on Vulkan and GLES, and Vulkan is the primary Linux backend and
//! the one Vulkan Video decodes into. Plane layouts and the descriptor's matrix
//! and transfer fields match `ExternalTextureFormat` so that adopting it later
//! is a presentation-side swap with no public API movement.
//!
//! # 10. Filesystem-source policy
//!
//! **A path is read only when an approved root contains it, and nothing is
//! approved by default.**
//!
//! A shipped player approves nothing and therefore reads nothing. The editor's
//! viewport and play mode approve the open project's directory, which is where
//! the development affordance belongs. There is no development-or-release mode
//! flag, because a default of deny needs no such signal and `debug_assertions`
//! answers a question about the compiler rather than about who is running the
//! binary.
//!
//! **The release opt-in is a project setting, not a function, and that is the
//! security half.** `VideoFilesystemSettings` is authored as
//! `settings/project/video_filesystem.toml`, baked with every other project
//! setting, and fixed before the process starts. An ABI function would let
//! running code widen its own sandbox. For the same reason there is **no
//! environment override**, which is the one place this departs from the backend
//! registry: `ACACIA_VIDEO_BACKEND` changes how a clip is decoded, where one
//! here would change what a process may read, and a sandbox any environment can
//! open is not one.
//!
//! **The setting adds roots rather than assigning them.** The default approves
//! nothing, so the only root an assignment could take away is one a host asked
//! for on purpose.
//!
//! **`resolve` answers with the approved `PathBuf` rather than with a
//! boolean**, and every caller uses that answer, including the failed-source
//! fingerprint that notices an author fixing a file. Checking one path and
//! opening another is how a sandbox comes to guard nothing. Comparison is by
//! path component after both sides are resolved, with `..` folded.
//!
//! # 11. Error and event semantics
//!
//! Two closed sets, held apart on purpose. `VideoError` is the decoding
//! vocabulary -- `Decode`, `Unsupported`, `Empty`, `Source`, `Capacity`,
//! `Interrupted` -- and `VideoErrorCategory` is what crosses the ABI to a game:
//! `Source`, `Unsupported`, `Decode`, `Empty`, `Presentation`, `Capacity`.
//!
//! They are not the same list, and the two differences are the reason for the
//! split. `Interrupted` never reaches a game and earns no category of its own:
//! production interrupts come from teardown, which has already dropped the
//! channel the report would arrive on, and an importer replaces a deadline
//! expiry with the author-facing budget error it can explain. `Presentation` is
//! the opposite case, a category with no decoding error behind it: a frame
//! decoded and could not be put on the GPU, so the surface shows nothing while
//! the playback behind it is healthy. Cancellation and an expired deadline both
//! produce `Interrupted` rather than inventing a second error.
//!
//! Capability refusals are structured rather than stringly typed. `Unsupported`
//! covers codec, container, audio codec, resolution, device availability
//! (`NoDeviceSupport`), and policy (`Disabled`). Seek, VFR, pixel format, and
//! track count are **not** modelled, because no backend can answer them without
//! opening the source; they belong with the demuxer. The enum is
//! `#[non_exhaustive]`, so those are additions rather than breaking changes.
//!
//! Events are a closed set of discriminants: `SourceLoading`, `SourceReplaced`,
//! `Ready`, `Started`, `Paused`, `Stopped`, `SeekCompleted`, `Ended`, `Looped`,
//! `Stalled`, and `Error`, which carries the playback error.
//!
//! Import publishes no partially written asset. The artifact appears by rename
//! from a deterministic sibling temporary. Cooperative work checks one shared
//! deadline/cancellation control through inspection, validation and conversion.
//! Calls into native codecs may not cooperate: the production worker supervisor
//! bounds the request, grants 250 ms for cancellation, then terminates the worker
//! process and cleans temporary artifacts. The previous successful artifact is
//! preserved. This bounded guarantee belongs to the supervised process path;
//! an in-process native call alone is not forcibly interruptible. A failing
//! stream is named by kind and index.
//!
//! # 12. Explicitly deferred, and stated as such
//!
//! Not in v1, and not implied by anything above:
//!
//! - Live streaming protocols
//! - Android and console targets
//! - Runtime encoding
//! - DRM
//! - Multi-track selection
//! - Subtitles
//! - HDR
//! - Shared decode fan-out
//! - Video materials on world surfaces
//! - True zero-copy import of decoder-owned GPU memory, which needs
//!   `wgpu::ExternalTexture` on Vulkan
//! - Telling the four standard-definition primary sets apart, which needs the
//!   AV1 sequence header's `color_config` parsed in the engine, per section 9
//! - A WebCodecs decode backend, per section 4
//!
//! Planar YUV presentation does ship in v1.
//!
//! # 13. Versioning
//!
//! **The contract moves as one version, and that version is 1.**
//!
//! Six surfaces are versioned:
//!
//! | Surface | Constant |
//! |---|---|
//! | Managed ABI structures | `VIDEO_MANAGED_ABI_VERSION` |
//! | Event discriminants | `VIDEO_EVENT_DISCRIMINANTS_VERSION` |
//! | Backend capabilities | `VIDEO_BACKEND_CAPABILITY_IDENTIFIERS_VERSION` |
//! | Canonical transcoded artifact | `CANONICAL_VIDEO_ARTIFACT_VERSION` |
//! | Importer transcode profile | `acacia_video_ffmpeg::PROFILE_VERSION` |
//! | `VideoClip` metadata | none of its own, by design |
//!
//! The four constants that live in `acacia-video` are held equal by a
//! compile-time assertion in `crates/acacia-video/src/lib.rs` rather than
//! allowed to drift independently. A player reads events, capabilities, and
//! artifacts through one ABI handshake, so four numbers it could compare
//! separately would be four chances to accept three quarters of a contract.
//!
//! The importer's profile is asserted where it is used, in `acacia-import`,
//! because the crate that produces artifacts depends on this one rather than
//! the other way round. `VideoClip` metadata carries no constant because it is
//! read back out of the artifact by `VideoMetadata::from_decoder` rather than
//! stored beside it, so the artifact's version is its version.
//!
//! `require_video_abi` rejects a version that is older **and** a version that
//! is newer, with `StatusCode::InvalidArgument`. A newer managed assembly
//! against an older engine is as wrong as the reverse, and silently accepting
//! the half it understands is how a struct is read at the wrong offset.
//!
//! The canonical artifact carries its version in its own header, behind the
//! magic `AVTR`, so a file states what it is without reference to the binary
//! that reads it.
