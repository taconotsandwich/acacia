use acacia_zone as zone_api;

#[path = "support/zone.rs"]
mod workload;

acacia_benchmark_support::instruction_group!(benches, workload::run);
criterion::criterion_main!(benches);
