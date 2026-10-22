use glam::{IVec3, Vec3};

pub(crate) const BASE_SIZE: u32 = 128;
pub(crate) const DETAIL_SIZE: u32 = 32;

fn hash(cell: IVec3, period: i32, seed: u32) -> u32 {
    let cell = IVec3::new(
        cell.x.rem_euclid(period),
        cell.y.rem_euclid(period),
        cell.z.rem_euclid(period),
    );
    let mut value = (cell.x as u32).wrapping_mul(0x8da6_b343)
        ^ (cell.y as u32).wrapping_mul(0xd816_3841)
        ^ (cell.z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed;
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^ (value >> 16)
}

fn unit(value: u32) -> f32 {
    (value >> 8) as f32 / 16_777_216.0
}

fn gradient(value: u32) -> Vec3 {
    const GRADIENTS: [Vec3; 12] = [
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(-1.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, -1.0),
        Vec3::new(-1.0, 0.0, -1.0),
        Vec3::new(0.0, 1.0, 1.0),
        Vec3::new(0.0, -1.0, 1.0),
        Vec3::new(0.0, 1.0, -1.0),
        Vec3::new(0.0, -1.0, -1.0),
    ];
    GRADIENTS[(value % 12) as usize]
}

fn perlin(position: Vec3, frequency: i32) -> f32 {
    let position = position * frequency as f32;
    let cell = position.floor().as_ivec3();
    let local = position - position.floor();
    let fade =
        local * local * local * (local * (local * 6.0 - Vec3::splat(15.0)) + Vec3::splat(10.0));
    let mut sum = 0.0;
    for z in 0..2 {
        for y in 0..2 {
            for x in 0..2 {
                let offset = IVec3::new(x, y, z);
                let weight = Vec3::new(
                    if x == 0 { 1.0 - fade.x } else { fade.x },
                    if y == 0 { 1.0 - fade.y } else { fade.y },
                    if z == 0 { 1.0 - fade.z } else { fade.z },
                );
                sum += gradient(hash(cell + offset, frequency, 0x5163_3e2d))
                    .dot(local - offset.as_vec3())
                    * weight.x
                    * weight.y
                    * weight.z;
            }
        }
    }
    (0.5 + 0.5 * sum).clamp(0.0, 1.0)
}

fn worley(position: Vec3, frequency: i32) -> f32 {
    let position = position * frequency as f32;
    let cell = position.floor().as_ivec3();
    let local = position - position.floor();
    let mut nearest = f32::INFINITY;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let offset = IVec3::new(x, y, z);
                let neighbor = cell + offset;
                let feature = Vec3::new(
                    unit(hash(neighbor, frequency, 0x68bc_21eb)),
                    unit(hash(neighbor, frequency, 0x02e5_be93)),
                    unit(hash(neighbor, frequency, 0x967a_889b)),
                );
                nearest = nearest.min((offset.as_vec3() + feature - local).length_squared());
            }
        }
    }
    1.0 - nearest.sqrt().min(1.0)
}

// The base packs a Perlin-Worley envelope and three cellular bands. The
// detail packs higher-frequency cellular erosion bands for the march.
pub(crate) fn sample(position: Vec3, detail: bool) -> [f32; 4] {
    if detail {
        return [
            worley(position, 2),
            worley(position, 4),
            worley(position, 8),
            1.0,
        ];
    }
    let bands = [
        worley(position, 4),
        worley(position, 8),
        worley(position, 16),
    ];
    let cellular = bands[0] * 0.625 + bands[1] * 0.25 + bands[2] * 0.125;
    let gradient =
        perlin(position, 4) * 0.625 + perlin(position, 8) * 0.25 + perlin(position, 16) * 0.125;
    let envelope = ((gradient - (1.0 - cellular)) / cellular.max(0.001)).clamp(0.0, 1.0);
    [envelope, bands[0], bands[1], bands[2]]
}

pub(crate) fn volume(size: u32, detail: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((size as usize).pow(3) * 4);
    for z in 0..size {
        for y in 0..size {
            for x in 0..size {
                let p = (Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5)) / size as f32;
                bytes.extend(sample(p, detail).map(|value| (value * 255.0).round() as u8));
            }
        }
    }
    bytes
}
