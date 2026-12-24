//! The typed mixer settings reaching a mix that exists. A graph built from the
//! config already holds its windows, so only a changed file sends anything.
//! Concurrency groups, bus bindings and output rows live outside the graph, so a
//! game that starts sets them up here too.

use acacia_ecs::World;

use crate::AudioEvents;
use acacia_audio_mixer::{config::AudioMixerSettings, event::bus_bindings::AudioBusBindings};

/// Install the table a mixer declares. A mixer that declares none leaves the
/// table a game installed itself.
pub(super) fn install_bus_bindings(world: &mut World) {
    let table = world.resource::<AudioMixerSettings>().bus_bindings.clone();
    if table != AudioBusBindings::default() {
        install(world, table);
    }
}

fn install(world: &mut World, table: AudioBusBindings) {
    let Some(mut events) = world.get_resource_mut::<AudioEvents>() else {
        return;
    };
    if let Err(error) = events.set_audio_bus_bindings(table) {
        eprintln!("warning: audio bus bindings refused: {error}");
    }
}

pub(crate) fn apply_event_settings(world: &mut World, next: &AudioMixerSettings) {
    let changed = world
        .get_resource::<AudioMixerSettings>()
        .is_some_and(|previous| previous.bus_bindings != next.bus_bindings);
    if changed {
        install(world, next.bus_bindings.clone());
    }
}

#[cfg(test)]
#[path = "../tests/plugin/mixer_settings.rs"]
pub(crate) mod tests;
