use serde::{Deserialize, Serialize};

use crate::dsp::gain_to_db;
use crate::event::globals::GlobalTable;
use crate::event::parameter_value::{invalid, normalize};
use crate::event::{ParameterDefinition, ParameterFlags, ParameterKind, nested_field};
use crate::{AudioError, AudioMixer, EnvelopeOptions};

/// Any nonzero rate: the table has none yet, and the option ranges do not use it.
const VALIDATION_RATE: u32 = 48_000;

/// One bus level feeding one global parameter, in dBFS and clamped to its range.
///
/// The meter reads the bus's envelope analyzer. A bus has one, so it takes one
/// meter, and a meter finding an envelope already running reads that one with
/// its ballistics instead of replacing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBusMeter {
    pub bus: String,
    pub parameter: String,
    /// Ballistics of the envelope the meter starts. They advance per sample, so
    /// the reading does not depend on block size.
    #[serde(default)]
    pub envelope: EnvelopeOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBusMeterInspection {
    pub bus: String,
    pub parameter: String,
    /// The latest reading before the parameter's range clamps it.
    pub level_db: Option<f32>,
    /// False while the meter reads an envelope something else started.
    pub started_envelope: bool,
    pub error: Option<String>,
}

pub(super) fn validate_meters(
    meters: &[AudioBusMeter],
    parameters: &[ParameterDefinition],
) -> Result<(), AudioError> {
    for (index, meter) in meters.iter().enumerate() {
        let rejected = |field: &str, reason: String| {
            Err(AudioError::InvalidEvent(format!(
                "meters[{index}].{field}: {reason}"
            )))
        };
        if meter.bus.is_empty() {
            return rejected("bus", "must not be empty".into());
        }
        nested_field(
            &format!("meters[{index}]"),
            meter.envelope.validate(VALIDATION_RATE),
        )?;
        let name = &meter.parameter;
        let Some(parameter) = parameters.iter().find(|known| known.name == *name) else {
            return rejected(
                "parameter",
                format!(
                    "unknown parameter '{name}'; the table must declare it as a global parameter"
                ),
            );
        };
        if !matches!(parameter.kind, ParameterKind::Continuous { .. }) {
            return rejected(
                "parameter",
                format!("a meter writes decibels, so '{name}' must be continuous"),
            );
        }
        let earlier = &meters[..index];
        if earlier.iter().any(|other| other.bus == meter.bus) {
            return rejected(
                "bus",
                "a bus has one envelope analyzer, and another meter already reads it".into(),
            );
        }
        if earlier.iter().any(|other| other.parameter == *name) {
            return rejected(
                "parameter",
                "another meter already writes this parameter".into(),
            );
        }
    }
    Ok(())
}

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
    pub(super) fn update(
        &mut self,
        meters: &[AudioBusMeter],
        globals: &mut GlobalTable,
        mixer: &mut AudioMixer,
    ) {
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
    if !global.definition.flags.contains(ParameterFlags::VELOCITY) {
        global.value.value = global.value.target;
    }
    Ok(())
}
