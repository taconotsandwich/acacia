//! The lighting group: group 1 of every lit pass, deferred and forward.
//!
//! Every binding is fragment-only:
//! - 0: the lights (`LightBuffer3D`, the public lighting ABI)
//! - 1-3: the light clusters (params, clusters, light indices); placeholders
//!   while the frame has none
//! - 4-9, [`LightingVariant::Shadowed`] only: the shadow uniforms, the atlas,
//!   the cascade array, the point-light cube array, the spot array and the
//!   comparison sampler
//! - 10-12, every PBR variant: environment parameters, prefiltered cube,
//!   and its sampler
//! - 15: the sky irradiance in folded L2 spherical harmonics
//! - 17, every PBR variant: the screen-space ambient occlusion, which
//!   darkens the ambient light
//! - 18-19, every PBR variant: the shared BRDF/LTC lookup (three layers)
//!   and its sampler
//! - 20: the current view's atmosphere-light transmittance
//! - 21, shadowed PBR: nearest depth sampler for PCSS blocker search
//! - 22, every PBR variant: per-light contact-shadow mask
//! - 23, every PBR variant: the shared diffusion-profile table
//!
//! What the frame lacks is bound to placeholders the shaders never sample
//! or that change nothing: zeroed shadow uniforms see every light
//! unshadowed, a missing sky contributes zero irradiance, and
//! an occlusion of 1 leaves the indirect light whole.

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroup, BindGroupEntry, BindGroupLayoutEntry, BindingResource, Buffer, Sampler, Texture,
    TextureView, TextureViewDimension,
};
use acacia_gpu::{BindGroupLayoutHandle, BindGroupStore, GpuDevice, GpuError};
use acacia_light3d::shadow::ShadowBuffer;
use acacia_light3d::{AtmosphereTransmittance, LightingLookup, ENVIRONMENT_SH_COEFFICIENTS};
use acacia_shader::{ShaderError, ShaderLibrary};

mod inputs;

pub use inputs::LightingInputs;
mod placeholders;
use placeholders::{constant_texture, view};
mod parameters;
use parameters::LightingParameters;

/// Textures the shadow maps take: the atlas, cascades, point cubes and spots.
const SHADOW_TEXTURES: u32 = 4;
/// Prefiltered environment, ambient occlusion and contact mask.
const PBR_TEXTURES: u32 = 3;
/// The single BRDF/LTC lookup.
const LOOKUP_TEXTURES: u32 = 1;
/// The graph buffers that hold the light clusters, in binding order.
const CLUSTER_BUFFERS: [&str; 3] = [
    "light_cluster_params",
    "light_clusters",
    "light_cluster_indices",
];

/// The bindings a pipeline's lighting group declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingVariant {
    /// The lights and their clusters, for the Blinn-Phong, stylized and
    /// authored materials.
    Lights,
    /// The lights, clusters and environment, for PBR where shadow maps do
    /// not fit.
    Unshadowed,
    /// Everything, shadow maps included.
    Shadowed,
    /// Opaque lighting with a current, depth-matched SSR input.
    UnshadowedReflections,
    ShadowedReflections,
}

impl LightingVariant {
    /// The PBR variant for a pipeline that samples `other_textures` besides
    /// its lighting: shadowed when the device samples shadow maps and the
    /// shadow maps and ambient light fit in `texture_limit` with them.
    pub fn choose(shadow_maps_supported: bool, texture_limit: u32, other_textures: u32) -> Self {
        let shadowed = other_textures + SHADOW_TEXTURES + PBR_TEXTURES + LOOKUP_TEXTURES;
        if shadow_maps_supported && shadowed <= texture_limit {
            Self::Shadowed
        } else {
            Self::Unshadowed
        }
    }

    pub(crate) fn shadowed(self) -> bool {
        matches!(self, Self::Shadowed | Self::ShadowedReflections)
    }

    pub(crate) fn reflections(self) -> bool {
        matches!(
            self,
            Self::UnshadowedReflections | Self::ShadowedReflections
        )
    }

    fn lit_by_environment(self) -> bool {
        self != Self::Lights
    }
}

/// The layout of each lighting variant.
#[derive(Clone, Copy, Debug)]
pub struct LightingLayouts {
    pub lights: BindGroupLayoutHandle,
    pub unshadowed: BindGroupLayoutHandle,
    /// `None` when the device lacks cube arrays or comparison samplers.
    pub shadowed: Option<BindGroupLayoutHandle>,
    pub unshadowed_reflections: BindGroupLayoutHandle,
    pub shadowed_reflections: Option<BindGroupLayoutHandle>,
}

impl LightingLayouts {
    fn new(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> Self {
        let mut create = |label: &'static str, variant| {
            bind_groups.create_layout(
                gpu,
                &acacia_gpu::api::BindGroupLayoutDescriptor {
                    label: Some(label),
                    entries: &layout_entries(variant),
                },
            )
        };
        Self {
            lights: create("lighting_lights", LightingVariant::Lights),
            unshadowed: create("lighting_unshadowed", LightingVariant::Unshadowed),
            unshadowed_reflections: create(
                "lighting_unshadowed_reflections",
                LightingVariant::UnshadowedReflections,
            ),
            shadowed_reflections: gpu.supports_cube_array_shadows().then(|| {
                create(
                    "lighting_shadowed_reflections",
                    LightingVariant::ShadowedReflections,
                )
            }),
            shadowed: gpu
                .supports_cube_array_shadows()
                .then(|| create("lighting_shadowed", LightingVariant::Shadowed)),
        }
    }

    pub fn layout(&self, variant: LightingVariant) -> BindGroupLayoutHandle {
        match variant {
            LightingVariant::Lights => self.lights,
            LightingVariant::Unshadowed => self.unshadowed,
            LightingVariant::UnshadowedReflections => self.unshadowed_reflections,
            LightingVariant::ShadowedReflections => self
                .shadowed_reflections
                .expect("the shadowed lighting variant needs shadow map support"),
            LightingVariant::Shadowed => self
                .shadowed
                .expect("the shadowed lighting variant needs shadow map support"),
        }
    }

    /// The PBR variant for a pipeline on `gpu` that samples `other_textures`
    /// besides its lighting.
    pub fn variant(
        &self,
        gpu: &GpuDevice,
        other_textures: u32,
        opaque_reflections: bool,
    ) -> LightingVariant {
        LightingVariant::choose(
            self.shadowed.is_some(),
            gpu.limits().max_sampled_textures_per_shader_stage,
            other_textures,
            opaque_reflections,
        )
    }
}

fn layout_entries(variant: LightingVariant) -> Vec<BindGroupLayoutEntry> {
    use acacia_gpu::api::{BindingType, BufferBindingType, SamplerBindingType};
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let buffer = |ty| BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let texture = |sample_type, view_dimension| BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled: false,
    };
    let depth = |view_dimension| texture(acacia_gpu::api::TextureSampleType::Depth, view_dimension);
    let color = |filterable, view_dimension| {
        texture(
            acacia_gpu::api::TextureSampleType::Float { filterable },
            view_dimension,
        )
    };
    let filtering = BindingType::Sampler(SamplerBindingType::Filtering);
    let storage = buffer(BufferBindingType::Storage { read_only: true });

    let mut entries: Vec<_> = (0..4)
        .map(|binding| {
            entry(
                binding,
                if binding == 1 {
                    buffer(BufferBindingType::Uniform)
                } else {
                    storage
                },
            )
        })
        .collect();
    if variant.shadowed() {
        entries.extend([
            entry(4, buffer(BufferBindingType::Uniform)),
            entry(5, depth(TextureViewDimension::D2)),
            entry(6, depth(TextureViewDimension::D2Array)),
            entry(7, depth(TextureViewDimension::CubeArray)),
            entry(8, depth(TextureViewDimension::D2Array)),
            entry(9, BindingType::Sampler(SamplerBindingType::Comparison)),
        ]);
    }
    if variant.lit_by_environment() {
        entries.extend([
            entry(10, buffer(BufferBindingType::Uniform)),
            entry(11, color(true, TextureViewDimension::CubeArray)),
            entry(12, filtering),
            entry(16, buffer(BufferBindingType::Uniform)),
            // R32Float, which only some devices filter.
            entry(17, color(false, TextureViewDimension::D2)),
            entry(18, color(true, TextureViewDimension::D2Array)),
            entry(19, filtering),
            entry(23, buffer(BufferBindingType::Uniform)),
        ]);
    }
    if variant.reflections() {
        entries.push(entry(24, color(false, TextureViewDimension::D2)));
    }
    entries.push(entry(15, buffer(BufferBindingType::Uniform)));
    entries.push(entry(20, buffer(BufferBindingType::Uniform)));
    if variant.shadowed() {
        entries.push(entry(
            21,
            BindingType::Sampler(SamplerBindingType::NonFiltering),
        ));
    }
    if variant.lit_by_environment() {
        entries.push(entry(
            22,
            texture(
                acacia_gpu::api::TextureSampleType::Uint,
                TextureViewDimension::D2,
            ),
        ));
    }
    if variant.lit_by_environment() {
        entries.push(entry(25, storage));
    }
    entries
}

/// The shadow maps a frame rendered; each one missing is bound to a
/// placeholder. The uniforms are used only with the atlas.
#[derive(Clone, Copy, Default)]
pub struct ShadowMaps<'a> {
    pub uniforms: Option<&'a Buffer>,
    pub atlas: Option<&'a TextureView>,
    /// A `D2Array` view.
    pub cascades: Option<&'a TextureView>,
    /// A `CubeArray` view.
    pub point_cubes: Option<&'a TextureView>,
    /// A `D2Array` view.
    pub spots: Option<&'a TextureView>,
}

/// The scene's image-based lighting.
#[derive(Clone, Copy)]
pub struct Environment<'a> {
    /// A cube-array view; layer zero is the sky and later layers are local probes.
    pub prefiltered: Option<(&'a TextureView, &'a Sampler)>,
    pub irradiance: Option<&'a Buffer>,
    pub reflection_probes: Option<&'a Buffer>,
}

/// What a lighting group binds.
#[derive(Clone, Copy)]
pub struct LightingSources<'a> {
    pub lights: &'a Buffer,
    /// The cluster params, clusters and light indices.
    pub clusters: Option<[&'a Buffer; 3]>,
    pub shadows: ShadowMaps<'a>,
    pub environment: Option<Environment<'a>>,
    /// The screen-space ambient occlusion: an R32Float view where 1 is
    /// unoccluded, of any size, since it is sampled by screen position.
    pub occlusion: Option<&'a TextureView>,
    pub atmosphere_transmittance: AtmosphereTransmittance,
    /// Per-light RG32Uint front/back contact masks; zero means unobstructed.
    pub contact_mask: Option<&'a TextureView>,
    /// Current depth-matched incoming specular radiance and confidence.
    pub screen_reflections: Option<&'a TextureView>,
    pub probe_volumes: Option<&'a Buffer>,
}

struct ShadowPlaceholders {
    _single: Texture,
    atlas: TextureView,
    array: TextureView,
    _cubes: Texture,
    cube_array: TextureView,
    comparison: Sampler,
    depth: Sampler,
}

struct EnvironmentPlaceholders {
    _cube: Texture,
    cube: TextureView,
    sampler: Sampler,
}

/// The lighting layouts, the shared lookup, and the placeholders bound where a
/// frame has no clusters, shadow maps or environment.
pub struct LightingGroup {
    pub layouts: LightingLayouts,
    clusters: [Buffer; 3],
    shadow_uniforms: Buffer,
    shadows: Option<ShadowPlaceholders>,
    environment: EnvironmentPlaceholders,
    sky_irradiance: Buffer,
    probe_volumes: acacia_light3d::ProbeVolumeAtlasGpu,
    reflection_probes: Buffer,
    parameters: LightingParameters,
    _unoccluded: Texture,
    unoccluded: TextureView,
    lookup: LightingLookup,
    _no_contacts: Texture,
    no_contacts: TextureView,
    diffusion_profiles: Buffer,
}

impl Resource for LightingGroup {}

impl LightingGroup {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
    ) -> Result<Self, ShaderError> {
        let layouts = LightingLayouts::new(gpu, bind_groups);
        let zeroed = |label: &'static str, size: usize, usage| {
            gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some(label),
                contents: &vec![0; size],
                usage,
            })
        };
        let storage = acacia_gpu::api::BufferUsages::STORAGE;
        // One cluster params record and one element of each array.
        let clusters = [
            zeroed(
                "lighting_cluster_params_placeholder",
                48,
                acacia_gpu::api::BufferUsages::UNIFORM,
            )?,
            zeroed("lighting_clusters_placeholder", 16, storage)?,
            zeroed("lighting_light_indices_placeholder", 16, storage)?,
        ];
        let shadow_uniforms = zeroed(
            "lighting_shadow_uniforms_placeholder",
            std::mem::size_of::<ShadowBuffer>(),
            acacia_gpu::api::BufferUsages::UNIFORM,
        )?;
        let shadows = if layouts.shadowed.is_some() {
            Some(ShadowPlaceholders::new(gpu)?)
        } else {
            None
        };
        let unoccluded = constant_texture(
            gpu,
            "lighting_occlusion_placeholder",
            acacia_gpu::api::TextureFormat::R32Float,
            &1.0_f32.to_ne_bytes(),
        )?;
        let no_contacts = constant_texture(
            gpu,
            "lighting_contact_placeholder",
            acacia_gpu::api::TextureFormat::Rg32Uint,
            bytemuck::bytes_of(&[0_u32; 2]),
        )?;
        Ok(Self {
            layouts,
            parameters: LightingParameters::new(gpu)?,
            probe_volumes: acacia_light3d::ProbeVolumeAtlasGpu::new(
                gpu,
                &acacia_light3d::ProbeVolumeAtlas::empty(),
            )?,
            clusters,
            shadow_uniforms,
            shadows,
            environment: EnvironmentPlaceholders::new(gpu)?,
            reflection_probes: zeroed(
                "lighting_reflection_probes_placeholder",
                std::mem::size_of::<crate::reflections::GpuReflectionTable>(),
                acacia_gpu::api::BufferUsages::UNIFORM,
            )?,
            sky_irradiance: zeroed(
                "lighting_sky_irradiance_placeholder",
                ENVIRONMENT_SH_COEFFICIENTS * 16,
                acacia_gpu::api::BufferUsages::UNIFORM,
            )?,
            unoccluded: view(&unoccluded, TextureViewDimension::D2),
            _unoccluded: unoccluded,
            lookup: LightingLookup::new(gpu, shaders)?,
            no_contacts: view(&no_contacts, TextureViewDimension::D2),
            _no_contacts: no_contacts,
            diffusion_profiles: zeroed(
                "lighting_diffusion_profiles_placeholder",
                std::mem::size_of::<[crate::GpuDiffusionProfile; crate::DIFFUSION_PROFILE_SLOTS]>(),
                acacia_gpu::api::BufferUsages::UNIFORM,
            )?,
        })
    }

    pub fn lookup(&self) -> &LightingLookup {
        &self.lookup
    }

    pub(crate) fn replace_lookup(
        &mut self,
        gpu: &GpuDevice,
        lookup: LightingLookup,
    ) -> Result<(), GpuError> {
        let extent = lookup.extent();
        // Construct both parameter buffers before publishing the new image.
        // Old bind groups retain the matching old view and old parameters.
        self.parameters
            .replace_lookup_extent(gpu, [extent.width, extent.height])?;
        self.lookup = lookup;
        Ok(())
    }

    /// A lighting group of `variant` binding `sources`.
    pub fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        bind_groups: &BindGroupStore,
        variant: LightingVariant,
        sources: &LightingSources<'_>,
    ) -> Result<BindGroup, GpuError> {
        let layout = bind_groups.get_layout(self.layouts.layout(variant))?;
        let transmittance = self
            .parameters
            .transmittance(gpu, sources.atmosphere_transmittance)?;
        let environment = sources.environment;
        let environment_params = variant.lit_by_environment().then(|| {
            &self.parameters.environment
                [usize::from(environment.is_some_and(|env| env.prefiltered.is_some()))]
        });
        let [params, clusters, indices] =
            sources
                .clusters
                .unwrap_or([&self.clusters[0], &self.clusters[1], &self.clusters[2]]);
        let mut entries = vec![
            buffer_entry(0, sources.lights),
            buffer_entry(1, params),
            buffer_entry(2, clusters),
            buffer_entry(3, indices),
            buffer_entry(20, &transmittance),
            buffer_entry(
                15,
                environment
                    .and_then(|env| env.irradiance)
                    .unwrap_or(&self.sky_irradiance),
            ),
        ];

        let shadows = sources.shadows;
        if variant.shadowed() {
            let placeholders = self.shadows.as_ref().ok_or_else(|| {
                GpuError::Command("the device cannot sample shadow maps".to_string())
            })?;
            let (uniforms, atlas) = match (shadows.uniforms, shadows.atlas) {
                (Some(uniforms), Some(atlas)) => (uniforms, atlas),
                _ => (&self.shadow_uniforms, &placeholders.atlas),
            };
            entries.extend([
                buffer_entry(4, uniforms),
                view_entry(5, atlas),
                view_entry(6, shadows.cascades.unwrap_or(&placeholders.array)),
                view_entry(7, shadows.point_cubes.unwrap_or(&placeholders.cube_array)),
                view_entry(8, shadows.spots.unwrap_or(&placeholders.array)),
                sampler_entry(9, &placeholders.comparison),
                sampler_entry(21, &placeholders.depth),
            ]);
        }

        if let Some(environment_params) = environment_params {
            let placeholders = &self.environment;
            let prefiltered = environment
                .and_then(|env| env.prefiltered)
                .unwrap_or((&placeholders.cube, &placeholders.sampler));
            entries.extend([
                buffer_entry(10, environment_params),
                view_entry(11, prefiltered.0),
                sampler_entry(12, prefiltered.1),
                buffer_entry(
                    16,
                    environment
                        .and_then(|env| env.reflection_probes)
                        .unwrap_or(&self.reflection_probes),
                ),
                view_entry(17, sources.occlusion.unwrap_or(&self.unoccluded)),
                view_entry(18, &self.lookup.view),
                sampler_entry(19, &self.lookup.sampler),
                view_entry(22, sources.contact_mask.unwrap_or(&self.no_contacts)),
            ]);
        }

        if variant.lit_by_environment() {
            entries.push(buffer_entry(
                25,
                sources.probe_volumes.unwrap_or(self.probe_volumes.buffer()),
            ));
        }
        if variant.reflections() {
            entries.push(view_entry(
                24,
                sources
                    .screen_reflections
                    .unwrap_or(&self.environment.zero_confidence),
            ));
        }

        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("lighting"),
            layout,
            entries: &entries,
        })
    }
}

impl ShadowPlaceholders {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let single = depth_texture(gpu, "lighting_shadow_map_placeholder", 1)?;
        let cubes = depth_texture(gpu, "lighting_shadow_cubes_placeholder", 6)?;
        Ok(Self {
            atlas: view(&single, TextureViewDimension::D2),
            array: view(&single, TextureViewDimension::D2Array),
            cube_array: view(&cubes, TextureViewDimension::CubeArray),
            _single: single,
            _cubes: cubes,
            depth: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("shadow_depth_sampler"),
                ..Default::default()
            })?,
            comparison: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("shadow_comparison_sampler"),
                compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
                mag_filter: acacia_gpu::api::FilterMode::Linear,
                min_filter: acacia_gpu::api::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

impl EnvironmentPlaceholders {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = |label, layers| {
            gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                label: Some(label),
                size: acacia_gpu::api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::api::TextureDimension::D2,
                format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
                usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let cube = texture("lighting_environment_cube_placeholder", 6)?;
        Ok(Self {
            cube: view(&cube, TextureViewDimension::CubeArray),
            _cube: cube,
            sampler: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("lighting_environment_placeholder_sampler"),
                mag_filter: acacia_gpu::api::FilterMode::Linear,
                min_filter: acacia_gpu::api::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

fn constant_texture(
    gpu: &GpuDevice,
    label: &'static str,
    format: acacia_gpu::api::TextureFormat,
    value: &[u8; 4],
) -> Result<Texture, GpuError> {
    let size = acacia_gpu::api::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
            | acacia_gpu::api::TextureUsages::COPY_DST,
        view_formats: &[],
    })?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d { x: 0, y: 0, z: 0 },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        value,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        size,
    )?;
    Ok(texture)
}

fn depth_texture(gpu: &GpuDevice, label: &'static str, layers: u32) -> Result<Texture, GpuError> {
    gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some(label),
        size: acacia_gpu::api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format: acacia_gpu::api::TextureFormat::Depth32Float,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn view(texture: &Texture, dimension: TextureViewDimension) -> TextureView {
    texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
        label: Some("lighting_placeholder_view"),
        dimension: Some(dimension),
        ..Default::default()
    })
}

fn buffer_entry(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn view_entry(binding: u32, view: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}

fn sampler_entry(binding: u32, sampler: &Sampler) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::Sampler(sampler),
    }
}

#[cfg(test)]
#[path = "tests/lighting_group/mod.rs"]
mod tests;
