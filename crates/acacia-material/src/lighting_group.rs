//! The lighting group: group 1 of every lit pass, deferred and forward.
//!
//! Every binding is fragment-only:
//! - 0: the lights (`LightBuffer3D`, the public lighting ABI)
//! - 1-2: the light clusters (params and packed cluster/index buffer);
//!   placeholders while the frame has none
//! - 4-9, [`LightingVariant::Shadowed`] only: the shadow uniforms, the atlas,
//!   the cascade array, the point-light cube array, the spot array and the
//!   comparison sampler
//! - 10-12, every PBR variant: environment parameters, prefiltered cube,
//!   and its sampler
//! - 13-14, every PBR variant: height-resolved cloud sun transmission and snapshot
//! - 15: the sky irradiance in folded L2 spherical harmonics
//! - 17, every PBR variant: the screen-space ambient occlusion, which
//!   darkens the ambient light
//! - 18-19, every PBR variant: the shared BRDF/LTC lookup (three layers)
//!   and its sampler
//! - 20: the current view's atmosphere-light transmittance
//! - 21, shadowed PBR: nearest depth sampler for PCSS blocker search
//! - 22, every PBR variant: per-light contact-shadow mask
//! - 23, every PBR variant: the shared diffusion-profile table
//! - 24, reflections variants: screen-space reflections
//! - 25, every PBR variant: probe volume atlas
//! - 26-27, cookie variants: shared `light_cookie_atlas` (reusing sampler 19)
//!   and `LightCookieTable` uniform buffer
//!
//! What the frame lacks is bound to placeholders the shaders never sample
//! or that change nothing: zeroed shadow uniforms see every light
//! unshadowed, a missing sky contributes zero irradiance, and
//! an occlusion of 1 leaves the indirect light whole.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_ecs::Resource;
use acacia_gpu::api::{BindGroup, BindGroupEntry, BindingResource, Buffer, Sampler, Texture, TextureView};
use acacia_gpu::{BindGroupStore, GpuBindGroupLayoutId, GpuDevice, GpuError};
use acacia_light3d::shadow::ShadowBuffer;
use acacia_light3d::{
    AtmosphereTransmittance, CloudShadowView, ENVIRONMENT_SH_COEFFICIENTS, GpuCloudShadow, LightingLookup,
};
use acacia_rhi::{BindGroupLayoutEntry, TextureViewDimension};
use acacia_shader::{ShaderError, ShaderLibrary};

mod inputs;

pub(crate) use inputs::LightingGroups;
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
const CLOUD_SHADOW_TEXTURES: u32 = 1;
/// The shared 2D cookie & IES atlas texture (reuses sampler 19).
const COOKIE_TEXTURES: u32 = 1;
/// The screen-space reflection texture.
const REFLECTION_TEXTURES: u32 = 1;
/// The graph buffers that hold the light clusters, in binding order.
const CLUSTER_BUFFERS: [&str; 2] = ["light_cluster_params", "light_clusters"];

/// The bindings a pipeline's lighting group declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingVariant {
    /// The lights and their clusters, for the Blinn-Phong, stylized and
    /// authored materials.
    Lights,
    /// The lights, clusters and environment, for PBR without shadows, cookies
    /// or SSR.
    Unshadowed,
    /// Unshadowed PBR with screen-space reflections (no cookies).
    UnshadowedReflections,
    /// Unshadowed PBR with light cookies & IES profiles (no SSR).
    UnshadowedCookies,
    /// Unshadowed PBR with light cookies & IES profiles and SSR.
    UnshadowedCookiesReflections,
    /// Shadowed PBR without cookies or SSR.
    Shadowed,
    /// Shadowed PBR with screen-space reflections (no cookies).
    ShadowedReflections,
    /// Shadowed PBR with light cookies & IES profiles (no SSR).
    ShadowedCookies,
    /// Shadowed PBR with light cookies & IES profiles and SSR.
    ShadowedCookiesReflections,
}

impl LightingVariant {
    /// The PBR variant for a pipeline that samples `other_textures` besides
    /// its lighting.
    ///
    /// When `cookies_active` is `false`, scenes select their exact non-cookie
    /// variant (preserving SSR on 16-texture adapters and binding no cookie
    /// resources). When `cookies_active` is `true` and `texture_limit` is
    /// tight, optional features drop in the order SSR -> cookies -> shadows.
    pub fn choose(
        shadow_maps_supported: bool,
        texture_limit: u32,
        other_textures: u32,
        opaque_reflections: bool,
        cookies_active: bool,
    ) -> Self {
        let base = other_textures + PBR_TEXTURES + LOOKUP_TEXTURES + CLOUD_SHADOW_TEXTURES;
        let shadows = shadow_maps_supported && base + SHADOW_TEXTURES <= texture_limit;
        let after_shadows = base + if shadows { SHADOW_TEXTURES } else { 0 };
        let cookies = cookies_active && after_shadows + COOKIE_TEXTURES <= texture_limit;
        let after_cookies = after_shadows + if cookies { COOKIE_TEXTURES } else { 0 };
        let reflections =
            opaque_reflections && (!cookies_active || cookies) && after_cookies + REFLECTION_TEXTURES <= texture_limit;
        match (shadows, cookies, reflections) {
            (true, true, true) => Self::ShadowedCookiesReflections,
            (true, true, false) => Self::ShadowedCookies,
            (true, false, true) => Self::ShadowedReflections,
            (true, false, false) => Self::Shadowed,
            (false, true, true) => Self::UnshadowedCookiesReflections,
            (false, true, false) => Self::UnshadowedCookies,
            (false, false, true) => Self::UnshadowedReflections,
            (false, false, false) => Self::Unshadowed,
        }
    }

    pub(crate) fn shadowed(self) -> bool {
        matches!(
            self,
            Self::Shadowed | Self::ShadowedReflections | Self::ShadowedCookies | Self::ShadowedCookiesReflections
        )
    }

    pub(crate) fn cookies(self) -> bool {
        matches!(
            self,
            Self::UnshadowedCookies
                | Self::UnshadowedCookiesReflections
                | Self::ShadowedCookies
                | Self::ShadowedCookiesReflections
        )
    }

    pub(crate) fn reflections(self) -> bool {
        matches!(
            self,
            Self::UnshadowedReflections
                | Self::UnshadowedCookiesReflections
                | Self::ShadowedReflections
                | Self::ShadowedCookiesReflections
        )
    }

    pub(crate) fn shader_defines(self) -> Vec<&'static str> {
        let mut defines = Vec::new();
        if self.shadowed() {
            defines.push("HAS_SHADOWS");
        }
        if self.cookies() {
            defines.push("HAS_COOKIES");
        }
        if self.reflections() {
            defines.push("HAS_SSR");
        }
        defines
    }

    fn lit_by_environment(self) -> bool {
        self != Self::Lights
    }
}

/// The layout of each lighting variant.
#[derive(Clone, Copy, Debug)]
pub struct LightingLayouts {
    pub lights: GpuBindGroupLayoutId,
    pub unshadowed: GpuBindGroupLayoutId,
    pub unshadowed_reflections: GpuBindGroupLayoutId,
    pub unshadowed_cookies: GpuBindGroupLayoutId,
    pub unshadowed_cookies_reflections: GpuBindGroupLayoutId,
    /// `None` when the device lacks cube arrays or comparison samplers.
    pub shadowed: Option<GpuBindGroupLayoutId>,
    pub shadowed_reflections: Option<GpuBindGroupLayoutId>,
    pub shadowed_cookies: Option<GpuBindGroupLayoutId>,
    pub shadowed_cookies_reflections: Option<GpuBindGroupLayoutId>,
}

impl LightingLayouts {
    fn new(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> Self {
        let mut create = |label: &'static str, variant| {
            bind_groups.create_layout(
                gpu,
                &acacia_rhi::BindGroupLayoutDescriptor::new(layout_entries(variant).to_vec()).with_label(label),
            )
        };
        let shadows = gpu.supports_cube_array_shadows();
        Self {
            lights: create("lighting_lights", LightingVariant::Lights),
            unshadowed: create("lighting_unshadowed", LightingVariant::Unshadowed),
            unshadowed_reflections: create(
                "lighting_unshadowed_reflections",
                LightingVariant::UnshadowedReflections,
            ),
            unshadowed_cookies: create("lighting_unshadowed_cookies", LightingVariant::UnshadowedCookies),
            unshadowed_cookies_reflections: create(
                "lighting_unshadowed_cookies_reflections",
                LightingVariant::UnshadowedCookiesReflections,
            ),
            shadowed: shadows.then(|| create("lighting_shadowed", LightingVariant::Shadowed)),
            shadowed_reflections: shadows
                .then(|| create("lighting_shadowed_reflections", LightingVariant::ShadowedReflections)),
            shadowed_cookies: shadows.then(|| create("lighting_shadowed_cookies", LightingVariant::ShadowedCookies)),
            shadowed_cookies_reflections: shadows.then(|| {
                create(
                    "lighting_shadowed_cookies_reflections",
                    LightingVariant::ShadowedCookiesReflections,
                )
            }),
        }
    }

    pub fn layout(&self, variant: LightingVariant) -> GpuBindGroupLayoutId {
        match variant {
            LightingVariant::Lights => self.lights,
            LightingVariant::Unshadowed => self.unshadowed,
            LightingVariant::UnshadowedReflections => self.unshadowed_reflections,
            LightingVariant::UnshadowedCookies => self.unshadowed_cookies,
            LightingVariant::UnshadowedCookiesReflections => self.unshadowed_cookies_reflections,
            LightingVariant::Shadowed => self
                .shadowed
                .expect("the shadowed lighting variant needs shadow map support"),
            LightingVariant::ShadowedReflections => self
                .shadowed_reflections
                .expect("the shadowed lighting variant needs shadow map support"),
            LightingVariant::ShadowedCookies => self
                .shadowed_cookies
                .expect("the shadowed lighting variant needs shadow map support"),
            LightingVariant::ShadowedCookiesReflections => self
                .shadowed_cookies_reflections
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
        cookies_active: bool,
    ) -> LightingVariant {
        LightingVariant::choose(
            self.shadowed.is_some(),
            gpu.limits().max_sampled_textures_per_shader_stage,
            other_textures,
            opaque_reflections,
            cookies_active,
        )
    }
}

fn layout_entries(variant: LightingVariant) -> Vec<BindGroupLayoutEntry> {
    use acacia_rhi::{BindingType, BufferBindingType, SamplerBindingType};
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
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
    let depth = |view_dimension| texture(acacia_rhi::TextureSampleType::Depth, view_dimension);
    let color =
        |filterable, view_dimension| texture(acacia_rhi::TextureSampleType::Float { filterable }, view_dimension);
    let filtering = BindingType::Sampler(SamplerBindingType::Filtering);
    let storage = buffer(BufferBindingType::Storage { read_only: true });

    let mut entries: Vec<_> = (0..3)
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
            entry(13, color(false, TextureViewDimension::D3)),
            entry(14, buffer(BufferBindingType::Uniform)),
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
        entries.push(entry(21, BindingType::Sampler(SamplerBindingType::NonFiltering)));
    }
    if variant.lit_by_environment() {
        entries.push(entry(
            22,
            texture(acacia_rhi::TextureSampleType::Uint, TextureViewDimension::D2),
        ));
    }
    if variant.lit_by_environment() {
        entries.push(entry(25, storage));
    }
    if variant.cookies() {
        entries.push(entry(26, color(true, TextureViewDimension::D2)));
        entries.push(entry(27, buffer(BufferBindingType::Uniform)));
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
    /// The cluster params and packed cluster/index buffer.
    pub clusters: Option<[&'a Buffer; 2]>,
    pub shadows: ShadowMaps<'a>,
    pub environment: Option<Environment<'a>>,
    /// The screen-space ambient occlusion: an R32Float view where 1 is
    /// unoccluded, of any size, since it is sampled by screen position.
    pub occlusion: Option<&'a TextureView>,
    pub atmosphere_transmittance: AtmosphereTransmittance,
    /// Per-light RG32Uint front/back contact masks; zero means unobstructed.
    pub contact_mask: Option<&'a TextureView>,
    /// The existing sixteen-slot profile buffer, or neutral zero profiles.
    pub diffusion_profiles: Option<&'a Buffer>,
    /// Current depth-matched incoming specular radiance and confidence.
    pub screen_reflections: Option<&'a TextureView>,
    pub probe_volumes: Option<&'a Buffer>,
    pub cloud_shadow: Option<&'a CloudShadowView>,
    pub cookie_atlas: Option<&'a TextureView>,
    pub cookie_table: Option<&'a Buffer>,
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
    zero_confidence: TextureView,
    sampler: Sampler,
}

struct CookiePlaceholders {
    _white: Texture,
    white: TextureView,
    table: Buffer,
}

impl CookiePlaceholders {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let white_f16 = half::f16::from_f32(1.0).to_bits();
        let white_tex = constant_texture(
            gpu,
            "lighting_cookie_white_placeholder",
            acacia_rhi::TextureFormat::Rgba16Float,
            acacia_rhi::TextureDimension::D2,
            bytemuck::bytes_of(&[white_f16; 4]),
        )?;
        let table = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("lighting_cookie_table_placeholder"),
            contents: &vec![0u8; std::mem::size_of::<crate::light_cookies::LightCookieTable>()],
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })?;
        Ok(Self {
            white: view(&white_tex, TextureViewDimension::D2),
            _white: white_tex,
            table,
        })
    }
}

#[derive(Default)]
struct CookieDropWarnState {
    ssr: AtomicBool,
    cookies: AtomicBool,
    shadows: AtomicBool,
}

impl CookieDropWarnState {
    fn log_drops(&self, limit: u32, shadows_supported: bool, opaque_reflections: bool, variant: LightingVariant) {
        if opaque_reflections && !variant.reflections() && !self.ssr.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                limit,
                "screen-space reflections dropped while light cookies are active to stay within sampled-texture limit"
            );
        }
        if !variant.cookies() && !self.cookies.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                limit,
                "light cookies dropped to preserve shadow maps within sampled-texture limit"
            );
        }
        if shadows_supported && !variant.shadowed() && !self.shadows.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                limit,
                "shadow maps dropped while light cookies are active to stay within sampled-texture limit"
            );
        }
    }
}

/// The lighting layouts, the shared lookup, and the placeholders bound where a
/// frame has no clusters, shadow maps or environment.
pub struct LightingGroup {
    pub layouts: LightingLayouts,
    clusters: [Buffer; 2],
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
    _cloud_identity: Texture,
    cloud_identity: TextureView,
    cloud_parameters: Buffer,
    cookie_placeholders: OnceLock<CookiePlaceholders>,
    cookie_drop_warns: CookieDropWarnState,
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
        let storage = acacia_rhi::BufferUsages::STORAGE;
        // One cluster params record and one packed cluster header.
        let clusters = [
            zeroed(
                "lighting_cluster_params_placeholder",
                48,
                acacia_rhi::BufferUsages::UNIFORM,
            )?,
            zeroed("lighting_clusters_placeholder", 16, storage)?,
        ];
        let shadow_uniforms = zeroed(
            "lighting_shadow_uniforms_placeholder",
            std::mem::size_of::<ShadowBuffer>(),
            acacia_rhi::BufferUsages::UNIFORM,
        )?;
        let shadows = if layouts.shadowed.is_some() {
            Some(ShadowPlaceholders::new(gpu)?)
        } else {
            None
        };
        let unoccluded = constant_texture(
            gpu,
            "lighting_occlusion_placeholder",
            acacia_rhi::TextureFormat::R32Float,
            acacia_rhi::TextureDimension::D2,
            &1.0_f32.to_ne_bytes(),
        )?;
        let no_contacts = constant_texture(
            gpu,
            "lighting_contact_placeholder",
            acacia_rhi::TextureFormat::Rg32Uint,
            acacia_rhi::TextureDimension::D2,
            bytemuck::bytes_of(&[0_u32; 2]),
        )?;
        let cloud_identity = constant_texture(
            gpu,
            "lighting_cloud_identity",
            acacia_rhi::TextureFormat::R32Float,
            acacia_rhi::TextureDimension::D3,
            &0.0_f32.to_ne_bytes(),
        )?;
        let cloud_parameters = zeroed(
            "lighting_cloud_disabled",
            std::mem::size_of::<GpuCloudShadow>(),
            acacia_rhi::BufferUsages::UNIFORM,
        )?;
        Ok(Self {
            layouts,
            parameters: LightingParameters::new(gpu)?,
            probe_volumes: acacia_light3d::ProbeVolumeAtlasGpu::new(gpu, &acacia_light3d::ProbeVolumeAtlas::empty())?,
            clusters,
            shadow_uniforms,
            shadows,
            environment: EnvironmentPlaceholders::new(gpu)?,
            reflection_probes: zeroed(
                "lighting_reflection_probes_placeholder",
                std::mem::size_of::<crate::reflections::GpuReflectionTable>(),
                acacia_rhi::BufferUsages::UNIFORM,
            )?,
            sky_irradiance: zeroed(
                "lighting_sky_irradiance_placeholder",
                ENVIRONMENT_SH_COEFFICIENTS * 16,
                acacia_rhi::BufferUsages::UNIFORM,
            )?,
            unoccluded: view(&unoccluded, TextureViewDimension::D2),
            _unoccluded: unoccluded,
            lookup: LightingLookup::new(gpu, shaders)?,
            no_contacts: view(&no_contacts, TextureViewDimension::D2),
            _no_contacts: no_contacts,
            diffusion_profiles: zeroed(
                "lighting_diffusion_profiles_placeholder",
                std::mem::size_of::<[crate::GpuDiffusionProfile; crate::DIFFUSION_PROFILE_SLOTS]>(),
                acacia_rhi::BufferUsages::UNIFORM,
            )?,
            cloud_identity: view(&cloud_identity, TextureViewDimension::D3),
            _cloud_identity: cloud_identity,
            cloud_parameters,
            cookie_placeholders: OnceLock::new(),
            cookie_drop_warns: CookieDropWarnState::default(),
        })
    }

    /// Log once per cause when an active-cookie pass dropped SSR, cookies, or
    /// shadow maps to stay within `gpu`'s sampled-texture stage limit.
    pub fn log_cookie_budget_drops(&self, gpu: &GpuDevice, opaque_reflections: bool, variant: LightingVariant) {
        self.cookie_drop_warns.log_drops(
            gpu.limits().max_sampled_textures_per_shader_stage,
            self.layouts.shadowed.is_some(),
            opaque_reflections,
            variant,
        );
    }

    pub fn lookup(&self) -> &LightingLookup {
        &self.lookup
    }

    pub(crate) fn replace_lookup(&mut self, gpu: &GpuDevice, lookup: LightingLookup) -> Result<(), GpuError> {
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
        let transmittance = self.parameters.transmittance(gpu, sources.atmosphere_transmittance)?;
        let environment = sources.environment;
        let environment_params = variant.lit_by_environment().then(|| {
            &self.parameters.environment[usize::from(
                environment.is_some_and(|env| env.prefiltered.is_some()) || sources.screen_reflections.is_some(),
            )]
        });
        let [params, clusters] = sources.clusters.unwrap_or([&self.clusters[0], &self.clusters[1]]);
        let mut entries = vec![
            buffer_entry(0, sources.lights),
            buffer_entry(1, params),
            buffer_entry(2, clusters),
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
            let placeholders = self
                .shadows
                .as_ref()
                .ok_or_else(|| GpuError::Command("the device cannot sample shadow maps".to_string()))?;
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
                view_entry(
                    13,
                    sources.cloud_shadow.map_or(&self.cloud_identity, |value| &value.view),
                ),
                buffer_entry(
                    14,
                    sources
                        .cloud_shadow
                        .map_or(&self.cloud_parameters, |value| &value.parameters),
                ),
                buffer_entry(
                    16,
                    environment
                        .and_then(|env| env.reflection_probes)
                        .unwrap_or(&self.reflection_probes),
                ),
                view_entry(17, sources.occlusion.unwrap_or(&self.unoccluded)),
                view_entry(18, &self.lookup.view),
                sampler_entry(19, &self.lookup.sampler),
                buffer_entry(23, sources.diffusion_profiles.unwrap_or(&self.diffusion_profiles)),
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
                sources.screen_reflections.unwrap_or(&self.environment.zero_confidence),
            ));
        }
        if variant.cookies() {
            let (atlas_view, table_buf) = match (sources.cookie_atlas, sources.cookie_table) {
                (Some(atlas), Some(table)) => (atlas, table),
                (atlas, table) => {
                    let placeholders = match self.cookie_placeholders.get() {
                        Some(existing) => existing,
                        None => {
                            let built = CookiePlaceholders::new(gpu)?;
                            let _ = self.cookie_placeholders.set(built);
                            self.cookie_placeholders
                                .get()
                                .expect("cookie placeholders just initialized")
                        }
                    };
                    (
                        atlas.unwrap_or(&placeholders.white),
                        table.unwrap_or(&placeholders.table),
                    )
                }
            };
            entries.push(view_entry(26, atlas_view));
            entries.push(buffer_entry(27, table_buf));
        }

        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("lighting"),
            layout,
            entries: &entries,
        })
    }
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
