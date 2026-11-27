//! Output rows as field edits. A row is checked on the engine before the first
//! edit reaches the file, because the settings journal does not check it. Taking
//! a row out is not checked, so a refused one can always go.

use acacia_audio::{AmbisonicOrder, AudioConfig, AudioObjectConfig};
use acacia_audio_mixer::{config::HapticBusRow, config::SecondaryOutputRow};

use acacia_audio_session_editor::document::FieldEdit;

use super::engine::check_rows;

const SECONDARY: &str = "secondary_outputs";
const ORDER: &str = "ambisonic_order";
const OBJECTS: &str = "audio_objects";
const HAPTIC: &str = "haptic_buses";

/// The edits of one command, which undo as one step.
#[derive(Debug)]
pub(super) struct Plan {
    pub(super) label: String,
    pub(super) edits: Vec<FieldEdit>,
}

/// Put `row` in the place of the one `same` finds, or after the others. Says
/// which place it took, and the edit that makes a new one.
fn place<T>(
    list: &str,
    rows: &mut Vec<T>,
    row: T,
    same: impl Fn(&T) -> bool,
) -> (usize, Vec<FieldEdit>) {
    if let Some(index) = rows.iter().position(same) {
        rows[index] = row;
        return (index, Vec::new());
    }
    rows.push(row);
    let add = FieldEdit::Add {
        path: list.to_owned(),
    };
    (rows.len() - 1, vec![add])
}

fn remove<T>(
    list: &str,
    rows: &[T],
    same: impl Fn(&T) -> bool,
    missing: String,
) -> Result<Vec<FieldEdit>, String> {
    let index = rows.iter().position(same).ok_or(missing)?;
    Ok(vec![FieldEdit::Remove {
        path: list.to_owned(),
        index,
    }])
}

/// Set a secondary output by its name, adding it when the file has no such row.
pub(super) fn plan_secondary(
    config: &AudioConfig,
    row: SecondaryOutputRow,
) -> Result<Plan, String> {
    let mut candidate = config.clone();
    let (index, mut edits) = place(
        SECONDARY,
        &mut candidate.secondary_outputs,
        row.clone(),
        |other| other.name == row.name,
    );
    check_rows(&candidate)?;
    let set =
        |field: &str, value: String| FieldEdit::set(format!("{SECONDARY}[{index}].{field}"), value);
    edits.extend([
        set("name", row.name.clone()),
        set("bus", row.bus),
        set("device", row.device),
        set("backend", row.backend),
        set("volume_db", row.volume_db.to_string()),
    ]);
    Ok(Plan {
        label: format!("Set secondary output {}", row.name),
        edits,
    })
}

pub(super) fn plan_remove_secondary(config: &AudioConfig, name: &str) -> Result<Plan, String> {
    Ok(Plan {
        label: format!("Remove secondary output {name}"),
        edits: remove(
            SECONDARY,
            &config.secondary_outputs,
            |row| row.name == name,
            format!("The file has no secondary output '{name}'."),
        )?,
    })
}

pub(super) fn plan_order(order: AmbisonicOrder) -> Result<Plan, String> {
    order
        .validate()
        .map_err(|error| format!("Ambisonic order: {error}"))?;
    Ok(Plan {
        label: format!("Set ambisonic order {}", order.0),
        edits: vec![FieldEdit::set(ORDER, order.0.to_string())],
    })
}

/// Set the audio objects row. The engine takes one, so a file that has more
/// must be cleared first.
pub(super) fn plan_objects(config: &AudioConfig, row: AudioObjectConfig) -> Result<Plan, String> {
    let mut candidate = config.clone();
    let (index, mut edits) = place(OBJECTS, &mut candidate.audio_objects, row.clone(), |_| true);
    check_rows(&candidate)?;
    let set =
        |field: &str, value: String| FieldEdit::set(format!("{OBJECTS}[{index}].{field}"), value);
    edits.extend([
        set("bus", row.bus.clone()),
        set("max_objects", row.max_objects.to_string()),
        set("fallback", format!("{:?}", row.fallback)),
    ]);
    Ok(Plan {
        label: format!("Set audio objects on {}", row.bus),
        edits,
    })
}

pub(super) fn plan_clear_objects(config: &AudioConfig) -> Result<Plan, String> {
    if config.audio_objects.is_empty() {
        return Err("The file has no audio objects row.".to_owned());
    }
    let edits = (0..config.audio_objects.len())
        .rev()
        .map(|index| FieldEdit::Remove {
            path: OBJECTS.to_owned(),
            index,
        })
        .collect();
    Ok(Plan {
        label: "Clear audio objects".to_owned(),
        edits,
    })
}

/// Set a haptic bus by its bus, adding it when the file has no such row.
pub(super) fn plan_haptic(config: &AudioConfig, row: HapticBusRow) -> Result<Plan, String> {
    let mut candidate = config.clone();
    let (index, mut edits) = place(HAPTIC, &mut candidate.haptic_buses, row.clone(), |other| {
        other.bus == row.bus
    });
    check_rows(&candidate)?;
    let set =
        |field: &str, value: String| FieldEdit::set(format!("{HAPTIC}[{index}].{field}"), value);
    edits.extend([
        set("bus", row.bus.clone()),
        set("device", row.device.to_string()),
        set("low_gain", row.low_gain.to_string()),
        set("high_gain", row.high_gain.to_string()),
        set("envelope.attack_ms", row.envelope.attack_ms.to_string()),
        set("envelope.release_ms", row.envelope.release_ms.to_string()),
        set("envelope.hop_size", row.envelope.hop_size.to_string()),
        set("envelope.mode", format!("{:?}", row.envelope.mode)),
    ]);
    Ok(Plan {
        label: format!("Set haptic bus {}", row.bus),
        edits,
    })
}

pub(super) fn plan_remove_haptic(config: &AudioConfig, bus: &str) -> Result<Plan, String> {
    Ok(Plan {
        label: format!("Remove haptic bus {bus}"),
        edits: remove(
            HAPTIC,
            &config.haptic_buses,
            |row| row.bus == bus,
            format!("The file has no haptic bus '{bus}'."),
        )?,
    })
}
