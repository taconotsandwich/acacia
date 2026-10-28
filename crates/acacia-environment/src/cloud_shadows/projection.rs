use acacia_gpu::GpuError;
use acacia_light3d::{GpuCloudShadow, CLOUD_SHADOW_COOKIE_SLOT};
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub(super) struct Packing {
    pub samples: u32,
    pub side: u32,
    tiles: u32,
}

impl Packing {
    pub fn new(fields: usize) -> Result<Self, GpuError> {
        if fields == 0 {
            return Err(error("no cloud shadow fields to pack"));
        }
        let mut tiles = 1_u32;
        while (tiles as usize).pow(3) < fields && tiles <= 64 {
            tiles += 1;
        }
        if tiles > 64 {
            return Err(error("cloud shadow cache cannot represent every field"));
        }
        let mut samples = 64;
        while tiles * samples > 128 {
            samples /= 2;
        }
        if samples < 2 {
            return Err(error("cloud shadow cache has no supported field extent"));
        }
        Ok(Self {
            samples,
            side: tiles * samples,
            tiles,
        })
    }

    pub fn origin(self, field: usize) -> [u32; 3] {
        let field = field as u32;
        [
            field % self.tiles,
            (field / self.tiles) % self.tiles,
            field / (self.tiles * self.tiles),
        ]
        .map(|cell| cell * self.samples)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    pub fn new(points: &[Vec3; 8]) -> Result<Self, GpuError> {
        let mut bounds = Self {
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
        };
        bounds.include(points)?;
        Ok(bounds)
    }

    pub fn include(&mut self, points: &[Vec3; 8]) -> Result<(), GpuError> {
        for point in points {
            if !point.is_finite() {
                return Err(error("cloud shadow receiver is not finite"));
            }
            self.min = self.min.min(*point);
            self.max = self.max.max(*point);
        }
        Ok(())
    }

    pub fn metadata(self, packing: Packing, field: usize) -> Result<GpuCloudShadow, GpuError> {
        let count = packing.samples as f32;
        let centre = self.min * 0.5 + self.max * 0.5;
        let span = (self.max - self.min).max(Vec3::splat(1.0 / 16.0));
        if !span.is_finite() {
            return Err(error("cloud shadow receiver span is not finite"));
        }
        // Outward sixteenth-metre quantization, then whole-world-texel snapping.
        let mut step =
            ((span / packing.samples.saturating_sub(2).max(1) as f32) * 16.0).ceil() / 16.0;
        for _ in 0..128 {
            let extent = step * count;
            let snapped = (centre / step).round() * step;
            let minimum = snapped - extent * 0.5;
            let scale = Vec3::ONE / extent;
            let low = (self.min - minimum) * scale * count - 0.5;
            let high = (self.max - minimum) * scale * count - 0.5;
            if minimum.is_finite()
                && scale.is_finite()
                && low.cmpge(Vec3::ZERO).all()
                && high.cmple(Vec3::splat(count - 1.0)).all()
            {
                let origin = packing.origin(field);
                return Ok(GpuCloudShadow {
                    world_min: minimum.extend(0.0).to_array(),
                    world_scale: scale.extend(0.0).to_array(),
                    tile: [origin[0], origin[1], origin[2], packing.samples],
                    state: [1, CLOUD_SHADOW_COOKIE_SLOT, packing.side, 0],
                });
            }
            step *= 2.0;
            if !step.is_finite() {
                break;
            }
        }
        Err(error(
            "cloud shadow receiver cannot fit finite supported cache cells",
        ))
    }
}

fn error(message: &str) -> GpuError {
    GpuError::Command(message.into())
}

#[cfg(test)]
#[path = "../tests/cloud_shadows/projection.rs"]
mod tests;
