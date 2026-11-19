//! The typed mixer settings reaching a mix that exists. A graph built from the
//! config already holds its windows, so only a changed file sends anything.
//! Concurrency groups, bus bindings and output rows live outside the graph, so a
//! game that starts sets them up here too.

use acacia_ecs::World;

use crate::config::ConcurrencyGroupConfig;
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

/// Set up the groups a mixer declares, beside any a game set up itself.
pub(super) fn install_concurrency(world: &mut World) {
    let groups = world.resource::<AudioConfig>().concurrency.clone();
    apply_concurrency(world, &[], &groups);
}

/// Bring the groups from `previous` to `next`. A group with members playing
/// refuses both removal and change, and keeps what it had until they finish.
fn apply_concurrency(
    world: &mut World,
    previous: &[ConcurrencyGroupConfig],
    next: &[ConcurrencyGroupConfig],
) {
    let Some(state) = world.get_resource_mut::<AudioState>() else {
        return;
    };
    for group in previous {
        if next.iter().any(|kept| kept.name == group.name) {
            continue;
        }
        if let Err(error) = state.remove_concurrency(&group.name) {
            eprintln!(
                "warning: audio concurrency group '{}' refused removal: {error}",
                group.name
            );
        }
    }
    for group in next {
        let before = previous
            .iter()
            .find(|declared| declared.name == group.name)
            .map(|declared| declared.settings);
        if before == Some(group.settings) {
            continue;
        }
        if let Err(error) = state.configure_concurrency(&group.name, group.settings) {
            eprintln!(
                "warning: audio concurrency group '{}' refused: {error}",
                group.name
            );
        }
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

/// Let go of the rows the mix in the world runs, while it still runs, for
/// [`install_output_rows`] to open on the mix that replaces it.
pub(super) fn release_output_rows(world: &mut World) {
    let declared = world.resource::<AudioConfig>().clone();
    apply_output_rows(world, &declared, &AudioConfig::default());
}

/// Open the outputs, object routing and haptic buses a mixer declares.
pub(super) fn install_output_rows(world: &mut World) {
    let declared = world.resource::<AudioConfig>().clone();
    apply_output_rows(world, &AudioConfig::default(), &declared);
}

/// Bring the rows from `previous` to `next`. What a row asks of the host can be
/// missing where the game runs, so a refused row is logged and the game runs on
/// without it.
fn apply_output_rows(world: &World, previous: &AudioConfig, next: &AudioConfig) {
    let resources = world.resources();
    let (Some(mut state), Some(mut mixer)) = (
        resources.borrow_mut::<AudioState>(),
        resources.borrow_mut::<AudioMixer>(),
    ) else {
        return;
    };
    for row in &previous.secondary_outputs {
        if !next.secondary_outputs.contains(row) {
            state.close_secondary_output(&row.name);
        }
    }
    for row in &next.secondary_outputs {
        if previous.secondary_outputs.contains(row) {
            continue;
        }
        let opened = row.output_config().and_then(|output| {
            state
                .open_secondary_output(&mut mixer, &output)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = opened {
            eprintln!(
                "warning: audio secondary output '{}' refused: {error}",
                row.name
            );
        }
    }
    if previous.audio_objects != next.audio_objects {
        state.clear_audio_objects();
        if next.audio_objects.len() > 1 {
            eprintln!(
                "warning: audio objects take one row, and the file has {}: the first holds",
                next.audio_objects.len()
            );
        }
        if let Some(row) = next.audio_objects.first()
            && let Err(error) = state.set_audio_objects(&mixer, row)
        {
            eprintln!("warning: audio objects on '{}' refused: {error}", row.bus);
        }
    }
    for row in &previous.haptic_buses {
        if !next.haptic_buses.contains(row)
            && let Err(error) = state.stop_haptic_bus(&mut mixer, &row.bus)
        {
            eprintln!("warning: audio haptic bus '{}' refused: {error}", row.bus);
        }
    }
    for row in &next.haptic_buses {
        if previous.haptic_buses.contains(row) {
            continue;
        }
        if let Err(error) = state.start_haptic_bus(
            &mut mixer,
            &row.bus,
            row.device,
            row.low_gain,
            row.high_gain,
            &row.envelope,
        ) {
            eprintln!("warning: audio haptic bus '{}' refused: {error}", row.bus);
        }
    }
}

/// Bring the running mix to `next`, before it replaces the settings the world
/// holds. Runs after `next` was validated, and cannot refuse it any more: what
/// the mix alone can refuse is logged, and the mix keeps what it had.
pub(crate) fn apply_mixer_settings(world: &mut World, next: &AudioConfig) {
    let Some(previous) = world.get_resource::<AudioConfig>().map(|held| held.clone()) else {
        return;
    };
    for (bus, window) in changed_windows(&previous, next) {
        if let Err(error) = send_window(world, &bus, window) {
            eprintln!("warning: audio HDR window of '{bus}' refused: {error}");
        }
    }
    if previous.bus_bindings != next.bus_bindings {
        install(world, next.bus_bindings.clone());
    }
    apply_concurrency(world, &previous.concurrency, &next.concurrency);
    apply_output_rows(world, &previous, next);
    if previous.ambisonic_order != next.ambisonic_order
        && let Some(state) = world.get_resource_mut::<AudioState>()
    {
        state.set_soundfield_order_cap(next.ambisonic_order);
    }
}

#[cfg(test)]
#[path = "../tests/plugin/mixer_settings.rs"]
mod tests;
