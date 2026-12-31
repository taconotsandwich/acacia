use std::sync::Mutex;

use super::*;
use crate::lighting_group::{LightingLayouts, LightingVariant};
use crate::retarget::PipelineTarget;
use acacia_gpu::api::{PipelineLayout, ShaderArtifactPackage};
use acacia_gpu::pipeline_cache::RenderPipelineRequest;
use acacia_shader::{ShaderError, ShaderLibrary};

pub(super) struct PbrCookieFamilies {
    transparent: Option<[RenderPipelineRequest; 4]>,
    forward_opaque: Option<[RenderPipelineRequest; 4]>,
    forward_transmissive: Option<[RenderPipelineRequest; 4]>,
}

pub(super) struct PbrCookieLazy {
    target: PipelineTarget,
    transparent_spec: Option<(PipelineLayout, [ShaderArtifactPackage; 2])>,
    forward_opaque_spec: Option<(PipelineLayout, [ShaderArtifactPackage; 2])>,
    forward_transmissive_spec: Option<(PipelineLayout, [ShaderArtifactPackage; 2])>,
    families: Mutex<Option<PbrCookieFamilies>>,
}

impl PbrCookieLazy {
    pub(super) fn lookup(
        &self,
        gpu: &GpuDevice,
        key: PbrVariantKey,
    ) -> Result<Option<acacia_gpu::api::RenderPipeline>, acacia_gpu::GpuError> {
        let mut guard = self.families.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let PipelineTarget {
                hdr_format,
                depth_format,
                sample_count,
            } = self.target;
            let color = |format, blend, write_mask| {
                Some(acacia_rhi::ColorTargetState {
                    format,
                    blend,
                    write_mask,
                })
            };
            let all = acacia_rhi::ColorWrites::ALL;
            let blended = [color(hdr_format, Some(acacia_rhi::BlendState::ALPHA_BLENDING), all)];
            let composite = [color(hdr_format, None, acacia_rhi::ColorWrites::COLOR)];
            let less = acacia_core::CompareFunction::Less;

            let build_family = |label: &str,
                                spec: Option<&(PipelineLayout, [ShaderArtifactPackage; 2])>,
                                entry_point: &str,
                                targets: &[Option<acacia_rhi::ColorTargetState>],
                                depth: (bool, acacia_core::CompareFunction)|
             -> Result<Option<[RenderPipelineRequest; 4]>, acacia_gpu::GpuError> {
                let Some((layout, packages)) = spec else {
                    return Ok(None);
                };
                let m0 = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some(label),
                    package: &packages[0],
                })?;
                let m1 = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some(label),
                    package: &packages[1],
                })?;
                let back = Some(acacia_rhi::Face::Back);
                let variant = |suffix: &str, module: &acacia_gpu::api::ShaderModule, cull_mode| {
                    let full_label = format!("{label}{suffix}");
                    crate::binding_layouts::create_surface_pipeline(crate::binding_layouts::SurfacePipelineDesc {
                        label: &full_label,
                        layout,
                        module,
                        vertex_entry: if !depth.0 || entry_point == "fs_transmissive" {
                            "vs_media"
                        } else {
                            "vs_main"
                        },
                        fragment_entry: entry_point,
                        targets,
                        depth_format,
                        depth_write_enabled: depth.0,
                        depth_compare: depth.1,
                        cull_mode,
                        sample_count,
                    })
                };
                Ok(Some([
                    variant("", &m0, back)?,
                    variant("_crossfade", &m1, back)?,
                    variant("_double_sided", &m0, None)?,
                    variant("_crossfade_double_sided", &m1, None)?,
                ]))
            };

            let transparent = build_family(
                "pbr_forward_transparent_cookies",
                self.transparent_spec.as_ref(),
                "fs_forward_main",
                &blended,
                (false, less),
            )?;
            let forward_opaque = build_family(
                "pbr_forward_opaque_cookies",
                self.forward_opaque_spec.as_ref(),
                "fs_forward_main",
                &composite,
                (true, acacia_core::CompareFunction::LessEqual),
            )?;
            let forward_transmissive = build_family(
                "pbr_forward_transmissive_cookies",
                self.forward_transmissive_spec.as_ref(),
                "fs_transmissive",
                &composite,
                (true, less),
            )?;
            *guard = Some(PbrCookieFamilies {
                transparent,
                forward_opaque,
                forward_transmissive,
            });
        }

        let families = guard.as_ref().expect("cookie families initialized");
        let idx = usize::from(key.crossfade) + 2 * usize::from(key.double_sided);
        let request = match key.pass {
            PbrPass::Transparent => families.transparent.as_ref().map(|f| &f[idx]),
            PbrPass::ForwardOpaque => families.forward_opaque.as_ref().map(|f| &f[idx]),
            PbrPass::ForwardTransmissive => families.forward_transmissive.as_ref().map(|f| &f[idx]),
            PbrPass::GBuffer | PbrPass::DepthNormal => None,
        };
        match request {
            Some(req) => req.resolve(gpu).map(Some),
            None => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PbrPass {
    GBuffer,
    Transparent,
    ForwardOpaque,
    ForwardTransmissive,
    DepthNormal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PbrVariantKey {
    pub pass: PbrPass,
    pub crossfade: bool,
    pub double_sided: bool,
}

/// ECS resource holding PBR pipeline requests and their bind group layouts.
///
/// Each pipeline is compiled across two orthogonal axes: an `LOD_CROSSFADE`
/// axis (baseline vs. crossfade shader variant) and a cull axis (back-face
/// culling for single-sided materials vs. no culling for double-sided ones).
/// The per-draw selection reads `DrawCommand::crossfade` and
/// `DrawCommand::double_sided`. All variants reuse the same pipeline layout
/// (bind group layouts are identical between variants).
pub struct PbrPipelineRes {
    gpu: GpuDevice,
    opaque_pipeline: RenderPipelineRequest,
    transparent_pipeline: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    opaque_pipeline_crossfade: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::transparent_pipeline`].
    transparent_pipeline_crossfade: RenderPipelineRequest,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    opaque_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::opaque_pipeline_crossfade`].
    opaque_pipeline_crossfade_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::transparent_pipeline`].
    transparent_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::transparent_pipeline_crossfade`].
    transparent_pipeline_crossfade_double_sided: RenderPipelineRequest,
    /// Forward-opaque pipeline for extension-lobe PBR materials. Shares the
    /// forward (lit) pipeline layout and `fs_forward_main`, but writes only the
    /// `hdr` target with depth-test + depth-write on and no blending, so it
    /// composites opaque geometry over the deferred lighting result. Routed to
    /// only when a material declares extension lobe flags; plain
    /// metallic-roughness PBR still takes the byte-identical G-buffer path.
    forward_opaque_pipeline: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::forward_opaque_pipeline`].
    forward_opaque_pipeline_crossfade: RenderPipelineRequest,
    /// Double-sided variant of [`Self::forward_opaque_pipeline`].
    forward_opaque_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::forward_opaque_pipeline_crossfade`].
    forward_opaque_pipeline_crossfade_double_sided: RenderPipelineRequest,
    /// Forward-transmissive pipeline for PBR materials with the transmission
    /// lobe (KHR_materials_transmission / _volume / _ior). Same opaque depth
    /// semantics as the forward-opaque family (depth-test + depth-write on,
    /// no blending: transmission is glass, not alpha blending) but renders
    /// with `fs_transmissive` after the scene-color snapshot, which group 0
    /// binds beside the camera.
    forward_transmissive_pipeline: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::forward_transmissive_pipeline`].
    forward_transmissive_pipeline_crossfade: RenderPipelineRequest,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline`].
    forward_transmissive_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline_crossfade`].
    forward_transmissive_pipeline_crossfade_double_sided: RenderPipelineRequest,
    /// The depth-normal prepass of the forward paths, with the G-buffer
    /// pipeline layout and `fs_depth_normal`, writing the depth, normal and
    /// metallic-roughness: back-face culled, then crossfade, double-sided,
    /// and crossfade double-sided.
    depth_normal_pipelines: [RenderPipelineRequest; 4],
    pub camera_bg_layout: GpuBindGroupLayoutId,
    pub media_camera_bg_layout: GpuBindGroupLayoutId,
    pub lighting: LightingLayouts,
    /// The non-cookie lighting group the forward transparent pipelines bind.
    pub forward_lighting: LightingVariant,
    /// The non-cookie lighting group the forward opaque pipelines bind.
    pub opaque_lighting: LightingVariant,
    /// The non-cookie lighting group the transmissive pipelines bind.
    pub transmissive_lighting: LightingVariant,
    /// Cookie-enabled lighting variants used when light cookies are active.
    pub forward_cookie_lighting: LightingVariant,
    pub opaque_cookie_lighting: LightingVariant,
    pub transmissive_cookie_lighting: LightingVariant,
    pub(super) cookie_lazy: Option<PbrCookieLazy>,
    pub model_bg_layout: GpuBindGroupLayoutId,
    pub material_bg_layout: GpuBindGroupLayoutId,
    /// Layout of group 0 of the transmissive pipelines: the camera, then
    /// the mip-pyramided opaque scene texture, its sampler, and the
    /// `SceneColorParams` uniform. Stored raw (not in the `BindGroupStore`);
    /// the `SceneColorTarget` resource creates its per-frame bind group from
    /// it.
    pub scene_color_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
}

impl Resource for PbrPipelineRes {}

impl PbrPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        layouts: ForwardPipelineLayouts,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material_bg_layout = PbrMaterial::bind_group_layout(gpu, bind_groups);
        Self::build(gpu, shaders, bind_groups, layouts, material_bg_layout, target_settings)
    }

    /// These pipelines rebuilt for the targets of `target_settings`. They
    /// keep their bind group layouts, so the bind groups made for them stay
    /// valid.
    pub fn retargeted(
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = ForwardPipelineLayouts {
            camera_bg_layout: self.camera_bg_layout,
            media_camera_bg_layout: self.media_camera_bg_layout,
            lighting: self.lighting,
            model_bg_layout: self.model_bg_layout,
        };
        let material_bg_layout = self.material_bg_layout;
        // The stale pipelines go before their replacements are built.
        drop(self);
        Self::build(gpu, shaders, bind_groups, layouts, material_bg_layout, target_settings)
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        layouts: ForwardPipelineLayouts,
        material_bg_layout: GpuBindGroupLayoutId,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let target = PipelineTarget::of(target_settings);
        let PipelineTarget {
            hdr_format,
            depth_format,
            sample_count,
        } = target;

        // The G-buffer pass and every unshadowed forward pipeline take the
        // plain modules; the shadowed lighting variant takes `HAS_SHADOWS`.
        // A multisampled target turns alpha cutoffs into sample coverage in
        // every module, `ALPHA_TO_COVERAGE`.
        let coverage = (sample_count > 1).then_some("ALPHA_TO_COVERAGE");
        let module = |label: &'static str, defines: &[&str]| {
            let defines = defines.iter().copied().chain(coverage);
            let package =
                crate::shader_package::variant(shaders, "pbr_gbuffer", defines.map(str::to_string).collect())?;
            let module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some(label),
                package: &package,
            })?;
            Ok::<_, ShaderError>(module)
        };
        let plain = [
            module("pbr_gbuffer_shader", &[])?,
            module("pbr_gbuffer_shader_crossfade", &["LOD_CROSSFADE"])?,
        ];

        let camera_layout = bind_groups.get_layout(layouts.camera_bg_layout)?;
        let model_layout = bind_groups.get_layout(layouts.model_bg_layout)?;
        let material_layout = bind_groups.get_layout(material_bg_layout)?;
        // Sampled textures beside the lighting group: the material's ten,
        // and the scene-color snapshot for transmission.
        let forward_lighting = layouts.lighting.variant(gpu, 10, false, false);
        let opaque_lighting = layouts.lighting.variant(gpu, 10, true, false);
        let transmissive_lighting = layouts.lighting.variant(gpu, 11, false, false);
        let forward_cookie_lighting = layouts.lighting.variant(gpu, 10, false, true);
        let opaque_cookie_lighting = layouts.lighting.variant(gpu, 10, true, true);
        let transmissive_cookie_lighting = layouts.lighting.variant(gpu, 11, false, true);
        let package_pair = |variant: LightingVariant| -> Result<[ShaderArtifactPackage; 2], ShaderError> {
            let mut base = variant.shader_defines();
            let p0 = crate::shader_package::variant(
                shaders,
                "pbr_gbuffer",
                base.iter().copied().chain(coverage).map(str::to_string).collect(),
            )?;
            base.push("LOD_CROSSFADE");
            let p1 = crate::shader_package::variant(
                shaders,
                "pbr_gbuffer",
                base.iter().copied().chain(coverage).map(str::to_string).collect(),
            )?;
            Ok([p0, p1])
        };
        let build_lit_pair = |prefix: &'static str, variant: LightingVariant| -> Result<[_; 2], ShaderError> {
            let mut base = variant.shader_defines();
            let m0 = module(prefix, &base)?;
            base.push("LOD_CROSSFADE");
            let m1 = module(prefix, &base)?;
            Ok([m0, m1])
        };
        let forward_modules = build_lit_pair("pbr_forward_shader", forward_lighting)?;
        let opaque_modules = if opaque_lighting == forward_lighting {
            None
        } else {
            Some(build_lit_pair("pbr_opaque_shader", opaque_lighting)?)
        };
        let transmissive_modules = if transmissive_lighting == forward_lighting {
            None
        } else {
            Some(build_lit_pair("pbr_transmissive_shader", transmissive_lighting)?)
        };
        let forward_pair = [&forward_modules[0], &forward_modules[1]];
        let opaque_pair = opaque_modules.as_ref().map_or(forward_pair, |m| [&m[0], &m[1]]);
        let transmissive_pair = transmissive_modules.as_ref().map_or(forward_pair, |m| [&m[0], &m[1]]);

        let empty_layout =
            gpu.create_bind_group_layout(&acacia_rhi::BindGroupLayoutDescriptor::new(Vec::new()).with_label("empty"))?;

        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        })?;

        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: &empty_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_gbuffer_pipeline")?;
        let forward_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: bind_groups.get_layout(layouts.lighting.layout(opaque_lighting))?,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_transparent_pipeline")?;

        // Group 0 of the transmissive pipeline: the camera, then the
        // mip-pyramided opaque scene texture, its trilinear sampler and the
        // SceneColorParams uniform. The snapshot is the transmissive fragment
        // stage's only texture over the forward budget: the material's ten
        // and the lighting group's (three, or seven when shadowed) beside
        // it, within the device's sampled-texture limit by
        // `LightingLayouts::variant`.
        let mut scene_color_entries = vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 2,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 3,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ];
        scene_color_entries.extend(crate::vertex_media::entries().into_iter().skip(1));
        let scene_color_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(scene_color_entries.to_vec()).with_label("pbr_scene_color_bgl"),
        )?;
        let transmissive_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: &scene_color_bg_layout,
            scene: bind_groups.get_layout(layouts.lighting.layout(transmissive_lighting))?,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_forward_transmissive_pipeline")?;

        let media_camera = bind_groups.get_layout(layouts.media_camera_bg_layout)?;
        let transparent_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: media_camera,
            scene: bind_groups.get_layout(layouts.lighting.layout(forward_lighting))?,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr transparent vertex media")?;

        let make = |label: &str,
                    layout: &acacia_gpu::api::PipelineLayout,
                    module: &acacia_gpu::api::ShaderModule,
                    entry_point: &str,
                    targets: &[Option<acacia_rhi::ColorTargetState>],
                    depth: (bool, acacia_core::CompareFunction),
                    cull_mode: Option<acacia_rhi::Face>| {
            crate::binding_layouts::create_surface_pipeline(crate::binding_layouts::SurfacePipelineDesc {
                label,
                layout,
                module,
                vertex_entry: if !depth.0 || entry_point == "fs_transmissive" {
                    "vs_media"
                } else {
                    "vs_main"
                },
                fragment_entry: entry_point,
                targets,
                depth_format,
                depth_write_enabled: depth.0,
                depth_compare: depth.1,
                cull_mode,
                sample_count,
            })
        };
        // Each family in its four variants: back-face culled and
        // double-sided, each without and with `LOD_CROSSFADE`. `depth` is
        // whether it writes the depth, and the test.
        let family = |label: &str,
                      layout: &acacia_gpu::api::PipelineLayout,
                      [module, crossfade]: [&acacia_gpu::api::ShaderModule; 2],
                      entry_point: &str,
                      targets: &[Option<acacia_rhi::ColorTargetState>],
                      depth: (bool, acacia_core::CompareFunction)| {
            let back = Some(acacia_rhi::Face::Back);
            let variant = |suffix: &str, module, cull_mode| {
                let label = format!("{label}{suffix}");
                make(&label, layout, module, entry_point, targets, depth, cull_mode)
            };
            Ok::<_, acacia_gpu::GpuError>([
                variant("", module, back)?,
                variant("_crossfade", crossfade, back)?,
                variant("_double_sided", module, None)?,
                variant("_crossfade_double_sided", crossfade, None)?,
            ])
        };
        let color = |format, blend, write_mask| {
            Some(acacia_rhi::ColorTargetState {
                format,
                blend,
                write_mask,
            })
        };
        let all = acacia_rhi::ColorWrites::ALL;
        // albedo, normal, metallic-roughness, emissive, model
        let gbuffer_targets = [
            color(acacia_rhi::TextureFormat::Rgba16Uint, None, all),
            color(acacia_rhi::TextureFormat::Rgba16Uint, None, all),
            color(acacia_rhi::TextureFormat::Rg16Uint, None, all),
            color(acacia_rhi::TextureFormat::Rgba16Float, None, all),
            color(acacia_rhi::TextureFormat::Rgba8Uint, None, all),
        ];
        let blended = [color(hdr_format, Some(acacia_rhi::BlendState::ALPHA_BLENDING), all)];
        // Forward-opaque and transmissive composite over the deferred `hdr`:
        // no blending, depth-test + depth-write on, and alpha masked out so
        // the deferred pass's `hdr.a` (1.0) survives. Transmissive surfaces
        // are opaque geometry for depth (glass, not alpha blending), so they
        // occlude later passes exactly like forward-opaque draws. Extension
        // lobes are uniform-flag-driven, not new pipeline permutations.
        let composite = [color(hdr_format, None, acacia_rhi::ColorWrites::COLOR)];
        // normal, metallic-roughness, as the G-buffer lays them out
        let depth_normal_targets = [
            color(acacia_rhi::TextureFormat::Rgba16Uint, None, all),
            color(acacia_rhi::TextureFormat::Rg16Uint, None, all),
        ];
        let less = acacia_core::CompareFunction::Less;

        let [gbuffer, gbuffer_fade, gbuffer_two_sided, gbuffer_fade_two_sided] = family(
            "pbr_gbuffer_opaque",
            &pipeline_layout,
            [&plain[0], &plain[1]],
            "fs_main",
            &gbuffer_targets,
            (true, less),
        )?;
        let [blend, blend_fade, blend_two_sided, blend_fade_two_sided] = family(
            "pbr_forward_transparent",
            &transparent_pipeline_layout,
            forward_pair,
            "fs_forward_main",
            &blended,
            (false, less),
        )?;
        // Equal passes, for the geometry the depth-normal prepass drew first.
        let [forward, forward_fade, forward_two_sided, forward_fade_two_sided] = family(
            "pbr_forward_opaque",
            &forward_pipeline_layout,
            opaque_pair,
            "fs_forward_main",
            &composite,
            (true, acacia_core::CompareFunction::LessEqual),
        )?;
        let [glass, glass_fade, glass_two_sided, glass_fade_two_sided] = family(
            "pbr_forward_transmissive",
            &transmissive_pipeline_layout,
            transmissive_pair,
            "fs_transmissive",
            &composite,
            (true, less),
        )?;
        let depth_normal_pipelines = family(
            "pbr_depth_normal",
            &pipeline_layout,
            [&plain[0], &plain[1]],
            "fs_depth_normal",
            &depth_normal_targets,
            (true, less),
        )?;

        let transparent_cookie_spec = if forward_cookie_lighting != forward_lighting {
            let layout = crate::binding_layouts::GeometryLayouts {
                camera: media_camera,
                scene: bind_groups.get_layout(layouts.lighting.layout(forward_cookie_lighting))?,
                model: model_layout,
                material: material_layout,
            }
            .create(gpu, "pbr transparent cookies")?;
            Some((layout, package_pair(forward_cookie_lighting)?))
        } else {
            None
        };
        let forward_opaque_cookie_spec = if opaque_cookie_lighting != opaque_lighting {
            let layout = crate::binding_layouts::GeometryLayouts {
                camera: camera_layout,
                scene: bind_groups.get_layout(layouts.lighting.layout(opaque_cookie_lighting))?,
                model: model_layout,
                material: material_layout,
            }
            .create(gpu, "pbr forward opaque cookies")?;
            Some((layout, package_pair(opaque_cookie_lighting)?))
        } else {
            None
        };
        let forward_transmissive_cookie_spec = if transmissive_cookie_lighting != transmissive_lighting {
            let layout = crate::binding_layouts::GeometryLayouts {
                camera: &scene_color_bg_layout,
                scene: bind_groups.get_layout(layouts.lighting.layout(transmissive_cookie_lighting))?,
                model: model_layout,
                material: material_layout,
            }
            .create(gpu, "pbr forward transmissive cookies")?;
            Some((layout, package_pair(transmissive_cookie_lighting)?))
        } else {
            None
        };
        let cookie_lazy = (transparent_cookie_spec.is_some()
            || forward_opaque_cookie_spec.is_some()
            || forward_transmissive_cookie_spec.is_some())
        .then(|| PbrCookieLazy {
            target,
            transparent_spec: transparent_cookie_spec,
            forward_opaque_spec: forward_opaque_cookie_spec,
            forward_transmissive_spec: forward_transmissive_cookie_spec,
            families: Mutex::new(None),
        });

        Ok(Self {
            gpu: gpu.clone(),
            opaque_pipeline: gbuffer,
            transparent_pipeline: blend,
            opaque_pipeline_crossfade: gbuffer_fade,
            transparent_pipeline_crossfade: blend_fade,
            opaque_pipeline_double_sided: gbuffer_two_sided,
            opaque_pipeline_crossfade_double_sided: gbuffer_fade_two_sided,
            transparent_pipeline_double_sided: blend_two_sided,
            transparent_pipeline_crossfade_double_sided: blend_fade_two_sided,
            forward_opaque_pipeline: forward,
            forward_opaque_pipeline_crossfade: forward_fade,
            forward_opaque_pipeline_double_sided: forward_two_sided,
            forward_opaque_pipeline_crossfade_double_sided: forward_fade_two_sided,
            forward_transmissive_pipeline: glass,
            forward_transmissive_pipeline_crossfade: glass_fade,
            forward_transmissive_pipeline_double_sided: glass_two_sided,
            forward_transmissive_pipeline_crossfade_double_sided: glass_fade_two_sided,
            depth_normal_pipelines,
            camera_bg_layout: layouts.camera_bg_layout,
            media_camera_bg_layout: layouts.media_camera_bg_layout,
            lighting: layouts.lighting,
            forward_lighting,
            opaque_lighting,
            transmissive_lighting,
            forward_cookie_lighting,
            opaque_cookie_lighting,
            transmissive_cookie_lighting,
            cookie_lazy,
            model_bg_layout: layouts.model_bg_layout,
            material_bg_layout,
            scene_color_bg_layout,
            empty_bg,
            target,
        })
    }
}

#[path = "pipeline_selection.rs"]
pub(super) mod selection;
