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
- Measure whole frames of an offscreen player (`game_frame`). A player needs a
  baked shader library, and the `*-shader-aot` crates that bake one are out of
  `acacia-runtime`'s package reach.
- Measure what a 3D terrain costs the GPU (`terrain_passes`) and the CPU that
  draws it (`terrain_draw_prep`).
- Measure what water costs the GPU (`water_passes`) and the CPU that draws it
  (`water_draw_prep`).

## Layout

- `src/lib.rs`: workspace crate root with `#![forbid(unsafe_code)]`.
- `tests/integration/main.rs`: integration harness wiring the modules
  (`authored_merge`, `package_shaders`, `particle_dimensions`, `post2d_chain`,
  `post3d_chain`, `shader_library`, `shader_scenes`, `shader_selection`) and
  referencing external fixture modules from `acacia-shader-test-support`
  (`capture_outputs`, `hdr_readback`, `lighting`, `uniform_sky`).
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
  UI interleaving, 2D camera jobs/frame, 3D sky/subsurface bindings, and
  render-pass scene validation suites, among them which components an idle
  frame of a still scene marks changed.
- `tests/integration/shader_selection.rs`: validates WGSL shader selection.
- `benches/render_pass_costs.rs`, `benches/render_pass_scenes.rs`, and
  `benches/render_pass_scenes/deform.rs`: `render-pass-costs` Criterion
  benchmark suite (`gpu-timings`, `acacia-rendering2d`, `acacia-rendering3d`,
  `acacia-particles3d`, `acacia-tilemap`, `acacia-animation3d`, `acacia-cloth`)
  plus shared scene harness reused by `shader_scenes::render_pass_scenes`.
- `examples/game_frame.rs`, `examples/game_frame/worlds.rs`: `game-frame`
  benchmark (`game-frame` feature) and the worlds it draws through
  `acacia_runtime::PlayerComposition`. It includes `package_shaders.rs` by
  `#[path]` to bake its shader library in its `prepare` step.
- `benches/terrain_passes.rs`, `benches/terrain_draw_prep.rs`:
  `terrain-pass-costs` and `terrain-draw-prep` (`acacia-terrain3d`), over the
  hills of `benches/terrain_scene.rs`. They take their device and `prepare`
  step from `benches/frame_device.rs`, and from `benches/frame_room.rs` the
  timing of frames and the check that a picture shows what a case times.
- `benches/water_passes.rs`, `benches/water_draw_prep.rs`: `water-pass-costs`
  and `water-draw-prep` (`acacia-water`), over the sea of
  `benches/water_scene.rs`, with the same helpers. `benches/water_cascades.rs`
  times the wave cascades, which are no pass of the frame.

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `hdr_readback`,
  `lighting`, `uniform_sky`) remain owned by `acacia-shader-test-support` and
  are included via `#[path]` in `tests/integration/main.rs`.
- `[lib]` sets `doctest = false` while keeping library unit tests active.
- `tests/integration/shader_scenes/render_pass_scenes.rs` and
  `benches/render_pass_costs.rs` share the single scene harness at
  `benches/render_pass_scenes.rs` (including `particle_scene`).

## Dependencies

- Only `acacia-core` crates and unowned workspace or external utilities are
  unconditional dependencies.
- All engine-package domain and `*-shader-aot` crates are optional
  dependencies gated behind package-named features matching `packages.toml`.
- `[dev-dependencies]` supplies `acacia-benchmark-support` and `criterion` for
  `benches/render_pass_costs.rs` and `examples/game_frame.rs`.
- The `game-frame` feature alone turns on `acacia-runtime`, without its
  defaults, and `acacia-profiler`.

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
  type-checks `benches/render_pass_costs.rs` and `examples/game_frame.rs` under
  `--all-features`.
- Individual feature slices run via
  `cargo test --locked -p acacia-render-integration --test integration --features ...`
  and compile cleanly under `--all-features`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
- Terrain benchmarks: `benches/terrain_passes.rs` (`terrain-pass-costs`) and
  `benches/terrain_draw_prep.rs` (`terrain-draw-prep`).
- Water benchmarks: `benches/water_passes.rs` (`water-pass-costs`) and
  `benches/water_draw_prep.rs` (`water-draw-prep`).
- Benchmark harnesses: `benches/render_pass_costs.rs` (`render-pass-costs` in
  `benchmarks.toml`) and `examples/game_frame.rs` (`game-frame`).
