use acacia_benchmark_support::{record_measurement, set_case};
use acacia_video::workloads::MeasuringAllocator;
use acacia_video::workloads::clip_allocations::{long_header, residency};

#[global_allocator]
static ALLOCATOR: MeasuringAllocator = MeasuringAllocator;

fn record(case: &str, bytes: u64) {
    set_case(case);
    record_measurement("bytes", bytes as f64);
}

fn main() {
    let header = long_header();
    record("video.clip.long-header", header.long_bytes);
    record("video.clip.long-header.short-bytes", header.short_bytes);
    record(
        "video.clip.long-header.growth",
        header.long_bytes.saturating_sub(header.short_bytes),
    );
    let residency = residency();
    record("video.clip.residency", residency.loaded_bytes);
    record("video.clip.residency.baseline", residency.baseline_bytes);
    record("video.clip.residency.payload-growth", residency.payload_growth);
    record("video.clip.residency.allocation-growth", residency.allocation_growth);
    record(
        "video.clip.residency.copy-overhead",
        residency.allocation_growth.saturating_sub(residency.payload_growth),
    );
    record(
        "video.clip.residency.ownership-shortfall",
        residency.payload_growth.saturating_sub(residency.allocation_growth),
    );
    record("video.clip.residency.clones", residency.clone_bytes);
}
