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
- Measure whole frames of an offscreen player (`game_frame`), and the memory a
  player holds and its frames allocate (`game_memory`). A player that draws
  needs a baked shader library, and the `*-shader-aot` crates that bake one are
  out of `acacia-runtime`'s package reach.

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
- `examples/game_frame/player.rs` and `worlds.rs`: the player both game
  benchmarks run, assembled through `acacia_runtime::PlayerComposition`, and
  its worlds. `player.rs` includes `package_shaders.rs` by `#[path]` to bake
  the shader library of a `prepare` step.
- `examples/game_frame.rs`: the `game-frame` benchmark (`game-frame` feature).
- `examples/game_memory.rs`: the `game-memory` and `game-memory-drawn`
  benchmarks (`game-memory` feature), counted by the
  `ProcessCountingAllocator` of `acacia-benchmark-support`. Each case is a
  process of its own.

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `hdr_readback`,
  `lighting`, `uniform_sky`) remain owned by `acacia-shader-test-support` and
  are included via `#[path]` in `tests/integration/main.rs`.
- `game-memory` leaves out `acacia-runtime/parallel`: how many blocks the
  parallel schedule allocates depends on how its threads meet, so the counts
  would not repeat.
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
  `benches/render_pass_costs.rs` and the examples.
- The `game-player` feature, which `game-frame` and `game-memory` share, alone
  turns on `acacia-runtime`, without its defaults. `game-frame` adds
  `acacia-profiler`, `game-memory` the packages of its larger games.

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
  type-checks `benches/render_pass_costs.rs` and the examples under
  `--all-features`.
- Individual feature slices run via
  `cargo test --locked -p acacia-render-integration --test integration --features ...`
  and compile cleanly under `--all-features`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
- Benchmark harnesses: `benches/render_pass_costs.rs` (`render-pass-costs` in
  `benchmarks.toml`), `examples/game_frame.rs` (`game-frame`) and
  `examples/game_memory.rs` (`game-memory`, `game-memory-drawn`).
