use super::*;

#[test]
fn backend_list_checks_storage_and_writes_a_complete_host_snapshot() {
    // SAFETY: a zero capacity reads and writes nothing.
    let count = unsafe { acacia_audio_backends_list(std::ptr::null_mut(), 0) };
    assert!(count > 0);
    assert_eq!(
        // SAFETY: the export refuses the null buffer before any write.
        unsafe { acacia_audio_backends_list(std::ptr::null_mut(), count as u32) },
        -1
    );
    let mut entries = vec![
        FfiAudioBackendInfo {
            backend: 200,
            compiled: 0,
            available: 0,
            is_default: 0,
            input: 0,
            output: 0,
            server_controls_rate_and_buffer: 0,
            shared_duplex_rate_and_buffer: 0,
            external_port_routing: 0,
        };
        count as usize + 1
    ];
    assert_eq!(
        // SAFETY: `entries` holds more than `count - 1` writable entries.
        unsafe { acacia_audio_backends_list(entries.as_mut_ptr(), count as u32 - 1) },
        count
    );
    assert!(entries.iter().all(|entry| entry.backend == 200));
    assert_eq!(
        // SAFETY: `entries` holds more than `count` writable entries.
        unsafe { acacia_audio_backends_list(entries.as_mut_ptr(), count as u32) },
        count
    );
    assert_eq!(entries[count as usize].backend, 200);
    assert_eq!(
        entries[..count as usize]
            .iter()
            .filter(|entry| entry.is_default == 1)
            .count(),
        1
    );
    for (entry, info) in entries[..count as usize]
        .iter()
        .zip(acacia_audio_mixer::backend::AudioBackend::enumerate())
    {
        let backend = acacia_audio_mixer::backend::AudioBackend::try_from(entry.backend).unwrap();
        assert_eq!(backend, info.backend);
        assert_eq!(entry.compiled, u8::from(info.compiled));
        assert!(entry.available <= entry.compiled);
        assert_eq!(
            entry.server_controls_rate_and_buffer,
            u8::from(info.server_controls_rate_and_buffer)
        );
        assert_eq!(
            entry.shared_duplex_rate_and_buffer,
            u8::from(info.shared_duplex_rate_and_buffer)
        );
        assert_eq!(
            entry.external_port_routing,
            u8::from(info.external_port_routing)
        );
    }
}
