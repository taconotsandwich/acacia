use super::*;

#[test]
fn midi_bank_creation_rejects_ranges_flags_budgets_and_stale_handles_transactionally() {
    let sample = sample();
    let mut out = 99;
    for bad in [
        FfiMidiInstrument {
            first_region: 1,
            ..instrument()
        },
        FfiMidiInstrument {
            region_count: u32::MAX,
            ..instrument()
        },
        FfiMidiInstrument {
            name_offset: u32::MAX,
            name_length: 1,
            ..instrument()
        },
        FfiMidiInstrument {
            drums: 2,
            ..instrument()
        },
        FfiMidiInstrument {
            program: 128,
            ..instrument()
        },
        FfiMidiInstrument {
            bank: 16384,
            ..instrument()
        },
    ] {
        assert_eq!(
            create(&[sample.0], &[bad], &[region()], &[], &limits(), &mut out),
            StatusCode::InvalidArgument
        );
        assert_eq!(out, 99);
    }
    for bad in [
        FfiMidiRegion {
            sample: 1,
            ..region()
        },
        FfiMidiRegion {
            has_articulation: 2,
            ..region()
        },
        FfiMidiRegion {
            self_non_exclusive: 2,
            ..region()
        },
        FfiMidiRegion {
            velocity_low: 128,
            ..region()
        },
        FfiMidiRegion {
            sample_options: FfiMidiSampleOptions {
                looping: 2,
                ..NO_SAMPLE_OPTIONS
            },
            ..region()
        },
        FfiMidiRegion {
            has_articulation: 1,
            articulation: FfiMidiArticulation {
                pan: f32::NAN,
                ..NO_ARTICULATION
            },
            ..region()
        },
    ] {
        assert_eq!(
            create(
                &[sample.0],
                &[instrument()],
                &[bad],
                &[],
                &limits(),
                &mut out
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(out, 99);
    }
    assert_eq!(
        create(
            &[sample.0],
            &[FfiMidiInstrument {
                name_length: 1,
                ..instrument()
            }],
            &[region()],
            &[255],
            &limits(),
            &mut out
        ),
        StatusCode::InvalidArgument
    );
    let mut options = limits();
    options.max_regions = 1;
    assert_eq!(
        create(
            &[sample.0],
            &[
                instrument(),
                FfiMidiInstrument {
                    program: 1,
                    ..instrument()
                }
            ],
            &[region()],
            &[],
            &options,
            &mut out
        ),
        StatusCode::InvalidArgument
    );
    options = limits();
    options.max_decoded_bytes = 31;
    assert_eq!(
        create(
            &[sample.0],
            &[instrument()],
            &[region()],
            &[],
            &options,
            &mut out
        ),
        StatusCode::InvalidArgument
    );
    let stale = sample.0;
    drop(sample);
    assert_eq!(
        create(
            &[stale],
            &[instrument()],
            &[region()],
            &[],
            &limits(),
            &mut out
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(out, 99);
}

#[test]
fn midi_bank_bad_pointers_counts_and_import_limits_leave_handle_unmodified() {
    let bytes = dls::simple();
    let mut out = 99;
    let options = limits();
    for (data, length, limits) in [
        (ptr::null(), 1, options),
        (
            bytes.as_ptr(),
            bytes.len() as u32,
            FfiMidiBankOptions {
                max_file_bytes: 12,
                ..options
            },
        ),
        (
            bytes.as_ptr(),
            bytes.len() as u32,
            FfiMidiBankOptions {
                max_decoded_bytes: 15,
                ..options
            },
        ),
    ] {
        // SAFETY: `data` is null or `bytes`, with a length no larger than
        // `bytes`.
        let code = unsafe {
            acacia_audio_midi_bank_from_dls(
                independent_memory().0,
                data,
                length,
                Some(&limits),
                Out::from(&mut out),
            )
        };
        assert_ne!(code, StatusCode::Ok);
        assert_eq!(out, 99);
    }
    let sample = sample();
    let definitions = [instrument()];
    let regions = [region()];
    let misaligned = (&sample.0 as *const u64)
        .cast::<u8>()
        .wrapping_add(1)
        .cast::<u64>();
    for (samples, count) in [
        (ptr::null(), 1),
        (misaligned, 1),
        (&sample.0 as *const _, u32::MAX),
    ] {
        // SAFETY: each sample array is refused before it is read; the other
        // arrays hold the counts passed.
        let code = unsafe {
            acacia_audio_midi_bank_create(
                independent_memory().0,
                samples,
                count,
                definitions.as_ptr(),
                1,
                regions.as_ptr(),
                1,
                ptr::null(),
                0,
                Some(&options),
                Out::from(&mut out),
            )
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(out, 99);
    }
    // SAFETY: `bytes` is a live slice of the length passed with it.
    let code = unsafe {
        acacia_audio_midi_bank_from_dls(
            independent_memory().0,
            bytes.as_ptr(),
            bytes.len() as u32,
            None,
            Out::null(),
        )
    };
    assert_eq!(code, StatusCode::InvalidArgument);
    assert_eq!(
        acacia_audio_midi_articulation_validate(None),
        StatusCode::InvalidArgument
    );
    let invalid = FfiMidiArticulation {
        key_tracking: 2,
        ..articulation()
    };
    assert_eq!(
        acacia_audio_midi_articulation_validate(Some(&invalid)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn midi_bank_read_errors_keep_outputs_and_released_handles_fail() {
    let bank = imported(&dls::simple());
    let untouched = FfiMidiRegion {
        sample: 99,
        ..NO_REGION
    };
    for (instrument, index) in [(1, 0), (0, 1)] {
        let (code, region) = kept(untouched, |out| {
            acacia_audio_midi_bank_region(bank.0, instrument, index, out)
        });
        assert_eq!((code, region.sample), (StatusCode::InvalidArgument, 99));
    }
    let (code, index) = kept(99, |out| acacia_audio_midi_bank_find(bank.0, 0, 0, 2, out));
    assert_eq!((code, index), (StatusCode::InvalidArgument, 99));
    let mut uuid = [99; 16];
    let mut sample = 99;
    assert_eq!(
        acacia_audio_midi_bank_sample(bank.0, 1, Out::from(&mut uuid), Out::from(&mut sample)),
        StatusCode::InvalidArgument
    );
    assert_eq!((uuid, sample), ([99; 16], 99));
    assert_eq!(
        acacia_audio_midi_bank_sample(bank.0, 0, Out::null(), Out::from(&mut sample)),
        StatusCode::InvalidArgument
    );
    let id = bank.0;
    drop(bank);
    let (code, info) = kept(
        FfiMidiBankInfo {
            samples: 99,
            ..NO_INFO
        },
        |out| acacia_audio_midi_bank_info(id, out),
    );
    assert_eq!((code, info.samples), (StatusCode::InvalidArgument, 99));
    // SAFETY: a null destination with zero capacity is a size query.
    let required = unsafe { acacia_audio_midi_bank_instrument_name(id, 0, ptr::null_mut(), 0) };
    assert_eq!(required, -1);
}
