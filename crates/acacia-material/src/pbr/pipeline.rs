use super::*;
use crate::lighting_group::{LightingLayouts, LightingVariant};
use crate::retarget::PipelineTarget;
use acacia_gpu::pipeline_cache::RenderPipelineRequest;
use acacia_shader::{ShaderError, ShaderLibrary};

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
    pub instances: bool,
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
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub media_camera_bg_layout: BindGroupLayoutHandle,
    pub lighting: LightingLayouts,
    /// The lighting group the forward-opaque and transparent pipelines bind.
    pub forward_lighting: LightingVariant,
    pub opaque_lighting: LightingVariant,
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
    static_pipelines: [RenderPipelineRequest; 6],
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
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            material_bg_layout,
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
        let forward_lighting = layouts.lighting.variant(gpu, 10, false);
        let opaque_lighting = layouts.lighting.variant(gpu, 10, true);
        let transmissive_lighting = layouts.lighting.variant(gpu, 11, false);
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

        let opaque_module = |label, crossfade, storage| {
            let mut defines = Vec::new();
            if opaque_lighting.shadowed() {
                defines.push("HAS_SHADOWS");
            }
            if opaque_lighting.reflections() {
                defines.push("HAS_SSR");
            }
            if crossfade {
                defines.push("LOD_CROSSFADE");
            }
            if storage {
                defines.push("STORAGE_INSTANCES");
            }
            module(label, &defines)
        };
        let reflected_modules = if opaque_lighting.reflections() {
            Some([
                opaque_module("pbr_opaque_ssr", false, false)?,
                opaque_module("pbr_opaque_ssr_crossfade", true, false)?,
            ])
        } else {
            None
        };
        let opaque_modules = reflected_modules.as_ref().map_or_else(
            || modules(opaque_lighting),
            |modules| [&modules[0], &modules[1]],
        );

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
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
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
        ];
        scene_color_entries.extend(crate::vertex_media::entries().into_iter().skip(1));
        let scene_color_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("pbr_scene_color_bgl"),
                entries: &scene_color_entries,
            })?;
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

        let vertex_layout = SurfaceVertex::layout();
        let make = |label: &str,
                    layout: &acacia_gpu::api::PipelineLayout,
                    module: &acacia_gpu::api::ShaderModule,
                    entry_point: &str,
                    targets: &[Option<acacia_gpu::api::ColorTargetState>],
                    depth: (bool, acacia_gpu::api::CompareFunction),
                    cull_mode: Option<acacia_gpu::api::Face>| {
            RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: acacia_gpu::api::VertexState {
                    module,
                    entry_point: Some(if !depth.0 || entry_point == "fs_transmissive" {
                        "vs_media"
                    } else {
                        "vs_main"
                    }),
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
            color(acacia_gpu::api::TextureFormat::Rgba16Uint, None, all),
            color(acacia_gpu::api::TextureFormat::Rgba16Uint, None, all),
            color(acacia_gpu::api::TextureFormat::Rg16Uint, None, all),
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
            color(acacia_gpu::api::TextureFormat::Rgba16Uint, None, all),
            color(acacia_gpu::api::TextureFormat::Rg16Uint, None, all),
        ];
        let less = acacia_gpu::api::CompareFunction::Less;

        let [
            gbuffer,
            gbuffer_fade,
            gbuffer_two_sided,
            gbuffer_fade_two_sided,
        ] = family(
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
        let [
            forward,
            forward_fade,
            forward_two_sided,
            forward_fade_two_sided,
        ] = family(
            "pbr_forward_opaque",
            &forward_pipeline_layout,
            opaque_modules,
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

        let storage_module = module("pbr_static_instances", &["STORAGE_INSTANCES"])?;
        let storage_opaque = if opaque_lighting.shadowed() || opaque_lighting.reflections() {
            Some(opaque_module("pbr_static_instances_forward", false, true)?)
        } else {
            None
        };
        let storage_forward = storage_opaque.as_ref().unwrap_or(&storage_module);
        let back = Some(acacia_gpu::api::Face::Back);
        let static_pipelines = [
            make(
                "pbr_static_gbuffer",
                &pipeline_layout,
                &storage_module,
                "fs_main",
                &gbuffer_targets,
                (true, less),
                back,
            )?,
            make(
                "pbr_static_gbuffer_double_sided",
                &pipeline_layout,
                &storage_module,
                "fs_main",
                &gbuffer_targets,
                (true, less),
                None,
            )?,
            make(
                "pbr_static_forward",
                &forward_pipeline_layout,
                storage_forward,
                "fs_forward_main",
                &composite,
                (true, acacia_gpu::api::CompareFunction::LessEqual),
                back,
            )?,
            make(
                "pbr_static_forward_double_sided",
                &forward_pipeline_layout,
                storage_forward,
                "fs_forward_main",
                &composite,
                (true, acacia_gpu::api::CompareFunction::LessEqual),
                None,
            )?,
            make(
                "pbr_static_depth_normal",
                &pipeline_layout,
                &storage_module,
                "fs_depth_normal",
                &depth_normal_targets,
                (true, less),
                back,
            )?,
            make(
                "pbr_static_depth_normal_double_sided",
                &pipeline_layout,
                &storage_module,
                "fs_depth_normal",
                &depth_normal_targets,
                (true, less),
                None,
            )?,
        ];

        Ok(Self {
            gpu: gpu.clone(),
            static_pipelines,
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
            model_bg_layout: layouts.model_bg_layout,
            material_bg_layout,
            scene_color_bg_layout,
            empty_bg,
            target,
        })
    }
}

#[path = "pipeline_selection.rs"]
mod selection;
