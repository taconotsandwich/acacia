use acacia_gpu::api::{
    BindGroup, Buffer, CommandEncoder, ComputePassDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, Origin3d, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureUsages,
};
use glam::Vec2;

use super::pipelines::WavePipelines;
use crate::field::draw_cascade;
use crate::{WaveCascade, WaveSpectrum, deep_water_frequency};

pub(crate) struct GpuCascade {
    pub(crate) resolution: u32,
    pub(crate) displacement: Buffer,
    pub(crate) texture: Texture,
    pub(crate) previous_texture: Texture,
    parameters: Buffer,
    amplitudes: Buffer,
    phases: Buffer,
    initial: Option<Vec<[f32; 4]>>,
    frequencies: Vec<f64>,
    choppiness: f32,
    evolve: BindGroup,
    rows: BindGroup,
    columns: BindGroup,
}

impl GpuCascade {
    pub(crate) fn new(
        gpu: &GpuDevice,
        pipelines: &WavePipelines,
        spectrum: &WaveSpectrum,
        cascade: (&WaveCascade, u32),
        choppiness: f32,
        seed: u64,
        resolution: u32,
    ) -> Result<Self, GpuError> {
        let (cascade, index) = cascade;
        let size = resolution as usize;
        let modes = draw_cascade(spectrum, cascade, index, seed, size);
        let initial = (0..size * size)
            .map(|index| {
                let (x, z) = (index % size, index / size);
                let mirror = ((size - z) % size) * size + (size - x) % size;
                let forward = modes.amplitudes[index];
                let backward = modes.amplitudes[mirror];
                [forward.re, forward.im, backward.re, backward.im]
            })
            .collect();
        let step = std::f32::consts::TAU / cascade.patch_size;
        let signed = |bin: usize| {
            if bin < size / 2 {
                bin as f32
            } else {
                bin as f32 - size as f32
            }
        };
        let frequencies = (0..size * size)
            .map(|index| {
                let k = Vec2::new(signed(index % size), signed(index / size)) * step;
                f64::from(deep_water_frequency(k.length()))
            })
            .collect();
        let buffer = |label, bytes, usage| gpu.create_buffer(&BufferDescriptor::labeled(label, bytes, usage));
        let bytes = u64::from(resolution) * u64::from(resolution) * 16;
        let parameters = buffer("water parameters", 16, BufferUsages::UNIFORM | BufferUsages::COPY_DST)?;
        let amplitudes = buffer(
            "water seeded modes",
            bytes,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        )?;
        let phases = buffer(
            "water reduced phases",
            bytes / 4,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        )?;
        let frequency = buffer("water frequency domain", bytes, BufferUsages::STORAGE)?;
        let row_transform = buffer("water row transform", bytes, BufferUsages::STORAGE)?;
        let displacement = buffer(
            "water displacement",
            bytes,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        )?;
        let texture = |label| {
            gpu.create_texture(
                &TextureDescriptor::new(
                    Extent3d {
                        width: resolution,
                        height: resolution,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Rgba32Float,
                    TextureUsages::COPY_DST | TextureUsages::COPY_SRC | TextureUsages::TEXTURE_BINDING,
                )
                .with_label(label),
            )
        };
        let previous_texture = texture("previous water displacement")?;
        let texture = texture("water displacement")?;
        Ok(Self {
            evolve: pipelines.bind(gpu, &parameters, &amplitudes, &frequency, &phases)?,
            rows: pipelines.bind(gpu, &parameters, &frequency, &row_transform, &phases)?,
            columns: pipelines.bind(gpu, &parameters, &row_transform, &displacement, &phases)?,
            resolution,
            displacement,
            texture,
            previous_texture,
            parameters,
            amplitudes,
            phases,
            initial: Some(initial),
            frequencies,
            choppiness,
        })
    }

    pub(crate) fn encode(&mut self, encoder: &mut CommandEncoder, pipelines: &WavePipelines, time: f64) {
        let first = self.initial.is_some();
        if !first {
            self.retain_previous(encoder);
        }
        if let Some(initial) = self.initial.take() {
            let parameters = [self.resolution, self.choppiness.to_bits(), 0, 0];
            encoder.write_buffer(&self.parameters, 0, bytemuck::cast_slice(&parameters));
            encoder.write_buffer(&self.amplitudes, 0, bytemuck::cast_slice(&initial));
        }
        // Match W1's long-running clock: reduce phase in f64 before the
        // portable f32 shader evaluates the spectrum. No CPU FFT or readback.
        let phases: Vec<f32> = self
            .frequencies
            .iter()
            .map(|omega| (omega * time).rem_euclid(std::f64::consts::TAU) as f32)
            .collect();
        encoder.write_buffer(&self.phases, 0, bytemuck::cast_slice(&phases));
        for (pipeline, group, count) in [
            (
                &pipelines.evolve,
                &self.evolve,
                (self.resolution * self.resolution).div_ceil(64),
            ),
            (&pipelines.rows, &self.rows, self.resolution),
            (&pipelines.columns, &self.columns, self.resolution),
        ] {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(count, 1, 1);
        }
        encoder.copy_buffer_to_texture(
            TexelCopyBufferInfo {
                buffer: &self.displacement,
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(self.resolution * 16),
                    rows_per_image: Some(self.resolution),
                },
            },
            TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            Extent3d {
                width: self.resolution,
                height: self.resolution,
                depth_or_array_layers: 1,
            },
        );
        if first {
            self.retain_previous(encoder);
        }
    }

    fn retain_previous(&self, encoder: &mut CommandEncoder) {
        let copy = |texture| TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        };
        encoder.copy_texture_to_texture(
            copy(&self.texture),
            copy(&self.previous_texture),
            Extent3d {
                width: self.resolution,
                height: self.resolution,
                depth_or_array_layers: 1,
            },
        );
    }
}
