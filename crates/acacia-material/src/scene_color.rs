//! Opaque scene-color snapshot for the forward transmissive pass.
//!
//! Transmission (KHR_materials_transmission) is glass, not alpha blending:
//! a transmissive surface needs to sample what the opaque scene looks like
//! behind it, blurred by its roughness. After every opaque contributor has
//! written `hdr` (deferred lighting, forward opaque PBR, skybox), the
//! `scene_color_copy` compute pass snapshots `hdr` into a self-managed
//! mip-pyramided texture ([`SceneColorTarget`]) using the same
//! copy-then-box-downsample idiom as the bloom and HiZ pyramids. The
//! `forward_transmissive` render pass then binds the pyramid at group 5 and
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
use wgpu::util::DeviceExt;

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
const SCENE_COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Number of pyramid levels for a given snapshot size: the natural full chain,
/// capped at [`SCENE_COLOR_MAX_MIPS`].
fn scene_color_mip_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height).max(1);
    let natural = 32 - max_dim.leading_zeros();
    natural.min(SCENE_COLOR_MAX_MIPS)
}

/// GPU-side uniform matching `SceneColorParams` in `shaders/pbr/gbuffer.wgsl`
/// (group 5, binding 2). Padded to 16 bytes.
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
    texture: wgpu::Texture,
    /// One single-mip view per level, used both as the sampled source of the
    /// next level's downsample and as the storage destination of its own.
    mip_views: Vec<wgpu::TextureView>,
    /// Whole-chain view sampled by the transmissive fragment shader.
    #[allow(dead_code)]
    full_view: wgpu::TextureView,
    /// Trilinear clamp sampler for the fragment side (mip interpolation gives
    /// smooth roughness-driven blur).
    #[allow(dead_code)]
    sampler: wgpu::Sampler,
    /// Shared layout of the copy/downsample bind groups (binding 0 sampled
    /// source, binding 1 storage destination).
    build_bg_layout: wgpu::BindGroupLayout,
    /// `cs_copy`: seeds mip 0 from the graph's hdr texture.
    copy_pipeline: wgpu::ComputePipeline,
    /// `cs_down`: 2x2 box average of mip i-1 into mip i.
    down_pipeline: wgpu::ComputePipeline,
    /// Pre-created downsample bind groups, one per destination level 1..mips.
    /// Both sides are views of the self-owned texture, so unlike the mip-0
    /// seed group they never go stale.
    down_bind_groups: Vec<wgpu::BindGroup>,
    /// `SceneColorParams` uniform (mip_max). Kept alive for the bind group.
    #[allow(dead_code)]
    params_buffer: wgpu::Buffer,
    /// Group-5 bind group for the forward transmissive pipeline: full-chain
    /// view + trilinear sampler + params uniform.
    pub fragment_bind_group: wgpu::BindGroup,
}

impl Resource for SceneColorTarget {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SceneColorTarget {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SceneColorTarget {}

impl SceneColorTarget {
    /// Create the pyramid texture, its build pipelines, and all cacheable
    /// bind groups. `scene_color_bg_layout` is
    /// [`PbrPipelineRes::scene_color_bg_layout`] (group 5 of the transmissive
    /// pipeline); taking it as a parameter keeps this constructible in GPU
    /// tests without the full pipeline resource.
    pub fn new(
        gpu: &GpuDevice,
        scene_color_bg_layout: &wgpu::BindGroupLayout,
        width: u32,
        height: u32,
    ) -> Self {
        let device = gpu.device();
        let width = width.max(1);
        let height = height.max(1);
        let mip_count = scene_color_mip_count(width, height);

        // COPY_SRC is included for test readback and debug capture; it does
        // not affect how the pyramid is built or sampled.
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene_color_pyramid"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_COLOR_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let mip_views: Vec<wgpu::TextureView> = (0..mip_count)
            .map(|mip| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("scene_color_mip"),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let full_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("scene_color_full"),
            ..Default::default()
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene_color_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let build_bg_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene_color_build_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: SCENE_COLOR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene_color_build_layout"),
            bind_group_layouts: &[&build_bg_layout],
            immediate_size: 0,
        });
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene_color_build_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/scene_color.wgsl")).into(),
            ),
        });
        let copy_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("scene_color_copy"),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_copy"),
            compilation_options: Default::default(),
            cache: None,
        });
        let down_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("scene_color_down"),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_down"),
            compilation_options: Default::default(),
            cache: None,
        });

        let down_bind_groups: Vec<wgpu::BindGroup> = (1..mip_count as usize)
            .map(|mip| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("scene_color_down_bg"),
                    layout: &build_bg_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mip_views[mip - 1]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&mip_views[mip]),
                        },
                    ],
                })
            })
            .collect();

        let params = SceneColorParamsGpu {
            mip_max: mip_count.saturating_sub(1) as f32,
            _pad: [0.0; 3],
        };
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene_color_params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let fragment_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_color_fragment_bg"),
            layout: scene_color_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&full_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });

        Self {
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
        }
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
        device: &wgpu::Device,
        pass: &mut wgpu::ComputePass<'_>,
        hdr_view: &wgpu::TextureView,
    ) {
        // The mip-0 seed group is the one non-cacheable bind group: the
        // graph's hdr texture handle changes between frames.
        let mip0_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_color_copy_bg"),
            layout: &self.build_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.mip_views[0]),
                },
            ],
        });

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
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let target = {
        let pipeline_res = world.get_resource::<PbrPipelineRes>().unwrap();
        SceneColorTarget::new(&gpu, &pipeline_res.scene_color_bg_layout, width, height)
    };
    world.insert_resource(gpu);
    world.insert_resource(target);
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
            b.write_buffer(SCENE_COLOR_READY, wgpu::BufferUsages::STORAGE, 4);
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

                let device = res.gpu.device();
                let pass = ctx.wgpu_pass();
                target.record_build(device, pass, hdr_view);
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
mod tests {
    use super::*;

    #[test]
    fn mip_count_follows_natural_chain_up_to_cap() {
        assert_eq!(scene_color_mip_count(1, 1), 1);
        assert_eq!(scene_color_mip_count(2, 2), 2);
        assert_eq!(scene_color_mip_count(8, 8), 4);
        assert_eq!(scene_color_mip_count(16, 8), 5);
        assert_eq!(scene_color_mip_count(32, 32), 6);
        // Capped at SCENE_COLOR_MAX_MIPS for real viewport sizes.
        assert_eq!(scene_color_mip_count(1920, 1080), SCENE_COLOR_MAX_MIPS);
        assert_eq!(scene_color_mip_count(0, 0), 1);
    }

    #[test]
    fn copy_feature_slots() {
        let feature = SceneColorCopyFeature;
        assert_eq!(feature.id(), "acacia::scene_color_copy");
        assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
        assert_eq!(
            feature.produces(),
            vec![PipelineSlot::Buffer(SCENE_COLOR_READY.into())]
        );
    }

    #[test]
    fn params_layout_is_16_bytes() {
        assert_eq!(std::mem::size_of::<SceneColorParamsGpu>(), 16);
    }

    /// GPU proof of the pyramid build: seed an 8x8 source with alternating
    /// 1.0/0.0 columns in R, run cs_copy + cs_down through a real compute
    /// pass, and read back the levels. Mip 0 must reproduce the source
    /// exactly; every 2x2 box at level 1+ averages two ones and two zeros,
    /// so all coarser levels must be exactly 0.5 (f16 0x3800).
    #[test]
    fn gpu_pyramid_box_averages_exactly() {
        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping scene_color pyramid test: no adapter available");
            return;
        };
        let device = gpu.device();

        const SIZE: u32 = 8;
        const ONE: u16 = 0x3C00; // f16 1.0
        const HALF: u16 = 0x3800; // f16 0.5

        // Source stands in for the graph's hdr sampled texture.
        let source = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene_color_test_src"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut texels = Vec::with_capacity((SIZE * SIZE) as usize * 4);
        for _y in 0..SIZE {
            for x in 0..SIZE {
                let r = if x % 2 == 0 { ONE } else { 0u16 };
                texels.extend_from_slice(&[r, 0, 0, ONE]);
            }
        }
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 8),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
        );
        let source_view = source.create_view(&Default::default());

        // A locally built layout matching PbrPipelineRes::scene_color_bg_layout.
        let fragment_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene_color_test_frag_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let target = SceneColorTarget::new(&gpu, &fragment_layout, SIZE, SIZE);
        assert_eq!(target.mip_count, 4, "8x8 has a natural 4-level chain");
        assert_eq!(target.down_bind_groups.len(), 3);

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("scene_color_test_build"),
                timestamp_writes: None,
            });
            target.record_build(device, &mut pass, &source_view);
        }
        gpu.submit(encoder.finish());

        // Read back each level (8 bytes per texel, rows padded to 256).
        let read_level = |level: u32| -> Vec<u16> {
            let w = (SIZE >> level).max(1);
            let h = (SIZE >> level).max(1);
            let unpadded = w * 8;
            let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene_color_test_readback"),
                size: (padded * h) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target.texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            gpu.submit(encoder.finish());
            let slice = staging.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                tx.send(result).unwrap();
            });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = slice.get_mapped_range();
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let row = &mapped[y * padded as usize..y * padded as usize + unpadded as usize];
                out.extend_from_slice(bytemuck::cast_slice::<u8, u16>(row));
            }
            out
        };

        // Mip 0 is a bit-exact copy of the source pattern.
        let mip0 = read_level(0);
        for y in 0..SIZE as usize {
            for x in 0..SIZE as usize {
                let r = mip0[(y * SIZE as usize + x) * 4];
                let expected = if x % 2 == 0 { ONE } else { 0 };
                assert_eq!(r, expected, "mip0 R at ({x},{y})");
            }
        }

        // Every coarser level box-averages two 1.0s and two 0.0s: exactly 0.5.
        for level in 1..target.mip_count {
            let data = read_level(level);
            let w = (SIZE >> level).max(1) as usize;
            let h = (SIZE >> level).max(1) as usize;
            for y in 0..h {
                for x in 0..w {
                    let r = data[(y * w + x) * 4];
                    let a = data[(y * w + x) * 4 + 3];
                    assert_eq!(r, HALF, "mip{level} R at ({x},{y}) must be exactly 0.5");
                    assert_eq!(a, ONE, "mip{level} A at ({x},{y}) must stay 1.0");
                }
            }
        }
        eprintln!(
            "scene_color pyramid: mip0 bit-exact copy verified, mips 1..{} exact 0.5 box averages",
            target.mip_count
        );
    }
}
