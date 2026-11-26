use super::*;

#[test]
fn pcm_checkpoint_saturates_restored_capture_counters() {
    let (mut writer, mut reader) =
        pcm_ring(4, 4, 1, 48000, Arc::new(DspClock::new(48000)), None).unwrap();
    let mut saved = writer.pcm_checkpoint().unwrap();
    saved.device_frames = u64::MAX;
    saved.captured = u64::MAX;
    saved.last_source_frame = Some(u64::MAX);
    writer.restore_pcm_checkpoint(saved).unwrap();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        writer.write_stamped(
            &[0.25],
            AudioPcmRead {
                source_frame: u64::MAX,
                ..Default::default()
            },
        );
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(reader.position().captured, u64::MAX);
    let mut samples = [0.0];
    assert_eq!(reader.pop_frames(&mut samples).frames, 1);
    assert_eq!(samples, [0.25]);
}
