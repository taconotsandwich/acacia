# acacia-environment

The world around a 3D scene: the planet's atmosphere and the sky it draws,
volumetric clouds and their shadows, homogeneous fog, the authored cubemap
sky, and the capture of the drawn sky that lights the scene.

Package: `acacia-environment3d`. Zone: runtime.

## Responsibilities

- Holds a CPU model of the atmosphere as a participating medium:
  `AtmosphereMedium`, `MediumSample`, `rayleigh_phase`, `mie_phase` and
  transmittance by `r` and `mu`. It has no GPU or ECS dependency, so tests
  and tools can evaluate the medium, and the GPU tests compare against it.
- Declares the authored components `Atmosphere`, `VolumetricClouds`,
  `VolumetricFog` and `SkyCubemap`, their node descriptors, and the zone
  overrides `AtmosphereOverride` and `VolumetricCloudsOverride`.
- With `runtime-render`, hands them to the 3D renderer: the atmosphere's
  lookup tables and aerial perspective, the cloud march and its history,
  cloud shadows, the fog medium, the cubemap sky and the capture.
- Holds no scripting API; `acacia-environment-ffi` exports it to C#.

## Layout

| Module | Responsibility |
|---|---|
| `atmosphere` | The CPU model: medium, phase functions, transmittance; kilometres, `r` and `mu` |
| `atmosphere_component` | `Atmosphere`, `InvalidAtmosphere`; `medium` takes the profile shapes it leaves out from `AtmosphereMedium::EARTH` |
| `atmosphere_zone`, `cloud_zone` | `AtmosphereOverride`, `VolumetricCloudsOverride` and their resolution for a view or at a point |
| `zone_overrides` | the crate-private `ZoneOverrides::register`, run by `EnvironmentPlugin`: both schemas under the `acacia-environment` owner, once per world; each evaluation binds at the registry's current epoch |
| `clouds`, `fog`, `sky_cubemap` | `VolumetricClouds`, `VolumetricFog`, `SkyCubemap` (private fields with accessors) and invalid-value errors |
| `engine` | Validation and cubemap face helpers for `acacia-environment-ffi` and engine consumers |
| `node_descriptor` | `register_atmosphere_descriptor`, `register_clouds_descriptor`, `register_fog_descriptor`, `register_sky_cubemap_descriptor` |
| `plugin` | `EnvironmentPlugin` |
| `atmosphere_luts` | `AtmosphereLuts`: transmittance and multi-scattering tables, the per-view sky-view table, aerial perspective, `prepare_atmosphere_lighting` |
| `cloud_noise`, `cloud_noise_upload` | The base (`BASE_SIZE`) and detail (`DETAIL_SIZE`) noise volumes, built on the CPU and uploaded once per device by `CloudNoiseState` |
| `cloud_render` | `CloudRender`: the per-view cloud field, march, temporal resolve, history and weather map |
| `cloud_shadows` | `CloudShadows`: one world-space transmission volume per frame, projected per view |
| `environment_capture` | `EnvironmentCapture`: the drawn sky into a cube, prefiltered and projected to spherical harmonics |
| `fog_render`, `sky_cubemap_render` | `prepare_fog` into `VolumetricMedium`; `author_sky_cubemap` into `AuthoredSkyCubemap` |
| `shader_registry` | `variant_sets`: the sky, atmosphere and cloud WGSL modules with their includes |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Atmosphere`: one per scene; the sky, aerial perspective and sunlight
  that reaches the ground follow from it. With an atmosphere a
  directional light's intensity is the illuminance above it. Heights are
  kilometres and coefficients per kilometre, except `sea_level` in scene
  metres.
- `VolumetricClouds`: one cloud layer in metres, modulated by an optional
  weather texture (coverage in red, type in green).
- `VolumetricFog`: a homogeneous medium, Henyey-Greenstein anisotropy.
- `SkyCubemap`: six face texture assets and the luminance they stand for;
  a sky with any face unset draws nothing.
- `EnvironmentPlugin`: the components, zone schemas, descriptors (when
  the app has a `NodeComponentRegistry`) and the render systems below.

## Flow

With `runtime-render`, in `PreRender`:

1. `author_sky_cubemap` writes `AuthoredSkyCubemap`, `prepare_fog` writes
   `VolumetricMedium`, `prepare_cloud_noise` uploads the noise volumes.
2. `prepare_atmosphere_luts` (set `PrepareAtmosphereLuts`, after
   `PrepareZones`) selects the scene atmosphere, resolves its zones at
   the world origin for the capture, and builds the tables in the frame
   graph of each pipeline that draws a sky.
3. `prepare_environment_capture` (set `PrepareEnvironmentCapture`) points
   the capture at the drawn sky: the atmosphere unless a cubemap sky is
   authored, else the enabled skybox. Once a capture has run it inserts
   `IblPrefilteredEnv` and `EnvironmentLighting`.
4. `prepare_sun` (set `PrepareCloudSun`, between `PrepareZones` and
   `PrepareLights`) publishes `CloudShadowSun` when the selected layer
   casts shadows.
5. Per render output through `RenderOutputPreparers`:
   `prepare_atmosphere_lighting` and the cloud shadows' `prepare_view` for
   every output; `prepare_sky_view` and the cloud view's `prepare` only
   for outputs that draw `acacia::sky`.

## Invariants and decisions

1. Each component deserializes through a validating fields type and has
   `validate`, so a scene cannot load a value the renderer rejects.
2. One of each per scene: the renderer takes the enabled, valid component
   on the lowest entity, so the choice holds from frame to frame.
3. Zones resolve per view from `CurrentRenderZones`, and at the world
   origin for the capture. An evaluation error logs a warning and falls
   back to the base. An atmosphere override that resolves invalid falls
   back to the base; one that resolves `enabled` false removes the
   atmosphere there. A cloud coverage outside 0 to 1 is ignored.
4. `prepare_atmosphere_lighting` computes the sun's
   `AtmosphereTransmittance` with the CPU model, so lights need no GPU
   readback and keep their authored units. The sky decodes a light's sRGB
   color and color temperature via `acacia_light3d::engine::linear_light_color`.
5. The tables rebuild only when the medium changes, by a generation
   counter. Every GPU cache resets when the device changes.
6. Clouds draw only for an output whose `EnvironmentEffects` include
   `CLOUDS` and whose camera has a `WorldTransform3D`. Cloud shadows
   come from one bounded world-space volume per frame, shared by every
   view; base coverage does not gate them, since a view's zone can
   resolve it differently.
7. `build.rs` mirrors minified copies of the workspace shaders into
   `OUT_DIR` with `acacia-wgsl-minify`, keeping line counts so
   `acacia-shader` source spans stay valid.

## Dependencies

- Always `glam`. `runtime`: `acacia-ecs`, `acacia-app`, `acacia-core`,
  `acacia-derive`, `acacia-api-desc`, `acacia-node`, `acacia-zone`,
  `serde`, `thiserror`. `runtime-render`: `acacia-render`, `acacia-render3d`,
  `acacia-light3d`, `acacia-material`, `acacia-gpu`, `acacia-rhi`,
  `acacia-shader`, `acacia-image`, `acacia-loader`, `bytemuck`,
  `tracing`. Build: `acacia-wgsl-minify`.
- Dependents: `acacia` (its script module re-exported as `environments`), `acacia-runtime`,
  `acacia-editor-manifest`, `acacia-build`, `acacia-environment-ffi`,
  `acacia-environment-editor`, `acacia-environment-shader-aot`,
  `acacia-rendering-editor`.

## Features

- `runtime`: the components, descriptors, zones and plugin; used by
  `acacia-build` and `acacia-environment-ffi`.
- `runtime-render`: the render systems; turned on by the
  `acacia-environment3d` feature of `acacia` and `acacia-runtime`.
- `authoring`: forwards to `acacia-api-desc`, `acacia-node` and
  `acacia-zone`; turned on by `acacia-editor-manifest`.
- `shader-authoring`: exposes `shader_registry`, for
  `acacia-environment-shader-aot`.

## Testing

- `src/tests/`: the CPU model (`atmosphere`), the components, zones,
  lighting, cloud history, noise and shadows, fog, sky cubemap, node
  descriptors and the plugin.
- `src/tests/gpu/` is `gpu_tests`: the tables, sky view, aerial
  perspective, capture with clouds and spherical harmonics, cloud depth
  and temporal convergence, checked against the CPU model; a sun's light
  on the ground, against the sky's.
- `tests/integration/` (needs `runtime`) validates loaded cloud and fog.
- Steps: `breadth.acacia-environment`, `gpu.environment-luts`,
  `gpu.environment-cloud-noise`. Lighting under the atmosphere runs in
  `acacia-environment-shader-aot` (`gpu.lighting-direct`,
  `gpu.lighting-indirect`).

## Entry points

- `EnvironmentPlugin` (`acacia-runtime`, `acacia-editor-manifest`, `acacia-environment-editor`); `acacia-build` registers descriptors and zone schemas.
- `shader_registry::variant_sets` (`acacia-environment-shader-aot`).
- `script`: opt-in script surface re-exporting atmosphere, cloud, fog, sky and zone override types.
