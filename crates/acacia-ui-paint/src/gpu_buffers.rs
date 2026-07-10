use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_image::{Image, ImageFormat};

use crate::instance::{UiRectInstance, UiShadowInstance, UiTextInstance};
use crate::pipeline::UiPipelineRes;

const INSTANCE_SIZE: usize = 48;
/// Rect instances carry per-corner radii and per-side border widths, so they
/// are wider than the shared 48-byte text/shadow/image instance stride.
const RECT_INSTANCE_SIZE: usize = std::mem::size_of::<UiRectInstance>();
const VIEW_MATRIX_SIZE: u64 = 64;

fn block_aligned_copy_extent(format: ImageFormat, mip_w: u32, mip_h: u32) -> wgpu::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    wgpu::Extent3d {
        width: mip_w.div_ceil(block_w) * block_w,
        height: mip_h.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

fn image_wgpu_format(format: ImageFormat) -> wgpu::TextureFormat {
    match format {
        ImageFormat::Rgba8 => wgpu::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
    }
}

fn orthographic_2d(width: f32, height: f32) -> [f32; 16] {
    [
        2.0 / width,
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 / height,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -1.0,
        1.0,
        0.0,
        1.0,
    ]
}

fn screen_rect_orthographic_2d(
    [x, y, width, height]: [i32; 4],
    target_width: u32,
    target_height: u32,
    layout_size: [f32; 2],
) -> [f32; 16] {
    let target_width = target_width.max(1) as f32;
    let target_height = target_height.max(1) as f32;
    let layout_width = layout_size[0].max(1.0);
    let layout_height = layout_size[1].max(1.0);
    let x = x as f32;
    let y = y as f32;
    let width = (width as f32).max(1.0);
    let height = (height as f32).max(1.0);
    [
        2.0 * width / (layout_width * target_width),
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 * height / (layout_height * target_height),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        2.0 * x / target_width - 1.0,
        1.0 - 2.0 * y / target_height,
        0.0,
        1.0,
    ]
}

fn view_matrix_key(matrix: &[f32; 16]) -> [u32; 16] {
    matrix.map(f32::to_bits)
}

fn cache_bytes_changed(cache: &mut Vec<u8>, bytes: &[u8]) -> bool {
    if cache.as_slice() == bytes {
        return false;
    }
    cache.clear();
    cache.extend_from_slice(bytes);
    true
}

pub struct ImageTextureEntry {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub bind_group: wgpu::BindGroup,
}

pub struct UiGpuBuffers {
    pub view_buffer: Option<wgpu::Buffer>,
    pub rect_buffer: Option<wgpu::Buffer>,
    pub text_buffer: Option<wgpu::Buffer>,
    pub shadow_buffer: Option<wgpu::Buffer>,
    pub image_buffer: Option<wgpu::Buffer>,

    pub atlas_texture: Option<wgpu::Texture>,
    pub atlas_view: Option<wgpu::TextureView>,
    pub atlas_size: (u32, u32),

    pub rect_bg: Option<wgpu::BindGroup>,
    pub text_bg: Option<wgpu::BindGroup>,
    pub text_atlas_bg: Option<wgpu::BindGroup>,
    pub shadow_bg: Option<wgpu::BindGroup>,
    pub image_bg: Option<wgpu::BindGroup>,
    /// Per-surface-key bind groups for per-frame image surfaces (e.g. several
    /// `<Video>` elements), so each can sample its own texture. Keyed by the
    /// `video:<n>` surface key; static background images use `image_textures`.
    pub image_bind_groups: HashMap<u32, wgpu::BindGroup>,

    pub rect_capacity: usize,
    pub text_capacity: usize,
    pub shadow_capacity: usize,
    pub image_capacity: usize,
    pub view_capacity: usize,
    pub view_stride: u32,

    pub image_textures: HashMap<String, ImageTextureEntry>,

    /// Persistent textures for per-frame-updated background images (e.g. video),
    /// keyed by texture key. Reused across frames; a texture is reallocated only
    /// when its dimensions change.
    pub video_surfaces: HashMap<u32, (wgpu::Texture, wgpu::TextureView)>,

    upload_cache: Mutex<UiUploadCache>,
}

#[derive(Default)]
struct UiUploadCache {
    view_matrices: HashMap<usize, [u32; 16]>,
    rect_bytes: Vec<u8>,
    text_bytes: Vec<u8>,
    shadow_bytes: Vec<u8>,
    image_bytes: Vec<u8>,
}

impl UiUploadCache {
    fn clear(&mut self) {
        self.view_matrices.clear();
        self.rect_bytes.clear();
        self.text_bytes.clear();
        self.shadow_bytes.clear();
        self.image_bytes.clear();
    }
}

impl Resource for UiGpuBuffers {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for UiGpuBuffers {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for UiGpuBuffers {}

impl UiGpuBuffers {
    pub fn new() -> Self {
        Self {
            view_buffer: None,
            rect_buffer: None,
            text_buffer: None,
            shadow_buffer: None,
            image_buffer: None,
            atlas_texture: None,
            atlas_view: None,
            atlas_size: (0, 0),
            rect_bg: None,
            text_bg: None,
            text_atlas_bg: None,
            shadow_bg: None,
            image_bg: None,
            image_bind_groups: HashMap::new(),
            rect_capacity: 0,
            text_capacity: 0,
            shadow_capacity: 0,
            image_capacity: 0,
            view_capacity: 0,
            view_stride: 0,
            image_textures: HashMap::new(),
            video_surfaces: HashMap::new(),
            upload_cache: Mutex::new(UiUploadCache::default()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ensure_buffers(
        &mut self,
        device: &wgpu::Device,
        view_matrix_count: usize,
        rect_count: usize,
        text_count: usize,
        shadow_count: usize,
        image_count: usize,
        pipeline_res: &UiPipelineRes,
    ) -> bool {
        let mut changed = false;

        let needed_view = view_matrix_count.max(1);
        if self.view_buffer.is_none()
            || self.view_stride != pipeline_res.view_matrix_stride
            || needed_view > self.view_capacity
        {
            let capacity = needed_view.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.view_matrix_stride);
            self.view_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_view_buffer"),
                size: size.max(VIEW_MATRIX_SIZE),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.view_capacity = capacity;
            self.view_stride = pipeline_res.view_matrix_stride;
            changed = true;
        }

        let needed_rect = rect_count.max(1);
        if needed_rect > self.rect_capacity {
            let capacity = needed_rect.next_power_of_two();
            self.rect_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_rect_buffer"),
                size: (capacity * RECT_INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.rect_capacity = capacity;
            changed = true;
        }

        let needed_text = text_count.max(1);
        if needed_text > self.text_capacity {
            let capacity = needed_text.next_power_of_two();
            self.text_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_text_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.text_capacity = capacity;
            changed = true;
        }

        let needed_shadow = shadow_count.max(1);
        if needed_shadow > self.shadow_capacity {
            let capacity = needed_shadow.next_power_of_two();
            self.shadow_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_shadow_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.shadow_capacity = capacity;
            changed = true;
        }

        let needed_image = image_count.max(1);
        if needed_image > self.image_capacity {
            let capacity = needed_image.next_power_of_two();
            self.image_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_image_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.image_capacity = capacity;
            changed = true;
        }

        if changed {
            self.upload_cache
                .lock()
                .expect("ui upload cache poisoned")
                .clear();
            self.rebuild_rect_bind_group(device, pipeline_res);
            self.rebuild_text_bind_group(device, pipeline_res);
            self.rebuild_shadow_bind_group(device, pipeline_res);
            self.rebuild_image_bind_group(device, pipeline_res);
        }

        changed
    }

    pub fn ensure_atlas(
        &mut self,
        device: &wgpu::Device,
        atlas_width: u32,
        atlas_height: u32,
        pipeline_res: &UiPipelineRes,
    ) -> bool {
        if atlas_width == 0 || atlas_height == 0 {
            return false;
        }

        if self.atlas_size == (atlas_width, atlas_height) && self.atlas_texture.is_some() {
            return false;
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_glyph_atlas"),
            size: wgpu::Extent3d {
                width: atlas_width,
                height: atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.atlas_texture = Some(texture);
        self.atlas_view = Some(view);
        self.atlas_size = (atlas_width, atlas_height);

        self.rebuild_text_atlas_bind_group(device, pipeline_res);

        true
    }

    pub fn rebuild_rect_bind_group(&mut self, device: &wgpu::Device, pipeline_res: &UiPipelineRes) {
        let (Some(view_buf), Some(rect_buf)) = (&self.view_buffer, &self.rect_buffer) else {
            return;
        };

        self.rect_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_rect_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: rect_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_text_bind_group(&mut self, device: &wgpu::Device, pipeline_res: &UiPipelineRes) {
        let (Some(view_buf), Some(text_buf)) = (&self.view_buffer, &self.text_buffer) else {
            return;
        };

        self.text_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_text_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: text_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_shadow_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let (Some(view_buf), Some(shadow_buf)) = (&self.view_buffer, &self.shadow_buffer) else {
            return;
        };

        self.shadow_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_shadow_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: shadow_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_text_atlas_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let Some(atlas_view) = &self.atlas_view else {
            return;
        };

        self.text_atlas_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_text_atlas_bg"),
            layout: &pipeline_res.text_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipeline_res.sampler),
                },
            ],
        }));
    }

    pub fn rebuild_image_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let (Some(view_buf), Some(image_buf)) = (&self.view_buffer, &self.image_buffer) else {
            return;
        };

        self.image_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_image_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: image_buf.as_entire_binding(),
                },
            ],
        }));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_image_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        path: &str,
        data: &[u8],
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 || data.is_empty() {
            return;
        }

        let image = Image {
            width,
            height,
            format: ImageFormat::Rgba8,
            data: data.to_vec(),
            mips: Vec::new(),
        };
        self.load_image_asset_texture(device, queue, pipeline_res, path, &image);
    }

    pub fn load_image_asset_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        key: &str,
        image: &Image,
    ) {
        if !image.is_data_complete() {
            return;
        }

        let texture_format = image_wgpu_format(image.format);
        if !device
            .features()
            .contains(texture_format.required_features())
        {
            return;
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_bg_image"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for level in 0..image.mip_count() {
            let Some(mip) = image.mip_level(level) else {
                return;
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                mip.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                block_aligned_copy_extent(image.format, mip.width, mip.height),
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_image_texture_bg"),
            layout: &pipeline_res.text_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipeline_res.sampler),
                },
            ],
        });

        self.image_textures.insert(
            key.to_string(),
            ImageTextureEntry {
                texture,
                view,
                bind_group,
            },
        );
    }

    pub fn ensure_image_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        key: &str,
        image: &Image,
    ) -> bool {
        if self.image_textures.contains_key(key) {
            return true;
        }
        if !image.is_data_complete() {
            return false;
        }

        self.load_image_asset_texture(device, queue, pipeline_res, key, image);
        self.image_textures.contains_key(key)
    }

    /// Resolve the image bind group for a draw-list `image_key`.
    ///
    /// Static background images are stored in `image_textures` keyed by path.
    /// A `<Video>` surface uses a `video:<n>` sentinel (see `video_surfaces`),
    /// in which case its per-frame texture is looked up in `image_bind_groups`
    /// by the parsed surface key.
    pub fn image_bind_group(&self, key: &str) -> Option<&wgpu::BindGroup> {
        if let Some(surface_key) = key
            .strip_prefix("video:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            return self.image_bind_groups.get(&surface_key);
        }
        self.image_textures.get(key).map(|entry| &entry.bind_group)
    }

    /// Upload raw RGBA8 pixels into the image slot identified by `key`, reusing
    /// a persistent GPU texture across frames.
    ///
    /// Each `key` owns its own texture, so multiple image nodes (e.g. several
    /// `<Video>` elements) can be presented in the same frame. The texture is
    /// allocated once per key and only reallocated when its dimensions change,
    /// so this is safe to call every frame. The texture is `Rgba8UnormSrgb`, so
    /// callers should provide sRGB-encoded bytes (as decoders typically do).
    pub fn upload_surface_rgba(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        key: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        if width == 0 || height == 0 || rgba.len() != (width as usize * height as usize * 4) {
            return;
        }

        let need_alloc = match self.video_surfaces.get(&key) {
            Some((texture, _)) => texture.width() != width || texture.height() != height,
            None => true,
        };

        if need_alloc {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ui_video_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

            self.image_bind_groups.insert(
                key,
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ui_image_atlas_bg_video"),
                    layout: &pipeline_res.text_bg_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&pipeline_res.sampler),
                        },
                    ],
                }),
            );

            self.video_surfaces.insert(key, (texture, view));
        }

        if let Some((texture, _)) = self.video_surfaces.get(&key) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Drop video surface textures and bind groups whose key is no longer live
    /// (e.g. a `<Video>` node was removed), preventing per-key leaks. Key 0
    /// (static background images) is always retained.
    pub fn clear_unused_surfaces(&mut self, live_keys: &HashSet<u32>) {
        self.video_surfaces.retain(|k, _| live_keys.contains(k));
        self.image_bind_groups.retain(|k, _| live_keys.contains(k));
    }

    pub fn view_dynamic_offset(&self, index: usize) -> u32 {
        (index as u64 * u64::from(self.view_stride)) as u32
    }

    pub fn upload_view_matrix_at(&self, queue: &wgpu::Queue, index: usize, matrix: &[f32; 16]) {
        let Some(buf) = &self.view_buffer else {
            return;
        };
        let key = view_matrix_key(matrix);
        {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            if cache.view_matrices.get(&index) == Some(&key) {
                return;
            }
            cache.view_matrices.insert(index, key);
        }
        queue.write_buffer(
            buf,
            u64::from(self.view_dynamic_offset(index)),
            bytemuck::cast_slice(matrix),
        );
    }

    pub fn upload_view_matrix(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let mat = orthographic_2d(width, height);
        self.upload_view_matrix_at(queue, 0, &mat);
    }

    pub fn upload_orthographic_view_matrix_at(
        &self,
        queue: &wgpu::Queue,
        index: usize,
        width: f32,
        height: f32,
    ) {
        let mat = orthographic_2d(width.max(1.0), height.max(1.0));
        self.upload_view_matrix_at(queue, index, &mat);
    }

    pub fn upload_screen_rect_view_matrix_at(
        &self,
        queue: &wgpu::Queue,
        index: usize,
        rect: [i32; 4],
        target_width: u32,
        target_height: u32,
        layout_size: [f32; 2],
    ) {
        let mat = screen_rect_orthographic_2d(rect, target_width, target_height, layout_size);
        self.upload_view_matrix_at(queue, index, &mat);
    }

    pub fn upload_rect_instances(&self, queue: &wgpu::Queue, instances: &[UiRectInstance]) {
        let Some(buf) = &self.rect_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.rect_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_shadow_instances(&self, queue: &wgpu::Queue, instances: &[UiShadowInstance]) {
        let Some(buf) = &self.shadow_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.shadow_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_text_instances(&self, queue: &wgpu::Queue, instances: &[UiTextInstance]) {
        let Some(buf) = &self.text_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.text_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_image_instances(&self, queue: &wgpu::Queue, instances: &[UiTextInstance]) {
        let Some(buf) = &self.image_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.image_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_atlas(&self, queue: &wgpu::Queue, data: &[u8], width: u32, height: u32) {
        let Some(tex) = &self.atlas_texture else {
            return;
        };
        if data.is_empty() || width == 0 || height == 0 {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
}

impl Default for UiGpuBuffers {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_matrix_key_tracks_bitwise_matrix_changes() {
        let first = orthographic_2d(800.0, 600.0);
        let same = orthographic_2d(800.0, 600.0);
        let resized = orthographic_2d(1024.0, 600.0);

        assert_eq!(view_matrix_key(&first), view_matrix_key(&same));
        assert_ne!(view_matrix_key(&first), view_matrix_key(&resized));
    }

    #[test]
    fn cache_bytes_changed_skips_identical_payloads() {
        let mut cache = Vec::new();
        assert!(cache_bytes_changed(&mut cache, &[1, 2, 3]));
        assert!(!cache_bytes_changed(&mut cache, &[1, 2, 3]));
        assert!(cache_bytes_changed(&mut cache, &[1, 2, 4]));
        assert_eq!(cache, vec![1, 2, 4]);
    }
}
