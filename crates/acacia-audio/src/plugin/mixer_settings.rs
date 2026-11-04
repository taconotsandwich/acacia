//! The typed mixer settings reaching a mix that exists. A graph built from the
//! config already holds its windows, so only a changed file sends anything.
//! Concurrency groups and bus bindings live outside the graph, so a game that
//! starts sets them up here too.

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

/// Bring the running mix to `next`, before it replaces the settings the world
/// holds. Runs after `next` was validated, and cannot refuse it any more: what
/// the mix alone can refuse is logged, and the mix keeps what it had.
pub(crate) fn apply_mixer_settings(world: &mut World, next: &AudioConfig) {
    let (windows, bindings_changed, groups) = {
        let Some(previous) = world.get_resource::<AudioConfig>() else {
            return;
        };
        (
            changed_windows(&previous, next),
            previous.bus_bindings != next.bus_bindings,
            previous.concurrency.clone(),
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
    apply_concurrency(world, &groups, &next.concurrency);
}

#[cfg(test)]
#[path = "../tests/plugin/mixer_settings.rs"]
mod tests;
