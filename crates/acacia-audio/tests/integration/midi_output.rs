#[expect(
    dead_code,
    reason = "the shared fixture also returns benchmark measurements"
)]
#[path = "../../examples/support/midi_output.rs"]
mod workload;

#[test]
#[ignore = "opens the default audio output and checks a quiet chord over six seconds of sampler frames"]
fn default_sampler_polyphony_reaches_the_device_without_starvation() {
    let measured = workload::run(false);
    assert!(measured.position_frames >= u64::from(measured.sample_rate) * 6);
}
