use super::*;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn monitor_preparation_rolls_back_owner_positions_and_ring_on_budget_refusal() {
    let memory = AudioMemory::default();
    let owner = acacia_audio_core::memory::arc_storage_bytes::<MonitorData>() as u64;
    for limit in [0, owner, owner + size_of::<(f64, u32)>() as u64] {
        memory
            .set_limit(Some(AudioMemoryCategory::Dsp), limit)
            .unwrap();
        assert!(matches!(
            VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let monitor = VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > owner);
    let reader = monitor.clone();
    drop(monitor);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn marker_writer_keeps_ring_and_box_admitted_after_last_monitor_drops() {
    let memory = AudioMemory::default();
    let monitor = VoiceMonitor::new(&[0.0, 0.001], 48_000, 0.0, 0.0, &memory).unwrap();
    let mut writer = monitor.take_marker_writer().unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(monitor.take_marker_writer().is_none());
    drop(monitor);
    let writer_bytes = memory.usage(None).reserved_bytes;
    assert!(writer_bytes > 0 && writer_bytes < retained);
    writer
        .push(VoiceMarker {
            index: 0,
            dsp_sample: 0,
        })
        .unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, writer_bytes);
    drop(writer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn marker_reader_keeps_ring_admitted_after_writer_is_reclaimed() {
    let memory = AudioMemory::default();
    let monitor = VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &memory).unwrap();
    let mut writer = monitor.take_marker_writer().unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let marker = VoiceMarker {
        index: 0,
        dsp_sample: 7,
    };
    writer.push(marker).unwrap();
    drop(writer);
    let reader_bytes = memory.usage(None).reserved_bytes;
    assert!(reader_bytes > 0 && reader_bytes < retained);
    assert_eq!(monitor.poll_marker(), Some(marker));
    assert_eq!(memory.usage(None).reserved_bytes, reader_bytes);
    drop(monitor);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
