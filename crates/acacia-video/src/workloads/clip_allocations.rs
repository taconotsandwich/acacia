use crate::{VideoClip, VideoClipLoader, test_allocation::measure_allocated_bytes};
use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use std::sync::Arc;

const WEBM: &[u8] = include_bytes!("../decode/fixtures/stereo_audio.webm");
pub const MAX_CLIP_LOAD_ALLOCATIONS: u64 = 2 * 1024 * 1024;
pub const MAX_DURATION_ALLOCATION_GROWTH: u64 = 256 * 1024;
pub const MAX_RESIDENCY_ALLOCATION_OVERHEAD: u64 = 256 * 1024;
pub const CLONE_ALLOCATION_BOUND: u64 = 4096;

pub struct LongHeader {
    pub short_bytes: u64,
    pub long_bytes: u64,
}

pub fn long_header() -> LongHeader {
    let duration_offset = duration_payload_offset(WEBM);
    let mut long = WEBM.to_vec();
    long[duration_offset..duration_offset + std::mem::size_of::<f64>()].copy_from_slice(&600_000_f64.to_be_bytes());
    let (short, short_bytes) = measure_allocated_bytes(|| VideoClip::from_bytes_internal(WEBM));
    let (long, long_bytes) = measure_allocated_bytes(|| VideoClip::from_bytes_internal(&long));
    let short = short.unwrap_or_else(|error| panic!("short fixture loads: {error}"));
    let long = long.unwrap_or_else(|error| panic!("long-duration fixture loads: {error}"));
    assert!(short.duration < 1.0, "the baseline fixture stays short");
    assert!(
        (long.duration - 600.0).abs() < 1e-6,
        "the measured fixture must declare ten minutes, got {} seconds",
        long.duration
    );
    LongHeader {
        short_bytes,
        long_bytes,
    }
}

pub struct Residency {
    pub baseline_bytes: u64,
    pub loaded_bytes: u64,
    pub payload_growth: u64,
    pub allocation_growth: u64,
    pub clone_bytes: u64,
}

pub fn residency() -> Residency {
    let small = padded_container(1024 * 1024);
    // The first clip a process loads also sets up what every later one reuses.
    drop(VideoClip::from_bytes_internal(&small).unwrap());
    let (_, baseline_bytes) = measure_allocated_bytes(|| VideoClip::from_bytes_internal(&small).unwrap());
    let mut input = padded_container(8 * 1024 * 1024);
    let input_len = input.len();
    let (clip, loaded_bytes) = measure_allocated_bytes(|| {
        VideoClipLoader
            .load(&input, &mut LoadContext::new(AssetId::new()))
            .unwrap()
    });
    let payload_growth = (input_len - small.len()) as u64;
    let allocation_growth = loaded_bytes.saturating_sub(baseline_bytes);
    let weak = Arc::downgrade(clip.source_internal());
    let (copies, clone_bytes) = measure_allocated_bytes(|| std::array::from_fn::<_, 4, _>(|_| clip.clone()));
    for copy in &copies {
        assert!(Arc::ptr_eq(copy.source_internal(), clip.source_internal()));
    }
    input.fill(0);
    drop(input);
    drop(clip);
    let retained = weak.upgrade().expect("clones retain the compressed allocation");
    assert_eq!(retained.size(), input_len as u64);
    let mut signature = [0; 4];
    retained.read_at(0, &mut signature).unwrap();
    assert_eq!(signature, WEBM[..4]);
    assert!(copies[0].poster_frame_internal().is_some());
    drop(retained);
    drop(copies);
    assert!(weak.upgrade().is_none(), "last clip drop must release its backing");
    Residency {
        baseline_bytes,
        loaded_bytes,
        payload_growth,
        allocation_growth,
        clone_bytes,
    }
}

fn duration_payload_offset(bytes: &[u8]) -> usize {
    const DURATION_ID: [u8; 2] = [0x44, 0x89];
    const EIGHT_BYTE_SIZE: u8 = 0x88;
    bytes
        .windows(3)
        .position(|window| window[..2] == DURATION_ID && window[2] == EIGHT_BYTE_SIZE)
        .map(|start| start + 3)
        .expect("the fixture declares an eight-byte Duration")
}

fn padded_container(size: usize) -> Vec<u8> {
    let mut bytes = WEBM.to_vec();
    let segment = bytes
        .windows(4)
        .position(|window| window == [0x18, 0x53, 0x80, 0x67])
        .unwrap();
    let size_at = segment + 4;
    assert_eq!(bytes[size_at].leading_zeros() + 1, 8);
    bytes.push(0xec);
    bytes.extend_from_slice(&((1u64 << 56) | size as u64).to_be_bytes());
    bytes.resize(bytes.len() + size, 0);
    let segment_size = (bytes.len() - size_at - 8) as u64;
    bytes[size_at..size_at + 8].copy_from_slice(&((1u64 << 56) | segment_size).to_be_bytes());
    bytes
}
