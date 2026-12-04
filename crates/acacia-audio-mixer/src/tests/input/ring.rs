use super::*;

#[test]
fn the_reader_shares_the_state_its_writer_reports_to() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, reader) = capture_ring(8, 1, 48_000, clock, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(Arc::ptr_eq(reader.shared(), &writer.shared()));
    writer.shared().report_lost("unplugged".to_string());
    assert!(reader.shared().lost());
    assert_eq!(reader.shared().error().as_deref(), Some("unplugged"));
}
