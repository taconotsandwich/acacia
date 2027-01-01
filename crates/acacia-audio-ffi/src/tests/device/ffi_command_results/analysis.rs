use super::*;
use crate::ffi_types::{
    FfiAudioConstantQSnapshot, FfiAudioEnvelopeSnapshot, FfiAudioLoudnessSnapshot, FfiAudioOnsetEvent,
    FfiAudioOnsetSnapshot, FfiAudioSpectrumSnapshot,
};
use acacia_audio_analysis::*;

/// Loudness no call writes, to tell a written one apart.
const NO_LOUDNESS: FfiAudioLoudnessSnapshot = FfiAudioLoudnessSnapshot {
    momentary_lufs: 7.0,
    short_term_lufs: 7.0,
    integrated_lufs: 7.0,
    max_momentary_lufs: 7.0,
    max_short_term_lufs: 7.0,
    true_peak_dbtp: 7.0,
    loudness_range_lu: 7.0,
    percentile_10_lufs: 7.0,
    percentile_95_lufs: 7.0,
    sample_rate: 7,
    dsp_sample: 7,
    sequence: 7,
};

/// An onset reading no call writes, to tell a written one apart.
const NO_ONSET: FfiAudioOnsetSnapshot = FfiAudioOnsetSnapshot {
    flux: 7.0,
    threshold: 7.0,
    rms: 7.0,
    sample_rate: 7,
    dsp_sample: 7,
    sequence: 7,
    onset_count: 7,
    last_onset_sample: 7,
    dropped_events: 7,
};

#[test]
fn command_replay_analysis_matches_live_taps_and_checks_buffers_before_consuming() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.control
        .start_envelope(
            AudioBusId::MASTER,
            &AudioEnvelopeOptions {
                hop_size: 17,
                ..Default::default()
            },
        )
        .unwrap();
    run.control.start_loudness(AudioBusId::MASTER).unwrap();
    run.control
        .start_spectrum(
            AudioBusId::MASTER,
            &AudioSpectrumOptions {
                window_size: 256,
                hop_size: 31,
                min_hz: 1125.0,
                max_hz: Some(1875.0),
                ..Default::default()
            },
        )
        .unwrap();
    run.control
        .start_constant_q(
            AudioBusId::MASTER,
            &AudioConstantQOptions {
                min_hz: 1500.0,
                bands: 1,
                hop_size: 47,
                ..Default::default()
            },
        )
        .unwrap();
    run.control
        .start_onset(
            AudioBusId::MASTER,
            &AudioOnsetOptions {
                event_capacity: 1,
                ..Default::default()
            },
        )
        .unwrap();
    let voice = run.play();
    for block in 0..36 {
        if block == 2 || block == 4 {
            run.audio
                .set_volume(
                    voice,
                    if block == 2 { 0.0 } else { 1.0 },
                    acacia_audio_clock::AudioFade::IMMEDIATE,
                )
                .unwrap();
        }
        run.render(4096);
    }
    let envelope = run.control.envelope(AudioBusId::MASTER).unwrap();
    let loudness = run.control.loudness(AudioBusId::MASTER).unwrap();
    let histogram = run.control.loudness_histogram(AudioBusId::MASTER).unwrap();
    let spectrum = run.control.spectrum(AudioBusId::MASTER).unwrap();
    let constant_q = run.control.constant_q(AudioBusId::MASTER).unwrap();
    let onset = run.control.onset(AudioBusId::MASTER).unwrap();
    assert!(onset.dropped_events > 0);
    let event = run.control.poll_onset(AudioBusId::MASTER).unwrap();
    capture.stop();
    let log = capture.snapshot();
    let ids = ids(&log);
    assert_eq!(ids.len(), 5);
    let job = replay(&log);
    let unwritten = FfiAudioEnvelopeSnapshot {
        level: 7.0,
        sample_rate: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    let mut reading = unwritten;
    assert_eq!(
        acacia_audio_command_replay_get_envelope(job, ids[0], Out::from(&mut reading)),
        0
    );
    assert_eq!(reading, unwritten);
    finish(job);
    assert_eq!(
        acacia_audio_command_replay_get_envelope(job, ids[0], Out::from(&mut reading)),
        1
    );
    assert_eq!(
        (reading.level, reading.sequence, reading.dsp_sample),
        (envelope.level, envelope.sequence, envelope.dsp_sample)
    );
    let mut absent = unwritten;
    assert_eq!(
        acacia_audio_command_replay_get_envelope(job, ids[1], Out::from(&mut absent)),
        0
    );
    assert_eq!(absent, unwritten);
    let mut loud = NO_LOUDNESS;
    assert_eq!(
        acacia_audio_command_replay_get_loudness(job, ids[1], Out::from(&mut loud)),
        1
    );
    assert_eq!(loud.momentary_lufs, loudness.momentary_lufs);
    assert!(loud.momentary_lufs.is_finite());
    let mut bins = [u64::MAX; 1000];
    let mut header = NO_LOUDNESS;
    // SAFETY: `bins` holds 1000 writable counts, more than the 999 claimed.
    let required = unsafe {
        acacia_audio_command_replay_read_loudness_histogram(job, ids[1], Out::from(&mut header), bins.as_mut_ptr(), 999)
    };
    assert_eq!(required, 1000);
    assert_eq!(bins, [u64::MAX; 1000]);
    // SAFETY: `bins` holds 1000 writable counts.
    let written = unsafe {
        acacia_audio_command_replay_read_loudness_histogram(
            job,
            ids[1],
            Out::from(&mut header),
            bins.as_mut_ptr(),
            1000,
        )
    };
    assert_eq!(written, 1000);
    assert_eq!(bins.as_slice(), histogram.counts);
    assert!(bins.iter().any(|count| *count > 0));
    let mut magnitudes = [-9.0; 5];
    let mut phases = [-8.0; 5];
    let mut spectrum_header = FfiAudioSpectrumSnapshot {
        sample_rate: 7,
        window_size: 7,
        dsp_sample: 7,
        sequence: 7,
        rms: 7.0,
        first_bin: 7,
        centroid_hz: 7.0,
    };
    // SAFETY: both buffers hold 5 writable floats, more than the 4 claimed.
    let required = unsafe {
        acacia_audio_command_replay_read_spectrum(
            job,
            ids[2],
            Out::from(&mut spectrum_header),
            magnitudes.as_mut_ptr(),
            phases.as_mut_ptr(),
            4,
        )
    };
    assert_eq!(required, 5);
    assert_eq!(magnitudes, [-9.0; 5]);
    assert_eq!(phases, [-8.0; 5]);
    // SAFETY: both buffers hold 5 writable floats.
    let written = unsafe {
        acacia_audio_command_replay_read_spectrum(
            job,
            ids[2],
            Out::from(&mut spectrum_header),
            magnitudes.as_mut_ptr(),
            phases.as_mut_ptr(),
            5,
        )
    };
    assert_eq!(written, 5);
    assert_eq!(magnitudes.as_slice(), spectrum.magnitudes);
    assert_eq!(phases.as_slice(), spectrum.phases);
    assert_eq!(spectrum_header.first_bin as usize, spectrum.first_bin);
    let mut cq_header = FfiAudioConstantQSnapshot {
        min_hz: 7.0,
        bands_per_octave: 7,
        sample_rate: 7,
        window_size: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    // SAFETY: both buffers hold 5 writable floats.
    let written = unsafe {
        acacia_audio_command_replay_read_constant_q(
            job,
            ids[3],
            Out::from(&mut cq_header),
            magnitudes.as_mut_ptr(),
            phases.as_mut_ptr(),
            5,
        )
    };
    assert_eq!(written, 1);
    assert_eq!(magnitudes[..1], constant_q.magnitudes);
    assert_eq!(phases[..1], constant_q.phases);
    let mut onset_header = NO_ONSET;
    assert_eq!(
        acacia_audio_command_replay_get_onset(job, ids[4], Out::from(&mut onset_header)),
        1
    );
    assert_eq!(onset_header.onset_count, onset.onset_count);
    assert_eq!(acacia_audio_command_replay_poll_onset(job, ids[4], Out::null()), -1);
    let mut actual = FfiAudioOnsetEvent {
        dsp_sample: 7,
        strength: 7.0,
        sample_rate: 7,
    };
    assert_eq!(
        acacia_audio_command_replay_poll_onset(job, ids[4], Out::from(&mut actual)),
        1
    );
    assert_eq!((actual.dsp_sample, actual.strength), (event.dsp_sample, event.strength));
    assert_eq!(
        acacia_audio_command_replay_poll_onset(job, ids[4], Out::from(&mut actual)),
        0
    );
    assert_eq!(acacia_audio_command_replay_release(job), StatusCode::Ok);
    let mut released = NO_ONSET;
    assert_eq!(
        acacia_audio_command_replay_get_onset(job, ids[4], Out::from(&mut released)),
        -1
    );
    assert_eq!(released, NO_ONSET);
    fixture(
        "audio-command-analysis.json",
        serde_json::json!({
            "log": log, "ids": ids,
            "envelope": envelope.level, "envelope_sequence": envelope.sequence,
            "momentary_lufs": loudness.momentary_lufs, "histogram": bins.to_vec(),
            "spectrum": spectrum.magnitudes, "spectrum_phase": spectrum.phases,
            "constant_q": constant_q.magnitudes, "constant_q_phase": constant_q.phases,
            "onset_count": onset.onset_count, "dropped_events": onset.dropped_events,
            "event_sample": event.dsp_sample, "event_strength": event.strength,
        }),
    );
}
