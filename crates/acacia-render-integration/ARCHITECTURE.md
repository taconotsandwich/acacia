# acacia-render-integration

Package: none. Zone: dev.

Hosts cross-package rendering, post-processing, UI overlay, particle dimension,
and shader scene integration suites.

## Responsibilities

- Isolate multi-package render feature combinations behind opt-in package
  features with `default = []`.
- Verify cross-package render pipeline authored-merge ordering, 2D/3D post
  chains, downlevel particle storage buffer limits, multi-camera shader
  scenes, package shader corpus coverage, Metal shader library generation, and
  shader variant selection, and host the combined render-pass GPU/CPU benchmark
  (`render_pass_costs`).
- Measure what each post-processing effect costs the GPU (`post_effects`).
- Measure what lights, their shadow maps, probes and the sky cost the GPU
  (`lighting_costs`).
- Count what the CPU does to prepare lights and draw objects (`frame_cpu`).
- Count what a packed game's player does to load assets and scenes
  (`asset_loading`) and to start (`startup`).
- Measure whole frames of an offscreen player (`game_frame`). A player needs a
  baked shader library, and the `*-shader-aot` crates that bake one are out of
  `acacia-runtime`'s package reach.
- Measure what 2D lights and their shadows cost the GPU (`light2d_pass_costs`).

## Layout

- `src/lib.rs`: workspace crate root with `#![forbid(unsafe_code)]`.
- `tests/integration/main.rs`: integration harness wiring the modules
  (`authored_merge`, `package_shaders`, `particle_dimensions`, `post2d_chain`,
  `post3d_chain`, `shader_library`, `shader_scenes`, `shader_selection`) and
  referencing external fixture modules from `acacia-shader-test-support`
  (`capture_outputs`, `compute_kernel`, `hdr_readback`, `lighting`,
  `uniform_sky`).
- `tests/integration/authored_merge/`: authored feature merge ordering tests.
- `tests/integration/package_shaders.rs`: generated `ShaderRegistry` builder
  registering each enabled engine package's `*-shader-aot` crate
  (`just packages sync --write`).
- `tests/integration/particle_dimensions/`: 2D and 3D particle lifecycle and
  downlevel storage buffer validation tests.
- `tests/integration/post2d_chain.rs` and `post3d_chain.rs`: authored 2D and
  3D post-processing chain tests.
- `tests/integration/shader_library.rs`: validates the engine Metal shader
  library corpus on macOS (`metal-toolchain`).
- `tests/integration/shader_scenes/`: frame streaming, mixed camera jobs and
  UI interleaving, 2D camera jobs/frame, 2D skeletal draws (`skeleton2d`), 3D
  sky/subsurface bindings, and render-pass scene validation suites, among them which components an idle
  frame of a still scene marks changed, and the frames `acacia-render`'s
  output stage shows at a brightness and through the color vision filter
  (`render2d_camera_jobs/output_stage.rs`, whose expectations the lit 2D,
  screen overlay and virtual resolution cases share). `compute_bridge` runs a
  project compute shader in a graph pass through `acacia-runtime`'s compute
  bridge, which binds the pass's texture writes by name.
- `tests/integration/shader_selection.rs`: validates WGSL shader selection.
- `benches/light2d_pass_costs.rs`, `benches/render_pass_scenes/lights2d.rs`:
  `light2d-pass-costs`, the same sprites without and with 2D lights and
  shadows. The scene compares its picture with the unlit one before a case
  reports a time.
- `benches/gpu_timing.rs`: the device of both pass benchmarks and how they time
  a pass.
- `benches/render_pass_costs.rs`, `benches/render_pass_scenes.rs`, and
  `benches/render_pass_scenes/deform.rs`: `render-pass-costs` Criterion
  benchmark suite (`gpu-timings`, `acacia-rendering2d`, `acacia-rendering3d`,
  `acacia-particles3d`, `acacia-tilemap`, `acacia-animation3d`, `acacia-cloth`)
  plus shared scene harness reused by `shader_scenes::render_pass_scenes`.
- `benches/post_effects.rs`: `post-effects`, the passes of each effect and the
  whole frame without and with the usual ones. `benches/frame_room.rs` is the
  room it draws and the check of its picture, `benches/frame_device.rs` its
  device and `prepare` step.
- `benches/lighting_costs.rs`: `lighting-costs`, the lighting of the same room
  by point and spot lights, probe volumes, reflection probes and the sky.
- `benches/frame_cpu.rs`: `render3d-frame-cpu`, the instructions of
  `prepare_lights` and of whole frames of objects that share a material or
  override it.
- `benches/asset_loading.rs`, `benches/startup.rs`: `asset-loading` and
  `game-startup` benchmarks (`game-frame` feature).
- `benches/support/`: the packed game that boots without a window
  (`packed_game.rs`), its assets and scenes (`level.rs`), and one counted run
  with one worker for each thread pool (`counted.rs`).
- `examples/game_frame.rs`, `examples/game_frame/worlds.rs`: `game-frame`
  benchmark (`game-frame` feature) and the worlds it draws through
  `acacia_runtime::PlayerComposition`. It includes `package_shaders.rs` by
  `#[path]` to bake its shader library in its `prepare` step.

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `compute_kernel`,
  `hdr_readback`, `lighting`, `uniform_sky`) remain owned by `acacia-shader-test-support` and
  are included via `#[path]` in `tests/integration/main.rs`.
- `[lib]` sets `doctest = false` while keeping library unit tests active.
- `tests/integration/shader_scenes/render_pass_scenes.rs`,
  `benches/render_pass_costs.rs` and `benches/light2d_pass_costs.rs` share the
  single scene harness at `benches/render_pass_scenes.rs` (including
  `particle_scene`).
- A benchmark of `frame_room` compares its picture with the same frame without
  what it times before it reports a time: a pass can be in the frame and draw
  nothing.

## Dependencies

- Only `acacia-core` crates and unowned workspace or external utilities are
  unconditional dependencies.
- All engine-package domain and `*-shader-aot` crates are optional
  dependencies gated behind package-named features matching `packages.toml`.
- `[dev-dependencies]` supplies `acacia-benchmark-support` and `criterion` for
  the benchmarks and `examples/game_frame.rs`, `acacia-node` for the scene
  nodes `lighting_costs` bakes probes for, and with it `acacia-asset`,
  `acacia-engine-identity` and `acacia-loader` to pack the game that
  `benches/support/` boots.
- The `game-frame` and `acacia-compute` features turn on `acacia-runtime`,
  without its defaults; `game-frame` alone turns on `acacia-profiler`.

## Testing

- `breadth.acacia-render-integration` (`crates/acacia-dev-catalog/src/rows/breadth/policy.tsv`)
  runs the CPU tests across `lib` (zero-test entry in `without_tests.rs`) and
  `tests/integration/main.rs` (`--all-features`), skipping the GPU-probing test
  entries owned by `gpu.render-integration`.
- `breadth.acacia-render-integration.metal` (`crates/acacia-dev-catalog/src/rows/breadth/policy.tsv`,
  `macos`, `metal-toolchain`) runs the ignored
  `shader_library::engine_metal_library_covers_the_validated_corpus` test under
  `--all-features -- --ignored --exact`.
- `gpu.render-integration` (`.config/just/verify/gpu-render.just`,
  `host=dev-only-host`, `probe=gpu-adapter-any`, `resource=gpu`, `packages=every`)
  runs `particle_dimensions::` and `shader_scenes::` with `--test-threads=1`.
- `formal.reachability.benchmark-workloads` (`.config/just/verify/formal.just`)
  type-checks the benchmarks and `examples/game_frame.rs` under
  `--all-features`.
- Individual feature slices run via
  `cargo test --locked -p acacia-render-integration --test integration --features ...`
  and compile cleanly under `--all-features`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
- Benchmark harnesses: `benches/render_pass_costs.rs` (`render-pass-costs` in
  `benchmarks.toml`), `benches/post_effects.rs` (`post-effects`),
  `benches/lighting_costs.rs` (`lighting-costs`), `benches/frame_cpu.rs`
  (`render3d-frame-cpu`), `benches/asset_loading.rs` (`asset-loading`),
  `benches/startup.rs` (`game-startup`), `benches/light2d_pass_costs.rs`
  (`light2d-pass-costs`) and `examples/game_frame.rs` (`game-frame`).
