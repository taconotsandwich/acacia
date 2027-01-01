use super::*;

#[test]
fn bus_construction() {
    let bus = Bus::new(
        AudioBusId::MASTER,
        "Master",
        None,
        1024,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert_eq!(bus.id, AudioBusId::MASTER);
    assert_eq!(bus.name, "Master");
    assert!(bus.parent.is_none());
    assert!(bus.children.is_empty());
    assert_eq!(bus.volume, 1.0);
    assert!(!bus.muted);
    assert!(!bus.paused);
    assert_eq!(bus.mix_buffer.len(), 1024);
}

#[test]
fn apply_gain_scales_buffer() {
    let mut bus = Bus::new(
        AudioBusId::MASTER,
        "Test",
        None,
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    bus.mix_buffer.copy_from_slice(&[1.0, 0.5, -0.5, -1.0]);
    bus.apply_gain(0.5);
    assert_eq!(&*bus.mix_buffer, &[0.5, 0.25, -0.25, -0.5]);
}

#[test]
fn apply_gain_zero_silences() {
    let mut bus = Bus::new(
        AudioBusId::MASTER,
        "Test",
        None,
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    bus.mix_buffer.copy_from_slice(&[1.0, 0.5, -0.5, -1.0]);
    bus.apply_gain(0.0);
    assert_eq!(&*bus.mix_buffer, &[0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn mix_add_sums_samples() {
    let mut bus = Bus::new(
        AudioBusId::MASTER,
        "Test",
        None,
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    bus.mix_buffer.copy_from_slice(&[0.1, 0.2, 0.3, 0.4]);
    let source = [0.5, 0.5, 0.5, 0.5];
    bus.mix_add(&source);
    for (i, &expected) in [0.6, 0.7, 0.8, 0.9].iter().enumerate() {
        assert!((bus.mix_buffer[i] - expected).abs() < 1e-6);
    }
}

#[test]
fn mix_add_shorter_source() {
    let mut bus = Bus::new(
        AudioBusId::MASTER,
        "Test",
        None,
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    bus.mix_buffer.copy_from_slice(&[1.0, 1.0, 1.0, 1.0]);
    let source = [0.5, 0.5];
    bus.mix_add(&source);
    assert!((bus.mix_buffer[0] - 1.5).abs() < 1e-6);
    assert!((bus.mix_buffer[1] - 1.5).abs() < 1e-6);
    assert!((bus.mix_buffer[2] - 1.0).abs() < 1e-6);
    assert!((bus.mix_buffer[3] - 1.0).abs() < 1e-6);
}

#[test]
fn clear_buffer_zeros() {
    let mut bus = Bus::new(
        AudioBusId::MASTER,
        "Test",
        None,
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    bus.mix_buffer.copy_from_slice(&[1.0, 2.0, 3.0, 4.0]);
    bus.clear_buffer();
    assert_eq!(&*bus.mix_buffer, &[0.0, 0.0, 0.0, 0.0]);
}
