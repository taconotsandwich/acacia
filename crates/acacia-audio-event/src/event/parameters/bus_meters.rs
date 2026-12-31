use crate::event::globals::GlobalTable;
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioMixer;
use acacia_audio_effects::effects::gain_to_db;
use acacia_audio_event_model::parameter_value::{invalid, normalize};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::{event::bus_meters::AudioBusMeter, event::bus_meters::AudioBusMeterInspection};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

#[derive(Clone, Default)]
struct MeterRow {
    started_envelope: bool,
    level_db: Option<f32>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct MeterRows {
    rows: Vec<MeterRow>,
    /// Buses whose envelope a replaced table started. The next tick stops them,
    /// since replacing the table has no mixer to hand.
    retired: Vec<String>,
}

impl MeterRows {
    pub(super) fn replace(&mut self, old: &[AudioBusMeter], count: usize) {
        for (meter, row) in old.iter().zip(&self.rows) {
            if row.started_envelope {
                self.retired.push(meter.bus.clone());
            }
        }
        self.rows = vec![MeterRow::default(); count];
    }

    pub(super) fn error(&self, index: usize) -> Option<Option<&str>> {
        self.rows.get(index).map(|row| row.error.as_deref())
    }

    pub(super) fn inspection(&self, meters: &[AudioBusMeter]) -> Vec<AudioBusMeterInspection> {
        meters
            .iter()
            .zip(&self.rows)
            .map(|(meter, row)| AudioBusMeterInspection {
                bus: meter.bus.clone(),
                parameter: meter.parameter.clone(),
                level_db: row.level_db,
                started_envelope: row.started_envelope,
                error: row.error.clone(),
            })
            .collect()
    }

    /// Reads each bus and writes its parameter. This sends the audio thread
    /// nothing once the envelopes are running.
    pub(super) fn update(&mut self, meters: &[AudioBusMeter], globals: &mut GlobalTable, mixer: &mut AudioMixer) {
        self.retired.retain(|path| match mixer.find_bus(path) {
            Some(bus) => mixer.stop_envelope(bus).is_err(),
            None => false,
        });
        for (meter, row) in meters.iter().zip(&mut self.rows) {
            let result = read_meter(meter, row, globals, mixer);
            row.error = result.err().map(|error| error.to_string());
        }
    }
}

fn read_meter(
    meter: &AudioBusMeter,
    row: &mut MeterRow,
    globals: &mut GlobalTable,
    mixer: &mut AudioMixer,
) -> Result<(), AudioError> {
    let bus = mixer
        .find_bus(&meter.bus)
        .ok_or_else(|| AudioError::InvalidBus(meter.bus.clone()))?;
    if !mixer.envelope_running(bus) {
        mixer.start_envelope(bus, &meter.envelope)?;
        row.started_envelope = true;
    }
    // Nothing is published until the bus has rendered a hop.
    let Some(snapshot) = mixer.envelope(bus) else {
        return Ok(());
    };
    let level_db = gain_to_db(snapshot.level);
    row.level_db = Some(level_db);
    let global = globals
        .get_mut(&meter.parameter)
        .ok_or_else(|| invalid("bus meter parameter is not registered"))?;
    // Direct, because a read-only parameter refuses the game and not its meter.
    global.value.target = normalize(&global.definition.kind, level_db)?;
    if !global.definition.flags.contains(AudioEventParameterFlags::VELOCITY) {
        global.value.value = global.value.target;
    }
    Ok(())
}
