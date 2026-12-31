# acacia-render-integration

Package: none. Zone: dev.

Hosts cross-package rendering, post-processing, UI overlay, particle dimension,
and shader scene integration suites, plus cross-package rendering and player
benchmarks.

## Responsibilities

- Isolate multi-package render feature combinations behind opt-in package
  features with `default = []`.
- Verify cross-package render pipeline authored-merge ordering, 2D/3D post
  chains, downlevel particle storage buffer limits, multi-camera shader
  scenes, package shader corpus coverage, Metal shader library generation,
  shader variant selection, and the shader corpus in Chrome.
- Measure GPU/CPU pass costs (`render_pass_costs`, `post_effects`,
  `lighting_costs`, `light2d_pass_costs`, `gpu_particle_costs`,
  `terrain_passes`, `water_passes`) and CPU draw/light prep (`frame_cpu`,
  `terrain_draw_prep`, `water_draw_prep`).
- Count packed-game asset loading (`asset_loading`) and startup (`startup`),
  and measure whole-frame timing (`game_frame`) and heap/per-frame allocations
  (`game_memory`) of offscreen/headless players using baked `*-shader-aot`
  shader libraries outside `acacia-runtime`'s package reach.

## Layout

- `src/lib.rs`: workspace crate root with `#![forbid(unsafe_code)]`.
- `tests/integration/main.rs`: integration harness wiring `authored_merge`,
  `package_shaders` (generated `ShaderRegistry`, `just packages sync --write`),
  `particle_dimensions`, `post2d_chain`, `post3d_chain`, `shader_library`
  (macOS `metal-toolchain`), `shader_scenes` (frame streaming, mixed camera
  jobs, UI interleaving, 2D camera jobs and output stage, 2D skeletal draws
  `skeleton2d`, 3D sky/subsurface, `compute_bridge`, idle dirty checks,
  material color parity `mixed_camera_jobs/material_colors.rs` under
  `acacia-tweening`, light cookies/IES (`mixed_camera_jobs/rendering_path/light_cookies.rs`),
  baked PBR and unlit graph scenes under `test-shader-graphs`, and render-pass
  scene checks), `shader_selection`, `shader_browser` (every variant a web game
  can use, compiled in the pinned Chrome), and external `acacia-shader-test-support`
  fixtures (`capture_outputs`, `compute_kernel`, `hdr_readback`, `lighting`,
  `uniform_sky`).
- `benches/frame_device.rs`: shared GPU device, frame readback, pass timing,
  and `prepare` harness for the render-integration GPU benchmarks.
- `benches/render_pass_costs.rs`, `benches/render_pass_scenes.rs`,
  `benches/render_pass_scenes/deform.rs`, `benches/render_pass_scenes/lights2d.rs`,
  `benches/light2d_pass_costs.rs`, and `benches/gpu_particle_costs.rs`: scene
  harness and pass benchmarks for `render-pass-costs`, `light2d-pass-costs`
  (comparing lit vs unlit pixels), `gpu-particle-costs` (simulation, CPU
  dispatch recording, draw and frame costs of 2D/3D GPU emitters), and
  `shader_scenes::render_pass_scenes`.
- `benches/post_effects.rs`, `benches/lighting_costs.rs`,
  `benches/frame_room.rs`, `benches/frame_cpu.rs`: `post-effects`,
  `lighting-costs` (point/spot lights, probe volumes, reflection probes, sky),
  shared room/picture check, and `render3d-frame-cpu`.
- `benches/terrain_passes.rs`, `benches/terrain_draw_prep.rs`,
  `benches/terrain_scene.rs`, `benches/water_passes.rs`,
  `benches/water_draw_prep.rs`, `benches/water_scene.rs`: `terrain-pass-costs`,
  `terrain-draw-prep` (`acacia-terrain3d`), `water-pass-costs`, and
  `water-draw-prep` (`acacia-water`), sharing `frame_device.rs` and
  `frame_room.rs`.
- `benches/asset_loading.rs`, `benches/startup.rs`, and `benches/support/`
  (`packed_game.rs`, `level.rs`, `counted.rs`): `asset-loading` and
  `game-startup` (`game-frame` feature), booting a packed game with single
  worker pools.
- `examples/game_frame/player.rs`, `examples/game_frame/worlds.rs`,
  `examples/game_frame.rs`, `examples/game_memory.rs`: shared
  `PlayerComposition` player (`player.rs` includes `package_shaders.rs` by
  `#[path]` for `prepare`), `game-frame` (`game-frame` feature), and
  `game-memory` / `game-memory-drawn` (`game-memory` feature, one process per
  case using `ProcessCountingAllocator`).

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `compute_kernel`,
  `hdr_readback`, `lighting`, `uniform_sky`) remain owned by
  `acacia-shader-test-support` and are included via `#[path]` in
  `tests/integration/main.rs`.
- `[lib]` sets `doctest = false` while keeping library unit tests active.
- `game-memory` leaves out `acacia-runtime/parallel`: parallel schedule
  allocations depend on thread interleaving and would not repeat.
- `tests/integration/shader_scenes/render_pass_scenes.rs`,
  `benches/render_pass_costs.rs`, `benches/light2d_pass_costs.rs`, and
  `benches/gpu_particle_costs.rs` share `benches/render_pass_scenes.rs`
  (including `particle_scene`).
- A benchmark of `frame_room` compares its picture with the un-effected frame
  before reporting a time so an empty pass cannot silently report zero cost.

## Dependencies

- Only `acacia-core` crates and unowned workspace or external utilities are
  unconditional dependencies; engine-package domain and `*-shader-aot` crates
  are optional dependencies behind package-named features matching
  `packages.toml`.
- `[dev-dependencies]` supplies `acacia-benchmark-support` and `criterion` for
  the benchmarks and examples, `acacia-node` for `lighting_costs` probe bakes,
  `acacia-asset`, `acacia-engine-identity`, `acacia-loader` for packing the
  `benches/support/` game, and `acacia-browser-test-support` and
  `acacia-web-bundle-server` for `shader_browser`.
- The `acacia-tweening` feature alone turns on `acacia-tween` and the script
  crates: `acacia-rendering3d-ffi`, `acacia-script-host` and
  `acacia-scripting-core`.
- `game-player` (shared by `game-frame` and `game-memory`) and `acacia-compute`
  enable `acacia-runtime` without defaults; `game-frame` adds `acacia-profiler`,
  `game-memory` adds the larger-game runtime packages.

## Testing

- `breadth.acacia-render-integration` (`crates/acacia-dev-catalog/src/rows/breadth/policy.tsv`)
  runs CPU tests across `lib` (zero-test entry in `without_tests.rs`) and
  `tests/integration/main.rs` (`--all-features`), skipping GPU tests owned by
  `gpu.render-integration`.
- `breadth.acacia-render-integration.metal` (`macos`, `metal-toolchain`) runs
  `shader_library::engine_metal_library_covers_the_validated_corpus` under
  `--all-features -- --ignored --exact`.
- `gpu.render-integration` (`.config/just/verify/gpu-render.just`,
  `host=dev-only-host`, `probe=gpu-adapter-any`, `resource=gpu`, `packages=every`)
  runs `particle_dimensions::` and `shader_scenes::` with `--test-threads=1`.
- `web.shader-corpus` (`.config/just/verify/web.just`, `host=web`) runs
  `shader_browser::` with the feature of every package that has shaders.
- `formal.reachability.benchmark-workloads` (`.config/just/verify/formal.just`)
  type-checks the benchmarks and examples under `--all-features`.
- Individual feature slices run via
  `cargo test --locked -p acacia-render-integration --test integration --features ...`
  and compile cleanly under `--all-features`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
- Benchmarks: `benches/render_pass_costs.rs` (`render-pass-costs`),
  `benches/post_effects.rs` (`post-effects`), `benches/lighting_costs.rs`
  (`lighting-costs`), `benches/frame_cpu.rs` (`render3d-frame-cpu`),
  `benches/asset_loading.rs` (`asset-loading`), `benches/startup.rs`
  (`game-startup`), `benches/light2d_pass_costs.rs` (`light2d-pass-costs`),
  `benches/gpu_particle_costs.rs` (`gpu-particle-costs`),
  `benches/terrain_passes.rs` (`terrain-pass-costs`),
  `benches/terrain_draw_prep.rs` (`terrain-draw-prep`),
  `benches/water_passes.rs` (`water-pass-costs`),
  `benches/water_draw_prep.rs` (`water-draw-prep`),
  `examples/game_frame.rs` (`game-frame`), and `examples/game_memory.rs`
  (`game-memory`, `game-memory-drawn`).
