use super::*;
use proptest::prelude::*;

fn build_r16_heightmap(resolution: u32, value: u16) -> Vec<u8> {
    let count = (resolution * resolution) as usize;
    let mut out = Vec::with_capacity(count * 2);
    for _ in 0..count {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn build_r32_heightmap(resolution: u32, value: f32) -> Vec<u8> {
    let count = (resolution * resolution) as usize;
    let mut out = Vec::with_capacity(count * 4);
    for _ in 0..count {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[path = "tests/sampling.rs"]
mod sampling;

#[path = "tests/world.rs"]
mod world;
