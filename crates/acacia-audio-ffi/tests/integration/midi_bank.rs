use std::{ptr, sync::Arc};

use acacia_audio::{AudioClip, AudioClipData, MidiArticulation, MidiBankOptions, MidiEnvelope};

use acacia_audio_ffi::ffi_types::{
    FfiMidiArticulation, FfiMidiBankInfo, FfiMidiBankOptions, FfiMidiEnvelope, FfiMidiInstrument,
    FfiMidiRegion, FfiMidiSampleOptions,
};
use acacia_audio_ffi::*;
use acacia_scripting_core::{
    StatusCode,
    abi::Out,
    assets::{loaded_asset, release_asset_handle},
};

use super::support::{independent_memory, kept};

use acacia_benchmark_support::midi_dls_fixture as dls;

const NO_ENVELOPE: FfiMidiEnvelope = FfiMidiEnvelope {
    attack_seconds: 0.0,
    decay_seconds: 0.0,
    sustain: 0.0,
    release_seconds: 0.0,
    velocity_attack_cents: 0.0,
    key_decay_cents: 0.0,
};

const NO_ARTICULATION: FfiMidiArticulation = FfiMidiArticulation {
    amplitude: NO_ENVELOPE,
    pitch: NO_ENVELOPE,
    pitch_envelope_cents: 0.0,
    pan: 0.0,
    lfo_hz: 0.0,
    lfo_delay_seconds: 0.0,
    lfo_pitch_cents: 0.0,
    lfo_gain_db: 0.0,
    mod_wheel_pitch_cents: 0.0,
    mod_wheel_gain_db: 0.0,
    key_tracking: 0,
};

pub(super) const NO_SAMPLE_OPTIONS: FfiMidiSampleOptions = FfiMidiSampleOptions {
    loop_start: 0,
    loop_length: 0,
    fine_tune_cents: 0.0,
    gain_db: 0.0,
    root_key: 0,
    looping: 0,
};

pub(super) const NO_REGION: FfiMidiRegion = FfiMidiRegion {
    sample_options: NO_SAMPLE_OPTIONS,
    articulation: NO_ARTICULATION,
    sample: 0,
    key_group: 0,
    key_low: 0,
    key_high: 0,
    velocity_low: 0,
    velocity_high: 0,
    self_non_exclusive: 0,
    has_articulation: 0,
};

pub(super) const NO_INSTRUMENT: FfiMidiInstrument = FfiMidiInstrument {
    articulation: NO_ARTICULATION,
    first_region: 0,
    region_count: 0,
    name_offset: 0,
    name_length: 0,
    bank: 0,
    program: 0,
    drums: 0,
};

const NO_INFO: FfiMidiBankInfo = FfiMidiBankInfo {
    decoded_bytes: 0,
    samples: 0,
    instruments: 0,
};

struct Bank(u64);
impl Drop for Bank {
    fn drop(&mut self) {
        assert_eq!(acacia_audio_midi_release(self.0), StatusCode::Ok);
    }
}
struct Sample(u64);
impl Drop for Sample {
    fn drop(&mut self) {
        release_asset_handle(self.0).unwrap();
    }
}

fn limits() -> FfiMidiBankOptions {
    let value = MidiBankOptions::default();
    FfiMidiBankOptions {
        max_file_bytes: value.max_file_bytes,
        max_decoded_bytes: value.max_decoded_bytes,
        max_samples: value.max_samples,
        max_instruments: value.max_instruments,
        max_regions: value.max_regions,
    }
}

fn envelope(value: MidiEnvelope) -> FfiMidiEnvelope {
    FfiMidiEnvelope {
        attack_seconds: value.attack_seconds,
        decay_seconds: value.decay_seconds,
        sustain: value.sustain,
        release_seconds: value.release_seconds,
        velocity_attack_cents: value.velocity_attack_cents,
        key_decay_cents: value.key_decay_cents,
    }
}

/// The default articulation in its ABI form.
pub(super) fn articulation() -> FfiMidiArticulation {
    let value = MidiArticulation::default();
    FfiMidiArticulation {
        amplitude: envelope(value.amplitude),
        pitch: envelope(value.pitch),
        pitch_envelope_cents: value.pitch_envelope_cents,
        pan: value.pan,
        lfo_hz: value.lfo_hz,
        lfo_delay_seconds: value.lfo_delay_seconds,
        lfo_pitch_cents: value.lfo_pitch_cents,
        lfo_gain_db: value.lfo_gain_db,
        mod_wheel_pitch_cents: value.mod_wheel_pitch_cents,
        mod_wheel_gain_db: value.mod_wheel_gain_db,
        key_tracking: u8::from(value.key_tracking),
    }
}

fn sample() -> Sample {
    pcm_sample(&[0.25; 8])
}

fn pcm_sample(pcm: &[f32]) -> Sample {
    let mut id = [0; 16];
    let (code, handle) = kept(0, |out| {
        // SAFETY: the sample slice is readable for the length passed.
        unsafe {
            acacia_audio_clip_buffered(
                pcm.as_ptr(),
                pcm.len() as u32,
                48_000,
                1,
                Out::from(&mut id),
                out,
            )
        }
    });
    assert_eq!(code, StatusCode::Ok);
    Sample(handle)
}

fn imported(bytes: &[u8]) -> (StatusCode, u64) {
    kept(99, |out| {
        // SAFETY: `bytes` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_midi_bank_from_dls(
                independent_memory().0,
                bytes.as_ptr(),
                bytes.len() as u32,
                None,
                out,
            )
        }
    })
}

fn region() -> FfiMidiRegion {
    FfiMidiRegion {
        sample_options: FfiMidiSampleOptions {
            root_key: 60,
            ..NO_SAMPLE_OPTIONS
        },
        key_high: 127,
        velocity_high: 127,
        ..NO_REGION
    }
}

fn instrument() -> FfiMidiInstrument {
    FfiMidiInstrument {
        articulation: articulation(),
        region_count: 1,
        ..NO_INSTRUMENT
    }
}

fn create(
    samples: &[u64],
    definitions: &[FfiMidiInstrument],
    regions: &[FfiMidiRegion],
    names: &[u8],
    limits: &FfiMidiBankOptions,
    out: &mut u64,
) -> StatusCode {
    // SAFETY: every array is a live slice of the count passed with it.
    unsafe {
        acacia_audio_midi_bank_create(
            independent_memory().0,
            samples.as_ptr(),
            samples.len() as u32,
            definitions.as_ptr(),
            definitions.len() as u32,
            regions.as_ptr(),
            regions.len() as u32,
            names.as_ptr(),
            names.len() as u32,
            Some(limits),
            Out::from(out),
        )
    }
}

fn info(bank: u64) -> FfiMidiBankInfo {
    let (code, info) = kept(NO_INFO, |out| acacia_audio_midi_bank_info(bank, out));
    assert_eq!(code, StatusCode::Ok);
    info
}

fn definition(bank: u64) -> FfiMidiInstrument {
    let (code, definition) = kept(NO_INSTRUMENT, |out| {
        acacia_audio_midi_bank_instrument(bank, 0, out)
    });
    assert_eq!(code, StatusCode::Ok);
    definition
}

fn stored_region(bank: u64) -> FfiMidiRegion {
    let (code, region) = kept(NO_REGION, |out| {
        acacia_audio_midi_bank_region(bank, 0, 0, out)
    });
    assert_eq!(code, StatusCode::Ok);
    region
}

/// The first instrument's name length, copying it into `out` when it fits.
fn name(bank: u64, out: &mut [u8]) -> i32 {
    // SAFETY: `out` is a live slice of the length passed with it.
    unsafe { acacia_audio_midi_bank_instrument_name(bank, 0, out.as_mut_ptr(), out.len() as i32) }
}

/// The bank's sample at `index`, published as its own asset.
fn bank_sample(bank: u64, index: u32) -> Sample {
    let mut uuid = [0; 16];
    let (code, handle) = kept(0, |out| {
        acacia_audio_midi_bank_sample(bank, index, Out::from(&mut uuid), out)
    });
    assert_eq!(code, StatusCode::Ok);
    Sample(handle)
}

fn assert_dls_unavailable(code: StatusCode, handle: u64) {
    assert_eq!((code, handle), (StatusCode::InvalidArgument, 99));
    assert!(
        acacia_scripting_core::error_buffer::peek_last_error()
            .contains("DLS loading requires the wav feature")
    );
}

/// The same bank as the DLS query fixture, built without a file decoder.
fn query_bank() -> Bank {
    let source = pcm_sample(&[-1.0, 0.0, 127.0 / 128.0, -0.5]);
    let mut definition = instrument();
    definition.bank = 130;
    definition.program = 7;
    definition.drums = 1;
    definition.name_length = 15;
    let mut region = region();
    region.velocity_low = 64;
    region.key_group = 5;
    region.self_non_exclusive = 1;
    region.has_articulation = 1;
    region.articulation.pan = 0.5;
    region.sample_options = FfiMidiSampleOptions {
        root_key: 64,
        fine_tune_cents: -13.0,
        gain_db: -3.0,
        looping: 1,
        loop_start: 1,
        loop_length: 3,
    };
    let mut handle = 99;
    assert_eq!(
        create(
            &[source.0],
            &[definition],
            &[region],
            b"test instrument",
            &limits(),
            &mut handle
        ),
        StatusCode::Ok
    );
    Bank(handle)
}

#[test]
fn midi_bank_dls_queries_preserve_articulation_and_independent_sample_ownership() {
    let options = dls::sample_options(64, -13, -3, Some((1, 3)));
    let art = dls::articulation(&[(0, 0, 4, 0, 250 * 65536)]);
    let pcm = dls::wave(8, &[0, 128, 255, 64], &options);
    let mut bytes = dls::collection(&[dls::region(0, &[], &art)], &[], &[0], &pcm);
    let mut banks = vec![query_bank()];
    let (code, handle) = imported(&bytes);
    if cfg!(feature = "wav") {
        assert_eq!(code, StatusCode::Ok);
        banks.push(Bank(handle));
    } else {
        assert_dls_unavailable(code, handle);
    }
    bytes.fill(0);
    for bank in banks {
        assert_bank_queries(bank);
    }
}

fn assert_bank_queries(bank: Bank) {
    let info = info(bank.0);
    assert_eq!(
        (info.decoded_bytes, info.samples, info.instruments),
        (16, 1, 1)
    );
    let (code, index) = kept(-99, |out| {
        acacia_audio_midi_bank_find(bank.0, 130, 7, 1, out)
    });
    assert_eq!((code, index), (StatusCode::Ok, 0));
    let (code, index) = kept(-99, |out| {
        acacia_audio_midi_bank_find(bank.0, 130, 7, 0, out)
    });
    assert_eq!((code, index), (StatusCode::Ok, -1));
    let definition = definition(bank.0);
    assert_eq!(
        (
            definition.bank,
            definition.program,
            definition.drums,
            definition.region_count
        ),
        (130, 7, 1, 1)
    );
    assert_eq!(
        (
            definition.articulation.lfo_hz,
            definition.articulation.amplitude.sustain
        ),
        (5.0, 1.0)
    );
    let mut text = [0xa5; 15];
    // SAFETY: a null destination with zero capacity is a size query.
    let required = unsafe { acacia_audio_midi_bank_instrument_name(bank.0, 0, ptr::null_mut(), 0) };
    assert_eq!(required, 15);
    assert_eq!(name(bank.0, &mut text[..14]), 15);
    assert_eq!(text, [0xa5; 15]);
    assert_eq!(name(bank.0, &mut text), 15);
    assert_eq!(&text, b"test instrument");
    let region = stored_region(bank.0);
    assert_eq!(
        (
            region.key_low,
            region.key_high,
            region.velocity_low,
            region.velocity_high
        ),
        (0, 127, 64, 127)
    );
    assert_eq!(
        (
            region.key_group,
            region.self_non_exclusive,
            region.has_articulation
        ),
        (5, 1, 1)
    );
    assert_eq!(region.articulation.pan, 0.5);
    assert_eq!(
        (
            region.sample_options.root_key,
            region.sample_options.fine_tune_cents,
            region.sample_options.gain_db
        ),
        (64, -13.0, -3.0)
    );
    assert_eq!(
        (
            region.sample_options.looping,
            region.sample_options.loop_start,
            region.sample_options.loop_length
        ),
        (1, 1, 3)
    );
    let sample = bank_sample(bank.0, 0);
    drop(bank);
    let clip = loaded_asset::<AudioClip>(sample.0).unwrap();
    assert_eq!(
        (clip.frames, clip.sample_rate, clip.channels),
        (4, 48_000, 1)
    );
    let AudioClipData::Buffer(pcm) = &clip.data else {
        panic!("DLS PCM");
    };
    assert_eq!(pcm.as_ref(), &[-1.0, 0.0, 127.0 / 128.0, -0.5]);
}

#[test]
fn midi_bank_create_copies_definition_arrays_and_shares_pcm_after_source_release() {
    let source = sample();
    let mut definitions = [
        instrument(),
        FfiMidiInstrument {
            bank: 1,
            program: 3,
            drums: 1,
            ..instrument()
        },
    ];
    let mut names = "琴".as_bytes().to_vec();
    definitions[0].name_length = names.len() as u32;
    let mut regions = [FfiMidiRegion {
        sample_options: FfiMidiSampleOptions {
            loop_start: 2,
            loop_length: 6,
            looping: 1,
            root_key: 60,
            ..NO_SAMPLE_OPTIONS
        },
        ..region()
    }];
    let mut handle = 0;
    let mut options = limits();
    options.max_decoded_bytes = 32;
    assert_eq!(
        create(
            &[source.0, source.0],
            &definitions,
            &regions,
            &names,
            &options,
            &mut handle
        ),
        StatusCode::Ok
    );
    let bank = Bank(handle);
    let original = loaded_asset::<AudioClip>(source.0).unwrap();
    drop(source);
    definitions[0].program = 99;
    regions[0].sample_options.root_key = 99;
    names.fill(0);
    let info = info(bank.0);
    assert_eq!(
        (info.decoded_bytes, info.samples, info.instruments),
        (32, 2, 2)
    );
    let definition = definition(bank.0);
    assert_eq!(definition.program, 0);
    assert_ne!(definition.program, definitions[0].program);
    let mut out = [0; 3];
    assert_eq!(name(bank.0, &mut out), 3);
    assert_eq!(&out, "琴".as_bytes());
    let stored = stored_region(bank.0);
    assert_eq!(stored.sample_options.root_key, 60);
    assert_ne!(
        stored.sample_options.root_key,
        regions[0].sample_options.root_key
    );
    let sample = bank_sample(bank.0, 1);
    drop(bank);
    let returned = loaded_asset::<AudioClip>(sample.0).unwrap();
    let (AudioClipData::Buffer(first), AudioClipData::Buffer(second)) =
        (&original.data, &returned.data)
    else {
        panic!("buffered samples");
    };
    assert!(Arc::ptr_eq(first, second));
}

#[path = "midi_bank_errors.rs"]
mod errors;

#[path = "midi_bank_memory.rs"]
mod memory;
