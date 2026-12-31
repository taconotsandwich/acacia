# acacia-light3d

The 3D lighting domain: the light, reflection probe and probe volume
components, the shadow data they drive, the baked lighting assets, and the
lookup textures and environment filter that image-based lighting samples.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns the 3D light components (`DirectionalLight3D`, `PointLight3D`,
  `SpotLight3D`, `RectLight`, `DiscLight`), `ReflectionProbe` and
  `ProbeVolume`, with their node descriptors and photometric units.
- Owns the shadow data model: `ShadowConfig`, the per-frame `ShadowState`,
  the `ShadowBuffer` uniform layout, slot budgets and the cascade, spot and
  point-face projections. The shadow pass itself and the light upload live
  in `acacia-material`.
- Owns the baked lighting assets (`LightmapData`, `ProbeVolumeData`,
  `ReflectionProbeData`), their loaders, the `LightingBakeProfile` data
  type, and their GPU packing (`ProbeVolumeAtlas`, `LightmapAtlasLayout`).
- Owns the BRDF and LTC lookup (`LightingLookup`) and the specular
  environment filter (`IblFilter`, `IblPrefilteredEnv`).
- Draws nothing and runs no systems: the renderer (`acacia-render3d`,
  `acacia-material`, `acacia-post`, `acacia-environment`) reads these
  types. `#![forbid(unsafe_code)]`.

## Layout

| Module | Responsibility |
|---|---|
| `components`, `area`, `units`, `serde_texture_ref` | Directional, point, spot, rect and disc lights (private fields with accessors, color temperature, optional `ShadowBias`, radian `angular_diameter`, `layer_mask`, read-only `bake_mode: LightBakeMode`, `cookie` and `cookie_size`/`ies_profile` texture refs, plus volumetric intensity on directional, point and spot lights); `AtmosphereLight` roles; `AREA_LIGHT_CUTOFF_LUX` ranges; `luminous_intensity` and `luminous_power` |
| `engine`, `error`, `ies_encoding` | Decode, capture request, `shadow_depth_bias_state`, black-body `color_temperature_to_linear_rgb` / `linear_light_color`, shared 16-bit RGBA8 IES table codec (`encode_ies_rgba8`, `decode_ies_rgba8`, `IesTable`), and the `check_set_*` / `apply_set_*` pair of each field a light, reflection probe or probe volume can refuse; `Light3DError`, one variant per rule |
| `node_descriptors` | `acacia.render3d.*` descriptors for the five light kinds |
| `shadow` | `ShadowConfig`, `ShadowBias`, `ShadowFilter`, `ShadowAtlas`, `ShadowState`, `LightShadowSlots`, `ShadowBuffer`, slot budgets, cascade splits and light projections |
| `shadows` | `Shadows` (`ShadowsError`), the runtime shadow quality, atlas size, cascade count and filter a game sets over its renderer's; `acacia-material` lays them over the renderer's shadow settings |
| `reflection`, `reflection_data` | `ReflectionProbe` (and `request_capture` with `native-scripts`) and its descriptor, `ReflectionProbeRequests`; the baked cube asset and loader |
| `probe_volume`, `probe_volume_data`, `probe_atlas` | `ProbeVolume` and its descriptor; baked L1 probes (`ProbeVolumeSample`); packing up to `MAX_PROBE_VOLUMES` into one storage buffer (`ProbeVolumeAtlasGpu`) |
| `lightmap_data`, `lightmap_atlas` | Four-layer L1 lightmaps and their loader; `LightmapAtlasLayout` packs and uploads them, `GpuLightmap` rows ride in the probe atlas |
| `bake_profile`, `data_source` | `LightingBakeProfile`; the TOML source form of the baked assets (`authoring`) |
| `lighting_lookup` | `LightingLookup`: split-sum BRDF in layer zero, the generated LTC tables (`src/lighting_lookup/ltc/`) in layers one and two |
| `ibl_filter`, `ibl_prefilter`, `environment_lighting` | The prefilter compute pass and its mip chain; `EnvironmentLighting` (sky cube plus L2 harmonics), `AtmosphereTransmittance` |
| `cloud_shadow`, `scene_light_buffer` | Frame resources shared with other crates: `CloudShadowSun`, `GpuCloudShadow`, `CloudShadowView`, `SceneLightBuffer` |
| `shader_registry` | `VARIANT_SETS` for the BRDF and prefilter kernels (`shader-authoring`) |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `LightPlugin3D`: registers the seven components, the three baked-data
  loaders and, when a `NodeComponentRegistry` exists, every descriptor.
- `ShadowState`: the frame's cascades, local shadow slots, per-light
  `ShadowBias` overrides (`directional_bias` and `LocalShadowData::bias`)
  and the `LightShadowSlots` each casting light owns; `slots_of` is how the
  light upload finds a light's slots.
- `ProbeVolumeAtlas`: every resident volume's probes in one compact
  block-major payload behind a `GpuProbeVolumeTable`, with the lightmap
  placement rows appended by `with_lightmaps`.
- `LightingLookup` and `IblFilter`: GPU resources built once per device
  from the baked `ShaderLibrary`.

## Invariants and decisions

1. GPU structs match their WGSL twins byte for byte: `ShadowBuffer` and
   `ShadowUniforms` in `shaders/light/shadow_types.wgsl` (its size is a
   compile-time assert),
   `GpuProbeVolume` and `shaders/pbr/shading/probes.wgsl`, `GpuCloudShadow`
   and `shaders/light/cloud_shadow_types.wgsl`. A change is made on both.
2. Shadow slots share `MAX_LOCAL_SHADOW_SLOTS` (64): point and area lights
   (`PointLight3D`, `RectLight`, `DiscLight`) share `MAX_POINT_SHADOWS` (8)
   cubes in `shadow_point_cubes` (6 face slots per point light, 4..=6 active
   forward-hemisphere face slots per area light, cube index in
   `local_uv_rects[slot].x`), leaving `MAX_SPOT_SHADOWS` (16) layers in
   `shadow_spot_array` in whole `SPOT_MULTIVIEW_VIEWS` windows. Lights past
   their pool limit stay lit unshadowed. Const asserts hold the arithmetic.
3. Cascades cover each frustum slice's bounding sphere and snap to whole
   texels (`compute_cascade_view_proj`). `ShadowBias::depth` is in metres for
   all light types (`cascade_biased_depth` and `local_project_biased_depth`
   in `shaders/light/shadow_types.wgsl`). Cube faces follow the WebGPU cube
   convention so hardware cube sampling reads the face written.
4. Descriptor keys stay `acacia.render3d.*`: they are authored node-file
   data, so the crate a component lives in never renames them.
5. Baked assets are strict: unknown fields are refused, sizes are checked
   on construction and decode, and each asset's path derives from scene
   and node (`baked_path`). Writing their source form is authoring only.
6. The LTC tables are generated Rust constants
   (`just generate ltc-table`, from `acacia-ltc-table`); padding outside
   the original 64-square blocks is zero and never sampled.
7. `LightingLookup` and `IblFilter` build their pipelines from the
   packages of the baked `ShaderLibrary`; WGSL sources compile in only
   with `shader-authoring`, from the copies `build.rs` minifies out of
   `shaders/`.
8. A field's rule has one copy, its `check_set_*` in `engine`, whose value
   `apply_set_*` writes. The `set_*` and `with_*` of the component run the
   pair and return `Light3DError`; the C ABI, the editor's handles and Rust
   scripts write through them. A refused write changes nothing. A component
   read from a file meets no rule. Nothing in `engine` adds a component;
   adding one is authoring.
9. Light colors are encoded in sRGB: `color()` and `set_color` move the
   channels of a `Color` as they are and leave its alpha out. Whatever
   turns a light into light decodes them through `engine::linear_light_color`
   (`Color::to_linear`, multiplied by `color_temperature_to_linear_rgb` when
   `use_color_temperature` is set): the light table, the sky and the lighting
   bake.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`,
  `acacia-binary`, `acacia-node`, `acacia-api-desc`; `acacia-gpu`,
  `acacia-rhi` and `acacia-shader` for the lookup and filter;
  `acacia-wgsl-minify` to build.
- Dependents: `acacia-render3d` (installs `LightPlugin3D`),
  `acacia-material`, `acacia-post` (`post3d`), `acacia-environment`,
  `acacia-lightbake`, `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`,
  `acacia-rendering3d-import`, `acacia-rendering3d-shader-aot`,
  `acacia-build`, `acacia-cli`, `acacia`, `acacia-water`,
  `acacia-terrain`, `acacia-model-import` (`lights`), `acacia-runtime`
  (`acacia-rendering3d`, for the `Shadows` script resource).

## Features

- `authoring`: the TOML source form and binary encoding of the baked
  assets (`to_source`, `from_source`, `encode`) and dimensioned descriptor
  display names. Turned on by the build, CLI, bake, editor and import
  crates and by `acacia-render3d/authoring`.
- `shader-authoring`: compiles `shader_registry`; turned on by the
  `-shader-aot` crates that bake its kernels.
- `native-scripts`: adds `acacia-script-host` for
  `ReflectionProbe::request_capture` and its `CallAccess`; turned on by
  `acacia/script` and the crate's self dev-dependency.

## Testing

- `src/tests/` mirrors the modules: unit conversions, area light ranges,
  the rule of each checked setter, shadow projections against a reference
  cube-UV mapping, atlas packing, baked asset round trips and plugin
  registration. None needs a device.
- `tests/integration` (requires `shader-authoring`) composes and
  validates every declared variant with `validate_variant_set`.
- Steps: `breadth.acacia-light3d`, `breadth.acacia-light3d.shader`.

## Entry points

- `LightPlugin3D`, added by `RenderPlugin3D` in `acacia-render3d` and by
  the scene loader of `acacia-lightbake`.
- `register_directional_light_descriptor`,
  `register_point_light_descriptor`, `register_spot_light_descriptor`,
  `register_probe_volume_descriptor`.
- `shader_registry::VARIANT_SETS`, collected by
  `acacia-rendering3d-shader-aot`.
- `script`: opt-in script surface re-exporting 3D light, probe and shadow types.
