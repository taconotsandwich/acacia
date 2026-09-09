use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

use acacia_gpu::api::{
    BufferInitDescriptor, CommandEncoderDescriptor, RenderPassColorAttachment,
    RenderPassDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture,
};
use acacia_gpu::{
    read_texture_rgba8, BufferUsages, Color, Extent3d, GpuDevice, LoadOp, Operations, Origin3d,
    StoreOp, TexelCopyBufferLayout, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureHandle, TextureStore, TextureUsages, COPY_BYTES_PER_ROW_ALIGNMENT,
};

use super::GpuTeardownArtifact;
use crate::{
    scenario::panic_payload, CapabilityProbeLease, QuadrantReadbackObservation,
    ResizeReadbackObservation, Rgba8ReadbackProjection,
};

const RGBA8_BYTES_PER_PIXEL: u32 = 4;
const STAGING_SENTINEL: u8 = 0xa5;

const QUADRANT_WIDTH: u32 = 8;
const QUADRANT_HEIGHT: u32 = 6;
const QUADRANT_CELL_WIDTH: u32 = 4;
const QUADRANT_CELL_HEIGHT: u32 = 3;

const RESIZE_BEFORE_WIDTH: u32 = 4;
const RESIZE_BEFORE_HEIGHT: u32 = 3;
const RESIZE_AFTER_WIDTH: u32 = 7;
const RESIZE_AFTER_HEIGHT: u32 = 2;

const RED: Color = Color {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
const GREEN: Color = Color {
    r: 0.0,
    g: 1.0,
    b: 0.0,
    a: 1.0,
};
const BLUE: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};
const WHITE: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

pub(in crate::scenario) fn run_with_gpu_lease<Observation>(
    lease: &CapabilityProbeLease,
    run: impl FnOnce(&mut GpuReadbackSession) -> Result<Observation, String>,
) -> Result<(Observation, GpuTeardownArtifact), String> {
    let mut session = GpuReadbackSession::install(lease)?;
    let observation = match catch_unwind(AssertUnwindSafe(|| run(&mut session))) {
        Ok(result) => result,
        Err(payload) => Err(format!(
            "GPU readback session panicked: {}",
            panic_payload(payload)
        )),
    };
    let close = match catch_unwind(AssertUnwindSafe(|| session.close())) {
        Ok(result) => result,
        Err(payload) => Err(format!(
            "GPU readback session close panicked: {}",
            panic_payload(payload)
        )),
    };
    match (observation, close) {
        (Ok(observation), Ok(teardown)) => Ok((observation, teardown)),
        (Err(error), Ok(_)) => Err(error),
        (Ok(_), Err(close_error)) => Err(close_error),
        (Err(error), Err(close_error)) => Err(format!(
            "{error}; GPU readback session close also failed: {close_error}"
        )),
    }
}

pub(in crate::scenario) struct GpuReadbackSession {
    device: Rc<GpuDevice>,
    textures: TextureStore,
    live_texture_count: usize,
    closed: bool,
}

impl GpuReadbackSession {
    pub(in crate::scenario) fn install(lease: &CapabilityProbeLease) -> Result<Self, String> {
        let device = lease
            .gpu_device()
            .map_err(|error| format!("acquire retained GPU device: {error}"))?;
        if device.is_device_lost() {
            return Err(
                "retained GPU device was already lost before the readback session began".to_owned(),
            );
        }
        Ok(Self {
            device,
            textures: TextureStore::new(),
            live_texture_count: 0,
            closed: false,
        })
    }

    pub(in crate::scenario) fn render_quadrants(
        &mut self,
    ) -> Result<QuadrantReadbackObservation, String> {
        let target = self.create_texture(
            "reviewed quadrant target",
            QUADRANT_WIDTH,
            QUADRANT_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        );
        let sources = [
            self.create_quadrant_source("quadrant red", RED)?,
            self.create_quadrant_source("quadrant green", GREEN)?,
            self.create_quadrant_source("quadrant blue", BLUE)?,
            self.create_quadrant_source("quadrant white", WHITE)?,
        ];
        let destinations = [
            Origin3d { x: 0, y: 0, z: 0 },
            Origin3d {
                x: QUADRANT_CELL_WIDTH,
                y: 0,
                z: 0,
            },
            Origin3d {
                x: 0,
                y: QUADRANT_CELL_HEIGHT,
                z: 0,
            },
            Origin3d {
                x: QUADRANT_CELL_WIDTH,
                y: QUADRANT_CELL_HEIGHT,
                z: 0,
            },
        ];

        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("compose reviewed quadrants"),
            });
        for (source, destination) in sources.iter().copied().zip(destinations) {
            let source = self
                .textures
                .texture(source)
                .map_err(|error| format!("resolve rendered quadrant source: {error}"))?;
            let target_texture = self
                .textures
                .texture(target)
                .map_err(|error| format!("resolve quadrant target: {error}"))?;
            encoder.copy_texture_to_texture(
                TexelCopyTextureInfo {
                    texture: source,
                    mip_level: 0,
                    origin: Origin3d::default(),
                    aspect: TextureAspect::All,
                },
                TexelCopyTextureInfo {
                    texture: target_texture,
                    mip_level: 0,
                    origin: destination,
                    aspect: TextureAspect::All,
                },
                Extent3d {
                    width: QUADRANT_CELL_WIDTH,
                    height: QUADRANT_CELL_HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.device
            .submit(encoder.finish())
            .map_err(|error| format!("submit reviewed quadrant composition: {error}"))?;

        let (tight, padded) = self.capture(target)?;
        self.destroy(target, "quadrant target")?;
        for source in sources {
            self.destroy(source, "quadrant source")?;
        }
        Ok(QuadrantReadbackObservation { tight, padded })
    }

    pub(in crate::scenario) fn render_resize_transition(
        &mut self,
    ) -> Result<ResizeReadbackObservation, String> {
        let before = self.create_texture(
            "resize target before",
            RESIZE_BEFORE_WIDTH,
            RESIZE_BEFORE_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        self.clear_texture(before, RED)?;
        let (before_tight, before_padded) = self.capture(before)?;

        self.release(before, "pre-resize target")?;
        let after = self.create_texture(
            "resize target after",
            RESIZE_AFTER_WIDTH,
            RESIZE_AFTER_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let replacement_handle_distinct = after != before;
        let released_handle_invalid = self.textures.texture(before).is_err();
        self.clear_texture(after, BLUE)?;
        let (after_tight, after_padded) = self.capture(after)?;
        self.destroy(after, "post-resize target")?;

        Ok(ResizeReadbackObservation {
            released_handle_invalid,
            replacement_handle_distinct,
            before_tight,
            before_padded,
            after_tight,
            after_padded,
        })
    }

    pub(in crate::scenario) fn create_failure_control_texture(&mut self) -> Result<(), String> {
        let handle = self.create_texture(
            "failure-path cleanup control",
            RESIZE_BEFORE_WIDTH,
            RESIZE_BEFORE_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        self.clear_texture(handle, WHITE)
    }

    fn create_quadrant_source(
        &mut self,
        label: &str,
        color: Color,
    ) -> Result<TextureHandle, String> {
        let handle = self.create_texture(
            label,
            QUADRANT_CELL_WIDTH,
            QUADRANT_CELL_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        self.clear_texture(handle, color)?;
        Ok(handle)
    }

    fn create_texture(
        &mut self,
        label: &str,
        width: u32,
        height: u32,
        usage: TextureUsages,
    ) -> TextureHandle {
        let handle = self.textures.create(
            &self.device,
            &TextureDescriptor {
                label,
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                format: TextureFormat::Rgba8Unorm,
                usage,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
            },
        );
        self.live_texture_count += 1;
        handle
    }

    fn release(&mut self, handle: TextureHandle, label: &str) -> Result<(), String> {
        self.textures
            .release(handle)
            .map_err(|error| format!("release {label}: {error}"))?;
        self.live_texture_count = self
            .live_texture_count
            .checked_sub(1)
            .ok_or_else(|| "GPU live texture count underflowed during release".to_owned())?;
        Ok(())
    }

    fn destroy(&mut self, handle: TextureHandle, label: &str) -> Result<(), String> {
        self.textures
            .destroy(handle)
            .map_err(|error| format!("destroy {label}: {error}"))?;
        self.live_texture_count = self
            .live_texture_count
            .checked_sub(1)
            .ok_or_else(|| "GPU live texture count underflowed during destroy".to_owned())?;
        Ok(())
    }

    fn clear_texture(&self, handle: TextureHandle, color: Color) -> Result<(), String> {
        let view = self
            .textures
            .view(handle)
            .map_err(|error| format!("resolve render attachment: {error}"))?;
        let attachments = [Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
        })];
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("render reviewed solid attachment"),
            });
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("render reviewed solid attachment"),
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        self.device
            .submit(encoder.finish())
            .map_err(|error| format!("submit reviewed solid render: {error}"))?;
        Ok(())
    }

    fn capture(
        &self,
        handle: TextureHandle,
    ) -> Result<(Rgba8ReadbackProjection, Rgba8ReadbackProjection), String> {
        let texture = self
            .textures
            .texture(handle)
            .map_err(|error| format!("resolve readback texture: {error}"))?;
        let width = texture.width();
        let height = texture.height();
        let padded = self.capture_padded(texture, width, height)?;
        let tight_bytes =
            futures::executor::block_on(read_texture_rgba8(&self.device, texture, width, height));
        let tight = Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row: usize::try_from(
                width
                    .checked_mul(RGBA8_BYTES_PER_PIXEL)
                    .ok_or_else(|| "tight readback row byte count overflowed".to_owned())?,
            )
            .map_err(|_| "tight readback row byte count exceeds usize".to_owned())?,
            bytes: tight_bytes,
        };
        Ok((tight, padded))
    }

    fn capture_padded(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Rgba8ReadbackProjection, String> {
        let row_bytes = width
            .checked_mul(RGBA8_BYTES_PER_PIXEL)
            .ok_or_else(|| "padded readback row byte count overflowed".to_owned())?;
        let padded_row_bytes = row_bytes
            .div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT)
            .checked_mul(COPY_BYTES_PER_ROW_ALIGNMENT)
            .ok_or_else(|| "padded readback alignment overflowed".to_owned())?;
        let readback_size = u64::from(padded_row_bytes)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "padded readback size overflowed".to_owned())?;
        let readback_len = usize::try_from(readback_size)
            .map_err(|_| "padded readback size exceeds usize".to_owned())?;
        let initialized = vec![STAGING_SENTINEL; readback_len];
        let staging = self
            .device
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("sentinel initialized padded readback"),
                contents: &initialized,
                usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            })
            .map_err(|error| format!("create sentinel readback buffer: {error}"))?;

        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("padded texture readback"),
            });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self
            .device
            .submit(encoder.finish())
            .map_err(|error| format!("submit padded texture readback: {error}"))?;
        let bytes = futures::executor::block_on(self.device.read_buffer(
            &staging,
            0..readback_size,
            Some(submission),
        ))
        .map_err(|error| format!("map padded texture readback: {error}"))?;

        Ok(Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row: usize::try_from(padded_row_bytes)
                .map_err(|_| "padded row byte count exceeds usize".to_owned())?,
            bytes,
        })
    }

    pub(in crate::scenario) fn close(&mut self) -> Result<GpuTeardownArtifact, String> {
        if self.closed {
            return Err("GPU readback session was closed more than once".to_owned());
        }
        let textures = std::mem::take(&mut self.textures);
        drop(textures);
        self.live_texture_count = 0;
        self.device
            .poll_and_destroy()
            .map_err(|error| format!("wait for GPU readback teardown: {error}"))?;
        let teardown = GpuTeardownArtifact {
            remaining_texture_count: self.live_texture_count,
            device_lost: self.device.is_device_lost(),
            submission_drain_completed: true,
        };
        self.closed = true;
        Ok(teardown)
    }
}
