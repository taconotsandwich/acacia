# acacia-lightbake

The offline lighting baker: a portable CPU path tracer that projects the
indirect light reaching probe positions onto L1 spherical harmonics, and,
with `scene`, the bake of a saved scene's probe volumes and lightmaps.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Owns the bake scene (`BakeScene`: triangles with Lambertian materials,
  analytic lights, a uniform environment), the BVH, the integrator and the
  L1 projection (`ShL1`).
- Owns the saved-scene bake behind `scene`: load the scene with its node
  instances, gather geometry, lights and probe volumes, place and bake
  probes and lightmap texels, and write the results as `.acaciadata`
  sources beside the scene.
- Owns cooperative cancellation and progress (`BakeControl`) shared by the
  CLI and the editor's bake worker.
- Does no GPU work and renders nothing. The baked asset types and their
  layouts belong to `acacia-light3d`; the renderer reads them from there.
  `#![forbid(unsafe_code)]`.

## Layout

| Module | Responsibility |
|---|---|
| `scene`, `light` | `BakeScene`, `BakeMaterial`, `MaterialId`, `BakeSceneError`; `BakeLight` with the renderer's units and falloff |
| `backend`, `bvh` | `TraceBackend` (batched closest-hit and occlusion), `TraceRay` (wrapping `acacia_core::Ray` and `t_max`), `Hit`; `CpuBackend` over a binned-SAH BVH stored flat in depth-first order |
| `integrator`, `sampling`, `rng`, `sh` | `bake_probes` and `BakeSettings`: wavefront path tracing in tasks of probes; disc, cone and hemisphere sampling; PCG32 streams; `ShL1` |
| `control` | `BakeControl` (its own, or cancelled by a flag its caller owns), `BakeProgress`, `BakeCancelled` |
| `scene_bake` | `bake_scene_lighting`, `SceneBake`, `SceneBakeError`, `parse_lighting_bake_profile`, `probe_sample` (`scene`) |
| `scene_bake::load`, `scene_bake::gather` | Load the scene into a bake world and hydrate its meshes and materials; turn active renderers, lights and probe volumes into the bake scene |
| `scene_bake::placement`, `scene_bake::sky_visibility` | Probe validity, moving probes out of geometry and dilating invalid ones; the geometry-only sky visibility term |
| `scene_bake::lightmaps`, `scene_bake::lightmap_raster`, `scene_bake::lightmap_denoise` | Lightmap targets: texel density (`lightmap_density`), UV rasterization to surface texels, the bake per texel, the normal- and light-guided denoise |

## Key types

- `BakeScene`: everything a bake sees; meshes enter through `add_mesh`
  and materials through `add_material`, which reject invalid input.
- `TraceBackend`: the seam between the integrator and ray tracing. It
  takes whole batches of rays so a GPU or hardware backend could trace a
  batch in one dispatch; `CpuBackend` is the one implementation.
- `SceneBake`: the finished `BakedProbeVolume` and `BakedLightmap` results
  and the warnings for skipped content or a scene with nothing to bake;
  `SceneBake::write` publishes the results at `SceneBake::paths`.

## Flow

1. `bake_scene_lighting` checks the `LightingBakeProfile`, then
   `load_scene` parses the node file, expands instances against the
   project's import store, loads it into a world with `LightPlugin3D` and
   the mesh components, and hydrates meshes and materials through
   `acacia-world-hydrate` (textures stay unloaded). An instance, mesh or
   material whose imported output does not decode fails the load with
   `SceneBakeError::Undecodable`, naming the object to import again.
2. `gather_scene` turns active mesh renderers and lights into a
   `BakeScene`; `gather_volumes` collects the active probe volumes.
3. `bake_volumes` places each volume's grid (`place_probes`), bakes every
   probe in one `bake_probes` pass, bakes sky visibility, dilates invalid
   probes and builds `ProbeVolumeData`.
4. `lightmaps::bake` rasterizes each renderer whose `GlobalIllumination`
   is `Lightmap` into surface texels, bakes them, optionally denoises and
   builds `LightmapData`.
5. Each result's path is `baked_path` of the scene and node; the caller
   writes them with `SceneBake::write`.

## Invariants and decisions

1. A bake is deterministic for a fixed seed: every path draws from its
   own PCG32 stream keyed by seed, probe and sample, and every probe is
   projected alone, so thread count and task order change no bit.
2. `Mixed` lights (`BakeScene::lights`) contribute bounce light only, so
   the renderer's direct lighting is never counted twice. `Baked` lights
   (`BakeScene::baked_lights`) contribute both direct and bounce light
   into probes and lightmaps, matching the renderer skipping them;
   `Realtime` lights are omitted by `gather_lights`. Emissive surfaces
   are seen directly.
3. The sky is not baked into irradiance: the bake scene's environment is
   zero, and a separate geometry-only pass stores sky visibility, so the
   renderer lights with the live sky.
4. Lights use the renderer's units and falloff
   (`shaders/pbr/shading/punctual.wgsl`) and `acacia_light3d::engine::linear_light_color`
   (sRGB color with optional black-body color temperature), so baked bounce
   light agrees with the direct light the renderer shades.
5. Single-sided back faces are black. A probe that sees too many moves out
   through the nearest back face within half a grid step, or takes the
   light of its neighbours (`MIN_VALIDITY`); two-sided surfaces never
   count against a probe. `gather_scene` honors `ShadowCastingMode`: `Off`
   is omitted from occluder geometry while still eligible for lightmaps,
   `ShadowsOnly` occludes without emitting, bouncing or receiving a
   lightmap, and `On`/`ShadowsOnly` single-sided materials cull back-face
   shadow hits while `TwoSided` and double-sided materials occlude from
   both sides.
6. Materials bake as Lambertian base colour (the linear light of its
   sRGB, darkened by metalness) and emission only; a renderer whose
   mesh is not imported stops the bake (`MissingMesh`).
7. Cancellation is cooperative: `BakeControl::checkpoint` runs between
   batches and phases, and a cancelled bake returns no partial result.

## Dependencies

- `acacia-core`, `glam` and `thiserror`. `scene` adds `acacia-light3d`
  (`authoring`), `acacia-render3d` (`authoring`), `acacia-material`,
  `acacia-mesh`, `acacia-world-hydrate`, `acacia-loader`, `acacia-asset`,
  `acacia-node`, `acacia-spline`, `acacia-app`, `acacia-ecs`, `toml` and `uuid`.
- Dependents: `acacia-cli` (`lighting`) and `acacia-rendering3d-editor`,
  both with `scene`.

## Features

- `scene`: compiles `scene_bake` and its public items; without it the
  crate is the scene-agnostic tracer alone. The scene loader requests
  the node reference codec to read packed instances. Turned on by `acacia-cli` and
  `acacia-rendering3d-editor`.

## Testing

- `src/tests/` mirrors the modules: BVH against brute force, integrator
  closed-form cases and determinism across thread counts, cancellation
  and progress, light units, SH; `src/tests/scene_bake/` (`scene`) bakes
  saved scenes, probe placement, lightmaps and the denoise in temporary
  projects.
- Steps: `breadth.acacia-lightbake` (default features),
  `fast.lightbake-tests` (`scene`), and `fast.cli-bake-lighting`, whose
  `bake_lighting` tests in `acacia-cli` bake a scene through this crate.

## Entry points

- `bake_probes` with a `TraceBackend`, for a caller that builds its own
  `BakeScene`.
- `bake_scene_lighting`, `parse_lighting_bake_profile` and
  `lightmap_density` (`scene`): called by `cmd_bake_lighting` in
  `acacia-cli` and by the lighting bake worker, inspector status and
  lighting guides of `acacia-rendering3d-editor`.
