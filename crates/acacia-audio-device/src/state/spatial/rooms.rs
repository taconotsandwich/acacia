use acacia_audio_spatial::ListenerSelectionInternal;
use acacia_audio_spatial::RoomGraphInternal;
use acacia_audio_spatial::VoicePathsInternal;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use acacia_core::Entity;

use crate::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::SpatialCommand;
use acacia_audio_spatial::spatial::paths::VoicePaths;
use acacia_audio_spatial::spatial::rooms::reflections::ReflectionScene;
use acacia_audio_spatial::spatial::rooms::{ReflectiveRoom, RoomGraph};
use acacia_audio_spatial::{reverb_zone::ReverbZone, spatial::listeners::ListenerSelection};

impl AudioState {}

pub trait AudioStateInternal: Sized {
    fn set_room_issues(&mut self, issues: Vec<String>);

    /// Make the reverb zones owned by rooms match `desired`, one per room
    /// entity. A rejected zone is reported and tried again next update.
    fn sync_room_zones(&mut self, desired: &[(Entity, ReverbZone)], issues: &mut Vec<String>);

    /// Publish each live voice's routes when they change. With no rooms, no
    /// emitters, and nothing published this returns at once, so a scene with
    /// none of them sends no commands. A full queue leaves the old value and
    /// retries next update.
    fn update_room_paths(&mut self, graph: &RoomGraph);

    /// Hand the mixer what each voice adds beside its direct path: the walls of
    /// the room it shares with its listeners, and the other positions of its
    /// emitter. With reflections off, no emitters, and nothing published no
    /// command leaves here, so this costs a scene nothing.
    fn update_room_reflections(
        &mut self,
        graph: &RoomGraph,
        rooms: &[ReflectiveRoom],
        issues: &mut Vec<String>,
    );
}

impl AudioStateInternal for AudioState {
    fn set_room_issues(&mut self, issues: Vec<String>) {
        self.lanes.spatial.issues = issues;
    }

    /// Make the reverb zones owned by rooms match `desired`, one per room
    /// entity. A rejected zone is reported and tried again next update.
    fn sync_room_zones(&mut self, desired: &[(Entity, ReverbZone)], issues: &mut Vec<String>) {
        let mut zones = std::mem::take(&mut self.lanes.spatial.zones);
        zones.retain(|entity, id| {
            let wanted = desired.iter().any(|(owner, _)| owner == entity);
            if !wanted {
                self.remove_reverb_zone(*id).ok();
            }
            wanted
        });
        for &(entity, zone) in desired {
            let result = match zones.get(&entity) {
                Some(&id) => match self.reverb_zone(id) {
                    Ok(current) if current == zone => Ok(()),
                    Ok(_) => self.set_reverb_zone(id, zone),
                    // The registry was reset: a runtime restart clears it.
                    Err(_) => self.add_reverb_zone(zone).map(|id| {
                        zones.insert(entity, id);
                    }),
                },
                None => self.add_reverb_zone(zone).map(|id| {
                    zones.insert(entity, id);
                }),
            };
            if let Err(error) = result {
                issues.push(format!("room reverb zone: {error}"));
            }
        }
        self.lanes.spatial.zones = zones;
    }

    /// Publish each live voice's routes when they change. With no rooms, no
    /// emitters, and nothing published this returns at once, so a scene with
    /// none of them sends no commands. A full queue leaves the old value and
    /// retries next update.
    fn update_room_paths(&mut self, graph: &RoomGraph) {
        if graph.is_empty() && self.lanes.spatial.paths.is_empty() && !self.has_voice_emitters() {
            return;
        }
        let listeners = self.listeners();
        let mut updates = Vec::new();
        for (&voice, tracked) in self.tracked_voices.iter() {
            if tracked.monitor.read().state.is_terminal() {
                continue;
            }
            let position = *tracked
                .position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let selection = ListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire));
            let diffraction = &self.lanes.spatial.diffraction;
            let paths = position.map_or_else(VoicePaths::default, |position| {
                match self.voice_emitter(voice) {
                    Some(emitter) => {
                        graph.emitter_paths(position, emitter, &listeners, selection, diffraction)
                    }
                    None => graph.paths(position, &listeners, selection, diffraction),
                }
            });
            if paths != self.voice_paths(voice) {
                updates.push((voice, paths));
            }
        }
        for (voice_id, paths) in updates {
            let command = AudioCommand::Spatial(SpatialCommand::SetVoicePaths { voice_id, paths });
            if self.send_control(command).is_ok() {
                self.lanes.spatial.paths.insert(voice_id, paths);
            }
        }
        let tracked = &self.tracked_voices;
        self.lanes
            .spatial
            .paths
            .retain(|voice, paths| tracked.contains_key(voice) && *paths != VoicePaths::default());
    }

    /// Hand the mixer what each voice adds beside its direct path: the walls of
    /// the room it shares with its listeners, and the other positions of its
    /// emitter. With reflections off, no emitters, and nothing published no
    /// command leaves here, so this costs a scene nothing.
    fn update_room_reflections(
        &mut self,
        graph: &RoomGraph,
        rooms: &[ReflectiveRoom],
        issues: &mut Vec<String>,
    ) {
        let settings = *self.reflection_settings();
        if !self.has_published_taps() && !settings.enabled && !self.has_voice_emitters() {
            return;
        }
        let scene = ReflectionScene::new(
            graph,
            rooms,
            settings,
            self.speed_of_sound,
            self.clock.sample_rate(),
        );
        let listeners = self.listeners();
        let mut desired = HashMap::new();
        for (&voice, tracked) in self.tracked_voices.iter() {
            if tracked.monitor.read().state.is_terminal() {
                continue;
            }
            let position = *tracked
                .position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(position) = position else { continue };
            let emitter = self.voice_emitter(voice);
            if emitter.is_none() && !settings.enabled {
                continue;
            }
            let selection = ListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire));
            // The listeners the mixer will mix this voice for, from the routes
            // it was given. What each of them hears is worked out from where it
            // really stands.
            let routed = self.voice_paths(voice).listeners(&listeners);
            let mix = routed
                .as_ref()
                .unwrap_or(&listeners)
                .select(selection, position);
            let mut taps = Vec::new();
            let mut reflections = Vec::new();
            for (slot, _, _) in mix.iter() {
                let Some(listener) = listeners.get(slot) else {
                    continue;
                };
                let listener = listener.state.position;
                let mut source = position;
                if let Some(emitter) = emitter {
                    source = emitter.nearest_position(listener);
                    let diffraction = &self.lanes.spatial.diffraction;
                    graph.emitter_taps(position, emitter, slot, listener, diffraction, &mut taps);
                }
                if settings.enabled {
                    scene.collect(position, source, slot, listener, &mut reflections);
                }
            }
            taps.extend(scene.taps(reflections));
            if !taps.is_empty() {
                desired.insert(voice, taps.into_boxed_slice());
            }
        }
        self.publish_voice_taps(desired, issues);
    }
}
