use super::*;
use crate::lighting_group::{LightingLayouts, LightingVariant};
use crate::retarget::PipelineTarget;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding the PBR gbuffer render pipeline and its bind group layouts.
///
/// Each pipeline is compiled across two orthogonal axes: an `LOD_CROSSFADE`
/// axis (baseline vs. crossfade shader variant) and a cull axis (back-face
/// culling for single-sided materials vs. no culling for double-sided ones).
/// The per-draw selection reads `DrawCommand::crossfade` and
/// `DrawCommand::double_sided`. All variants reuse the same pipeline layout
/// (bind group layouts are identical between variants).
pub struct PbrPipelineRes {
    pub opaque_pipeline: acacia_gpu::api::RenderPipeline,
    pub transparent_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::opaque_pipeline_crossfade`].
    pub opaque_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline_crossfade`].
    pub transparent_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Forward-opaque pipeline for extension-lobe PBR materials. Shares the
    /// forward (lit) pipeline layout and `fs_forward_main`, but writes only the
    /// `hdr` target with depth-test + depth-write on and no blending, so it
    /// composites opaque geometry over the deferred lighting result. Routed to
    /// only when a material declares extension lobe flags; plain
    /// metallic-roughness PBR still takes the byte-identical G-buffer path.
    pub forward_opaque_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline_crossfade`].
    pub forward_opaque_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Forward-transmissive pipeline for PBR materials with the transmission
    /// lobe (KHR_materials_transmission / _volume / _ior). Same opaque depth
    /// semantics as the forward-opaque family (depth-test + depth-write on,
    /// no blending: transmission is glass, not alpha blending) but renders
    /// with `fs_transmissive` after the scene-color snapshot, which group 0
    /// binds beside the camera.
    pub forward_transmissive_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline_crossfade`].
    pub forward_transmissive_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// The depth-normal prepass of the forward paths, with the G-buffer
    /// pipeline layout and `fs_depth_normal`, writing the depth, normal and
    /// metallic-roughness: back-face culled, then crossfade, double-sided,
    /// and crossfade double-sided.
    depth_normal_pipelines: [acacia_gpu::api::RenderPipeline; 4],
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub lighting: LightingLayouts,
    /// The lighting group the forward-opaque and transparent pipelines bind.
    pub forward_lighting: LightingVariant,
    /// The lighting group the transmissive pipelines bind.
    pub transmissive_lighting: LightingVariant,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    /// Layout of group 0 of the transmissive pipelines: the camera, then
    /// the mip-pyramided opaque scene texture, its sampler, and the
    /// `SceneColorParams` uniform. Stored raw (not in the `BindGroupStore`);
    /// the `SceneColorTarget` resource creates its per-frame bind group from
    /// it.
    pub scene_color_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
    static_pipelines: [acacia_gpu::api::RenderPipeline; 4],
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
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            material_bg_layout,
            target_settings,
        )
    }

    /// These pipelines rebuilt for the targets of `target_settings`. They
    /// keep their bind group layouts, so the bind groups made for them stay
    /// valid.
    pub fn retargeted(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = ForwardPipelineLayouts {
            camera_bg_layout: self.camera_bg_layout,
            lighting: self.lighting,
            model_bg_layout: self.model_bg_layout,
        };
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            self.material_bg_layout,
            target_settings,
        )
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        layouts: ForwardPipelineLayouts,
        material_bg_layout: BindGroupLayoutHandle,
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
            let package = crate::shader_package::variant(
                shaders,
                "pbr_gbuffer",
                defines.map(str::to_string).collect(),
            )?;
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
        let forward_lighting = layouts.lighting.variant(gpu, 10);
        let transmissive_lighting = layouts.lighting.variant(gpu, 11);
        let shadowed = if LightingVariant::Shadowed == forward_lighting
            || LightingVariant::Shadowed == transmissive_lighting
        {
            Some([
                module("pbr_forward_shader_shadows", &["HAS_SHADOWS"])?,
                module(
                    "pbr_forward_shader_shadows_crossfade",
                    &["HAS_SHADOWS", "LOD_CROSSFADE"],
                )?,
            ])
        } else {
            None
        };
        let modules = |variant| match (&shadowed, variant) {
            (Some(shadowed), LightingVariant::Shadowed) => [&shadowed[0], &shadowed[1]],
            _ => [&plain[0], &plain[1]],
        };

        let empty_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("empty"),
                entries: &[],
            })?;

        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
        })?;

        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: &empty_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_gbuffer_pipeline")?;
        let transparent_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: bind_groups.get_layout(layouts.lighting.layout(forward_lighting))?,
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
        let scene_color_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("pbr_scene_color_bgl"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX
                            | acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;
        let transmissive_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: &scene_color_bg_layout,
            scene: bind_groups.get_layout(layouts.lighting.layout(transmissive_lighting))?,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_forward_transmissive_pipeline")?;

        let vertex_layout = SurfaceVertex::layout();
        let make = |label: &str,
                    layout: &acacia_gpu::api::PipelineLayout,
                    module: &acacia_gpu::api::ShaderModule,
                    entry_point: &str,
                    targets: &[Option<acacia_gpu::api::ColorTargetState>],
                    depth: (bool, acacia_gpu::api::CompareFunction),
                    cull_mode: Option<acacia_gpu::api::Face>| {
            gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: acacia_gpu::api::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: Some(acacia_gpu::api::FragmentState {
                    module,
                    entry_point: Some(entry_point),
                    targets,
                    compilation_options: Default::default(),
                }),
                primitive: acacia_gpu::api::PrimitiveState {
                    topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                    front_face: acacia_gpu::api::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(depth.0),
                    depth_compare: Some(depth.1),
                    stencil: acacia_gpu::api::StencilState::default(),
                    bias: acacia_gpu::api::DepthBiasState::default(),
                }),
                multisample: acacia_gpu::api::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        // Each family in its four variants: back-face culled and
        // double-sided, each without and with `LOD_CROSSFADE`. `depth` is
        // whether it writes the depth, and the test.
        let family = |label: &str,
                      layout: &acacia_gpu::api::PipelineLayout,
                      [module, crossfade]: [&acacia_gpu::api::ShaderModule; 2],
                      entry_point: &str,
                      targets: &[Option<acacia_gpu::api::ColorTargetState>],
                      depth: (bool, acacia_gpu::api::CompareFunction)| {
            let back = Some(acacia_gpu::api::Face::Back);
            let variant = |suffix: &str, module, cull_mode| {
                let label = format!("{label}{suffix}");
                make(
                    &label,
                    layout,
                    module,
                    entry_point,
                    targets,
                    depth,
                    cull_mode,
                )
            };
            Ok::<_, acacia_gpu::GpuError>([
                variant("", module, back)?,
                variant("_crossfade", crossfade, back)?,
                variant("_double_sided", module, None)?,
                variant("_crossfade_double_sided", crossfade, None)?,
            ])
        };
        let color = |format, blend, write_mask| {
            Some(acacia_gpu::api::ColorTargetState {
                format,
                blend,
                write_mask,
            })
        };
        let all = acacia_gpu::api::ColorWrites::ALL;
        // albedo, normal, metallic-roughness, emissive, model
        let gbuffer_targets = [
            color(acacia_gpu::api::TextureFormat::Rgba8Unorm, None, all),
            color(acacia_gpu::api::TextureFormat::Rgba16Float, None, all),
            color(acacia_gpu::api::TextureFormat::Rg8Unorm, None, all),
            color(acacia_gpu::api::TextureFormat::Rgba16Float, None, all),
            color(acacia_gpu::api::TextureFormat::Rgba8Uint, None, all),
        ];
        let blended = [color(
            hdr_format,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            all,
        )];
        // Forward-opaque and transmissive composite over the deferred `hdr`:
        // no blending, depth-test + depth-write on, and alpha masked out so
        // the deferred pass's `hdr.a` (1.0) survives. Transmissive surfaces
        // are opaque geometry for depth (glass, not alpha blending), so they
        // occlude later passes exactly like forward-opaque draws. Extension
        // lobes are uniform-flag-driven, not new pipeline permutations.
        let composite = [color(hdr_format, None, acacia_gpu::api::ColorWrites::COLOR)];
        // normal, metallic-roughness, as the G-buffer lays them out
        let depth_normal_targets = [
            color(acacia_gpu::api::TextureFormat::Rgba16Float, None, all),
            color(acacia_gpu::api::TextureFormat::Rg8Unorm, None, all),
        ];
        let less = acacia_gpu::api::CompareFunction::Less;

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
            modules(forward_lighting),
            "fs_forward_main",
            &blended,
            (false, less),
        )?;
        // Equal passes, for the geometry the depth-normal prepass drew first.
        let [forward, forward_fade, forward_two_sided, forward_fade_two_sided] = family(
            "pbr_forward_opaque",
            &transparent_pipeline_layout,
            modules(forward_lighting),
            "fs_forward_main",
            &composite,
            (true, acacia_gpu::api::CompareFunction::LessEqual),
        )?;
        let [glass, glass_fade, glass_two_sided, glass_fade_two_sided] = family(
            "pbr_forward_transmissive",
            &transmissive_pipeline_layout,
            modules(transmissive_lighting),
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

        let storage_package = crate::shader_package::variant(
            shaders,
            "pbr_gbuffer",
            BTreeSet::from(["STORAGE_INSTANCES".to_string()]),
        )?;
        let storage_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("pbr_static_instances"),
                package: &storage_package,
            })?;
        let static_pipelines = [
            make_opaque("pbr_static_gbuffer", &storage_module, cull_back)?,
            make_opaque("pbr_static_gbuffer_double_sided", &storage_module, None)?,
            make_forward_opaque("pbr_static_forward", &storage_module, cull_back)?,
            make_forward_opaque("pbr_static_forward_double_sided", &storage_module, None)?,
        ];

        Ok(Self {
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
            lighting: layouts.lighting,
            forward_lighting,
            transmissive_lighting,
            model_bg_layout: layouts.model_bg_layout,
            material_bg_layout,
            scene_color_bg_layout,
            empty_bg,
            target,
        })
    }

    /// Return the opaque (gbuffer) pipeline for a draw. `crossfade` selects the
    /// `LOD_CROSSFADE` shader variant; `double_sided` selects the cull-disabled
    /// variant so back faces of double-sided materials are rasterized.
    pub fn opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.opaque_pipeline,
            (true, false) => &self.opaque_pipeline_crossfade,
            (false, true) => &self.opaque_pipeline_double_sided,
            (true, true) => &self.opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the transparent (forward) pipeline. See [`Self::opaque_pipeline`]
    /// for the `crossfade` / `double_sided` flag semantics.
    pub fn transparent_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.transparent_pipeline,
            (true, false) => &self.transparent_pipeline_crossfade,
            (false, true) => &self.transparent_pipeline_double_sided,
            (true, true) => &self.transparent_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-opaque pipeline for an extension-lobe PBR draw. See
    /// [`Self::opaque_pipeline`] for the `crossfade` / `double_sided` flag
    /// semantics.
    pub fn forward_opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_opaque_pipeline,
            (true, false) => &self.forward_opaque_pipeline_crossfade,
            (false, true) => &self.forward_opaque_pipeline_double_sided,
            (true, true) => &self.forward_opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-transmissive pipeline for a transmission-lobe PBR
    /// draw. See [`Self::opaque_pipeline`] for the `crossfade` /
    /// `double_sided` flag semantics.
    pub fn forward_transmissive_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_transmissive_pipeline,
            (true, false) => &self.forward_transmissive_pipeline_crossfade,
            (false, true) => &self.forward_transmissive_pipeline_double_sided,
            (true, true) => &self.forward_transmissive_pipeline_crossfade_double_sided,
        }
    }

    /// Return the depth-normal prepass pipeline for a draw. See
    /// [`Self::opaque_pipeline`] for the `crossfade` / `double_sided` flag
    /// semantics.
    pub(crate) fn depth_normal_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        &self.depth_normal_pipelines[usize::from(crossfade) + 2 * usize::from(double_sided)]
    }
}

#[path = "pipeline_selection.rs"]
mod selection;
