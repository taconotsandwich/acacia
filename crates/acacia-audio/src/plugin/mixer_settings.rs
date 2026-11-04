//! The typed mixer settings reaching a mix that exists. A graph built from the
//! config already holds its windows, so only a changed file sends anything.

use acacia_ecs::World;

use crate::{AudioBusBindings, AudioConfig, AudioEvents, AudioMixer, AudioState, HdrConfig};

/// Install the table a mixer declares. A mixer that declares none leaves the
/// table a game installed itself.
pub(super) fn install_bus_bindings(world: &mut World) {
    let table = world.resource::<AudioConfig>().bus_bindings.clone();
    if table != AudioBusBindings::default() {
        install(world, table);
    }
}

fn install(world: &mut World, table: AudioBusBindings) {
    let Some(events) = world.get_resource_mut::<AudioEvents>() else {
        return;
    };
    if let Err(error) = events.set_audio_bus_bindings(table) {
        eprintln!("warning: audio bus bindings refused: {error}");
    }
}

/// The windows `next` changes from `previous`, by the bus name the mix knows.
/// A bus the file gained has no place in the running graph, which logs and
/// waits for the next build.
fn changed_windows(previous: &AudioConfig, next: &AudioConfig) -> Vec<(String, Option<HdrConfig>)> {
    let mut changed = Vec::new();
    if previous.master.hdr != next.master.hdr {
        changed.push(("Master".to_string(), next.master.hdr));
    }
    for bus in &next.buses {
        let before = previous
            .buses
            .iter()
            .find(|declared| declared.name == bus.name)
            .and_then(|declared| declared.hdr);
        if before != bus.hdr {
            changed.push((bus.name.clone(), bus.hdr));
        }
    }
    changed
}

fn send_window(world: &mut World, bus: &str, window: Option<HdrConfig>) -> Result<(), String> {
    let id = world
        .get_resource::<AudioMixer>()
        .and_then(|mixer| mixer.find_bus(bus))
        .ok_or_else(|| "the running mix has no such bus".to_string())?;
    let Some(state) = world.get_resource_mut::<AudioState>() else {
        return Ok(());
    };
    state
        .set_bus_hdr(id, window)
        .map_err(|error| error.to_string())
}

/// Bring the running mix to `next`, before it replaces the settings the world
/// holds. Runs after `next` was validated, and cannot refuse it any more: what
/// the mix alone can refuse is logged, and the mix keeps what it had.
pub(crate) fn apply_mixer_settings(world: &mut World, next: &AudioConfig) {
    let (windows, bindings_changed) = {
        let Some(previous) = world.get_resource::<AudioConfig>() else {
            return;
        };
        (
            changed_windows(&previous, next),
            previous.bus_bindings != next.bus_bindings,
        )
    };
    for (bus, window) in windows {
        if let Err(error) = send_window(world, &bus, window) {
            eprintln!("warning: audio HDR window of '{bus}' refused: {error}");
        }
    }
    if bindings_changed {
        install(world, next.bus_bindings.clone());
    }
}

#[cfg(test)]
#[path = "../tests/plugin/mixer_settings.rs"]
mod tests;
