//! Opaque scene-color snapshot for the forward transmissive pass.
//!
//! Transmission (KHR_materials_transmission) is glass, not alpha blending:
//! a transmissive surface needs to sample what the opaque scene looks like
//! behind it, blurred by its roughness. After every opaque contributor has
//! written `hdr` (deferred lighting, forward opaque PBR, skybox), the
//! `scene_color_copy` compute pass snapshots `hdr` into a self-managed
//! mip-pyramided texture ([`SceneColorTarget`]) using the same
//! copy-then-box-downsample idiom as the bloom and HiZ pyramids. The
//! `forward_transmissive` render pass then binds the pyramid at group 4 and
//! shades refraction from it.
//!
//! Single snapshot, no recursion: transmissive surfaces see the opaque world
//! but not each other (the accepted standard cut; Bevy's default transmission
//! does the same).
//!
//! The snapshot texture is self-managed rather than graph-allocated because
//! graph-allocated sampled textures are always single-mip; the roughness-to-
//! mip lookup needs a real mip chain. Unlike the HiZ builder (which rebuilds
//! its pipelines every frame), everything reusable here - pipelines, layouts,
//! per-mip views, the downsample bind groups, the fragment bind group - is
//! cached on the resource; only the mip-0 seed bind group is per-frame,
//! because the graph's `hdr` texture handle changes between frames.

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::FrameTarget;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::draw::DrawLists;
use crate::pbr::PbrPipelineRes;

/// Mip cap for the scene-color pyramid. Six levels mirror the IBL prefilter
/// chain (`PREFILTER_MIP_COUNT`): the roughest transmission reads a 1/32-
/// resolution level, which is plenty of blur while keeping the downsample
/// dispatch count fixed and small.
pub const SCENE_COLOR_MAX_MIPS: u32 = 6;

/// Snapshot pyramid storage format. Fixed (rather than following the target's
/// `hdr_format`) because the WGSL downsample declares its storage texture as
/// `rgba16float`, which is a compile-time format. `cs_copy` reads the graph's
/// hdr texture through a float sampled binding, so any float hdr format still
/// seeds the pyramid correctly.
const SCENE_COLOR_FORMAT: acacia_gpu::api::TextureFormat =
    acacia_gpu::api::TextureFormat::Rgba16Float;

/// Number of pyramid levels for a given snapshot size: the natural full chain,
/// capped at [`SCENE_COLOR_MAX_MIPS`].
fn scene_color_mip_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height).max(1);
    let natural = 32 - max_dim.leading_zeros();
    natural.min(SCENE_COLOR_MAX_MIPS)
}

/// GPU-side uniform matching `SceneColorParams` in `shaders/pbr/gbuffer.wgsl`
/// (group 4, binding 2). Padded to 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SceneColorParamsGpu {
    mip_max: f32,
    _pad: [f32; 3],
}

/// The mip-pyramided opaque scene-color snapshot and everything needed to
/// rebuild and bind it each frame.
///
/// Created (and recreated on viewport resize) by
/// [`prepare_scene_color_target`], and only once a frame actually has
/// transmissive draws, so scenes without glass never pay the pyramid's
/// memory. Written by [`SceneColorCopyFeature`], sampled by the
/// `forward_transmissive` pass through [`Self::fragment_bind_group`].
pub struct SceneColorTarget {
    /// Snapshot width in pixels (mip 0).
    pub width: u32,
    /// Snapshot height in pixels (mip 0).
    pub height: u32,
    /// Number of pyramid levels actually allocated.
    pub mip_count: u32,
    /// The pyramid texture. Kept for debugging/readback; the views below hold
    /// their own references.
    #[allow(dead_code)]
    texture: acacia_gpu::api::Texture,
    /// One single-mip view per level, used both as the sampled source of the
    /// next level's downsample and as the storage destination of its own.
    mip_views: Vec<acacia_gpu::api::TextureView>,
    /// Whole-chain view sampled by the transmissive fragment shader.
    #[allow(dead_code)]
    full_view: acacia_gpu::api::TextureView,
    /// Trilinear clamp sampler for the fragment side (mip interpolation gives
    /// smooth roughness-driven blur).
    #[allow(dead_code)]
    sampler: acacia_gpu::api::Sampler,
    /// Shared layout of the copy/downsample bind groups (binding 0 sampled
    /// source, binding 1 storage destination).
    build_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// `cs_copy`: seeds mip 0 from the graph's hdr texture.
    copy_pipeline: acacia_gpu::api::ComputePipeline,
    /// `cs_down`: 2x2 box average of mip i-1 into mip i.
    down_pipeline: acacia_gpu::api::ComputePipeline,
    /// Pre-created downsample bind groups, one per destination level 1..mips.
    /// Both sides are views of the self-owned texture, so unlike the mip-0
    /// seed group they never go stale.
    down_bind_groups: Vec<acacia_gpu::api::BindGroup>,
    /// `SceneColorParams` uniform (mip_max). Kept alive for the bind group.
    #[allow(dead_code)]
    params_buffer: acacia_gpu::api::Buffer,
    /// Group-4 bind group for the forward transmissive pipeline: full-chain
    /// view + trilinear sampler + params uniform.
    pub fragment_bind_group: acacia_gpu::api::BindGroup,
}

impl Resource for SceneColorTarget {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SceneColorTarget {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SceneColorTarget {}

impl SceneColorTarget {
    /// Create the pyramid texture, its build pipelines, and all cacheable
    /// bind groups. `scene_color_bg_layout` is
    /// [`PbrPipelineRes::scene_color_bg_layout`] (group 4 of the transmissive
    /// pipeline); taking it as a parameter keeps this constructible in GPU
    /// tests without the full pipeline resource.
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        scene_color_bg_layout: &acacia_gpu::api::BindGroupLayout,
        width: u32,
        height: u32,
    ) -> Result<Self, ShaderError> {
        let device = gpu;
        let width = width.max(1);
        let height = height.max(1);
        let mip_count = scene_color_mip_count(width, height);

        // COPY_SRC is included for test readback and debug capture; it does
        // not affect how the pyramid is built or sampled.
        let texture = device.create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("scene_color_pyramid"),
            size: acacia_gpu::api::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
            format: SCENE_COLOR_FORMAT,
            usage: acacia_gpu::api::TextureUsages::STORAGE_BINDING
                | acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::api::TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;

        let mip_views: Vec<acacia_gpu::api::TextureView> = (0..mip_count)
            .map(|mip| {
                texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("scene_color_mip"),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let full_view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
            label: Some("scene_color_full"),
            ..Default::default()
        });

        let sampler = device.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("scene_color_sampler"),
            address_mode_u: acacia_gpu::api::AddressMode::ClampToEdge,
            address_mode_v: acacia_gpu::api::AddressMode::ClampToEdge,
            address_mode_w: acacia_gpu::api::AddressMode::ClampToEdge,
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;

        let build_bg_layout =
            device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("scene_color_build_bgl"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: false,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
                        ty: acacia_gpu::api::BindingType::StorageTexture {
                            access: acacia_gpu::api::StorageTextureAccess::WriteOnly,
                            format: SCENE_COLOR_FORMAT,
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            })?;

        let pipeline_layout =
            device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("scene_color_build_layout"),
                bind_group_layouts: &[Some(&build_bg_layout)],
                immediate_size: 0,
            })?;
        let shader_package = crate::shader_package::fixed(shaders, "scene_color")?;
        let shader_module =
            device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("scene_color_build_shader"),
                package: &shader_package,
            })?;
        let copy_pipeline =
            device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                label: Some("scene_color_copy"),
                layout: Some(&pipeline_layout),
                module: &shader_module,
                entry_point: Some("cs_copy"),
                compilation_options: Default::default(),
                cache: None,
            })?;
        let down_pipeline =
            device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                label: Some("scene_color_down"),
                layout: Some(&pipeline_layout),
                module: &shader_module,
                entry_point: Some("cs_down"),
                compilation_options: Default::default(),
                cache: None,
            })?;

        let down_bind_groups: Vec<acacia_gpu::api::BindGroup> = (1..mip_count as usize)
            .map(|mip| {
                device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("scene_color_down_bg"),
                    layout: &build_bg_layout,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: acacia_gpu::api::BindingResource::TextureView(
                                &mip_views[mip - 1],
                            ),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: acacia_gpu::api::BindingResource::TextureView(
                                &mip_views[mip],
                            ),
                        },
                    ],
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        let params = SceneColorParamsGpu {
            mip_max: mip_count.saturating_sub(1) as f32,
            _pad: [0.0; 3],
        };
        let params_buffer = device.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("scene_color_params"),
            contents: bytemuck::bytes_of(&params),
            usage: acacia_gpu::api::BufferUsages::UNIFORM,
        })?;
        let fragment_bind_group =
            device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("scene_color_fragment_bg"),
                layout: scene_color_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::TextureView(&full_view),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: acacia_gpu::api::BindingResource::Sampler(&sampler),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 2,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            })?;

        Ok(Self {
            width,
            height,
            mip_count,
            texture,
            mip_views,
            full_view,
            sampler,
            build_bg_layout,
            copy_pipeline,
            down_pipeline,
            down_bind_groups,
            params_buffer,
            fragment_bind_group,
        })
    }

    /// Record the full pyramid build (mip-0 seed from `hdr_view`, then the
    /// box-filtered chain) into `pass`. `hdr_view` must be `width` x `height`.
    ///
    /// The per-dispatch subresources are disjoint (each downsample reads one
    /// mip and writes the next); on Metal, serial dispatches in one compute
    /// pass are automatically ordered, so each level observes the previous
    /// one's writes without explicit barriers.
    pub fn record_build(
        &self,
        device: &acacia_gpu::GpuDevice,
        pass: &mut acacia_gpu::api::ComputePass<'_>,
        hdr_view: &acacia_gpu::api::TextureView,
    ) -> Result<(), acacia_gpu::GpuError> {
        // The mip-0 seed group is the one non-cacheable bind group: the
        // graph's hdr texture handle changes between frames.
        let mip0_bind_group = device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("scene_color_copy_bg"),
            layout: &self.build_bg_layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(hdr_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::TextureView(&self.mip_views[0]),
                },
            ],
        })?;

        pass.set_pipeline(&self.copy_pipeline);
        pass.set_bind_group(0, &mip0_bind_group, &[]);
        pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);

        pass.set_pipeline(&self.down_pipeline);
        for (index, bind_group) in self.down_bind_groups.iter().enumerate() {
            let level = index as u32 + 1;
            let w = (self.width >> level).max(1);
            let h = (self.height >> level).max(1);
            pass.set_bind_group(0, bind_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        Ok(())
    }
}

/// PreRender (exclusive) system that creates or resizes the
/// [`SceneColorTarget`] to match the current [`FrameTarget`].
///
/// Exclusive so it runs after `CollectDrawLists` and can gate on the frame's
/// transmissive draw list: the pyramid is only allocated once a scene
/// actually contains a transmissive material (and then kept, so toggling
/// glass on and off does not churn a multi-megabyte allocation). Headless
/// worlds (no GPU, no frame target, no PBR pipelines) skip untouched.
pub fn prepare_scene_color_target(world: &mut World) {
    let Some((width, height)) = world
        .get_resource::<FrameTarget>()
        .map(|target| (target.width, target.height))
    else {
        return;
    };
    let has_transmissive = world
        .get_resource::<DrawLists>()
        .is_some_and(|lists| !lists.transmissive.is_empty());
    let up_to_date = world
        .get_resource::<SceneColorTarget>()
        .is_some_and(|target| target.width == width && target.height == height);
    if up_to_date || !has_transmissive {
        return;
    }
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<PbrPipelineRes>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }

    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .expect("shader cache presence checked")
        .library()
        .clone();
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let target = {
        let pipeline_res = world.get_resource::<PbrPipelineRes>().unwrap();
        SceneColorTarget::new(
            &gpu,
            &shaders,
            &pipeline_res.scene_color_bg_layout,
            width,
            height,
        )
    };
    world.insert_resource(gpu);
    match target {
        Ok(target) => world.insert_resource(target),
        Err(error) => tracing::warn!("scene color target creation failed: {error}"),
    }
}

/// Compute pass that snapshots the opaque `hdr` result into the
/// [`SceneColorTarget`] pyramid.
///
/// Ordering is fully edge-driven: the `hdr` read attaches this pass after the
/// last opaque writer at registration time (the skybox), and the
/// `scene_color_ready` buffer it produces is consumed by the
/// `forward_transmissive` pass, forcing copy-before-transmissive even though
/// the transmissive pass overwrites `hdr`. The buffer is a 4-byte ordering
/// token, never actually read by a shader.
///
/// When the frame has no transmissive draws the pass records zero dispatches,
/// leaving the frame byte-identical to a graph without it.
pub struct SceneColorCopyFeature;

/// Graph resource name of the ordering token produced by
/// [`SceneColorCopyFeature`] and consumed by the forward transmissive pass.
pub const SCENE_COLOR_READY: &str = "scene_color_ready";

impl RenderFeature for SceneColorCopyFeature {
    fn id(&self) -> &'static str {
        "acacia::scene_color_copy"
    }

    fn name(&self) -> &str {
        "Scene Color Copy"
    }

    fn description(&self) -> &str {
        "Snapshots the opaque hdr result into a mip pyramid for transmissive refraction"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer(SCENE_COLOR_READY.into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        graph.add_compute_pass("scene_color_copy", |b| {
            b.read("hdr");
            b.write_buffer(SCENE_COLOR_READY, acacia_gpu::api::BufferUsages::STORAGE, 4);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    return;
                };
                if draw_lists.transmissive.is_empty() {
                    return;
                }
                let Some(target) = world.get_resource::<SceneColorTarget>() else {
                    tracing::warn!("scene_color_copy: SceneColorTarget missing");
                    return;
                };
                let Some(&hdr_id) = res.resource_names.get("hdr") else {
                    tracing::warn!("scene_color_copy: hdr resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("scene_color_copy: hdr texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("scene_color_copy: hdr texture view failed");
                    return;
                };
                // The target is sized for the world FrameTarget; a graph
                // rendering some other target (custom-sized thumbnail or
                // picking pass) skips the snapshot rather than sampling out
                // of bounds.
                let Ok(hdr_size) = res.textures.size(hdr_handle) else {
                    tracing::warn!("scene_color_copy: hdr texture size query failed");
                    return;
                };
                if hdr_size.width != target.width || hdr_size.height != target.height {
                    tracing::trace!(
                        "scene_color_copy: hdr {}x{} != target {}x{}, skipping",
                        hdr_size.width,
                        hdr_size.height,
                        target.width,
                        target.height,
                    );
                    return;
                }

                let device = res.gpu;
                let pass = ctx.pass();
                if target.record_build(device, pass, hdr_view).is_err() {
                    tracing::warn!("scene_color_copy: mip-0 bind group creation failed");
                    return;
                }
                tracing::trace!(
                    "scene_color_copy: built {} mips ({}x{})",
                    target.mip_count,
                    target.width,
                    target.height,
                );
            });
        });
    }
}

#[cfg(test)]
#[path = "tests/scene_color/mod.rs"]
mod tests;
