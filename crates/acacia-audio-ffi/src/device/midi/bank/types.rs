use super::articulation::{articulation_info, resolve_articulation};
use super::*;
use crate::ffi_types::FfiMidiSampleOptions;

pub(super) fn resolve_bank_options(value: FfiMidiBankOptions) -> Result<MidiBankOptions, StatusCode> {
    let value = MidiBankOptions::default()
        .with_max_file_bytes(value.max_file_bytes)
        .with_max_decoded_bytes(value.max_decoded_bytes)
        .with_max_samples(value.max_samples)
        .with_max_instruments(value.max_instruments)
        .with_max_regions(value.max_regions);
    value.validate().map_err(status_from_audio_error)?;
    Ok(value)
}

fn resolve_sample_options(
    value: FfiMidiSampleOptions,
) -> Result<acacia_audio_midi::bank::MidiSampleOptions, StatusCode> {
    Ok({
        let mut options = acacia_audio_midi::bank::MidiSampleOptions::default()
            .with_root_key(value.root_key)
            .with_fine_tune_cents(value.fine_tune_cents)
            .with_gain_db(value.gain_db);
        options.loop_region = flag(value.looping)?.then_some(acacia_audio_midi::bank::MidiSampleLoop {
            start_frame: value.loop_start,
            length_frames: value.loop_length,
        });
        options
    })
}

fn sample_options_info(value: acacia_audio_midi::bank::MidiSampleOptions) -> FfiMidiSampleOptions {
    FfiMidiSampleOptions {
        root_key: value.root_key,
        fine_tune_cents: value.fine_tune_cents,
        gain_db: value.gain_db,
        loop_start: value.loop_region.map_or(0, |region| region.start_frame),
        loop_length: value.loop_region.map_or(0, |region| region.length_frames),
        looping: u8::from(value.loop_region.is_some()),
    }
}

pub(super) fn resolve_region(value: FfiMidiRegion) -> Result<acacia_audio_midi::bank::MidiRegion, StatusCode> {
    let mut region = acacia_audio_midi::bank::MidiRegion::default()
        .with_sample(value.sample)
        .with_sample_options(resolve_sample_options(value.sample_options)?)
        .with_key_group(value.key_group)
        .with_keys(acacia_audio_midi::bank::MidiKeyRange {
            low: value.key_low,
            high: value.key_high,
        })
        .with_velocities(acacia_audio_midi::bank::MidiKeyRange {
            low: value.velocity_low,
            high: value.velocity_high,
        })
        .with_self_non_exclusive(flag(value.self_non_exclusive)?);
    region.articulation = if flag(value.has_articulation)? {
        Some(resolve_articulation(value.articulation)?)
    } else {
        None
    };
    Ok(region)
}

pub(super) fn region_info(value: &acacia_audio_midi::bank::MidiRegion) -> FfiMidiRegion {
    FfiMidiRegion {
        sample: value.sample,
        sample_options: sample_options_info(value.sample_options),
        key_group: value.key_group,
        key_low: value.keys.low,
        key_high: value.keys.high,
        velocity_low: value.velocities.low,
        velocity_high: value.velocities.high,
        self_non_exclusive: u8::from(value.self_non_exclusive),
        has_articulation: u8::from(value.articulation.is_some()),
        articulation: articulation_info(value.articulation.unwrap_or_default()),
    }
}

/// The instrument's ABI info. `first_region` and `name_offset` are offsets
/// into a creation call's flat arrays, so reads leave them zero.
pub(super) fn instrument_info(value: &acacia_audio_midi::bank::MidiInstrument) -> FfiMidiInstrument {
    FfiMidiInstrument {
        articulation: articulation_info(value.articulation),
        first_region: 0,
        region_count: value.regions.len() as u32,
        name_offset: 0,
        name_length: value.name.len() as u32,
        bank: value.bank,
        program: value.program,
        drums: u8::from(value.drums),
    }
}
