use std::collections::HashMap;
use std::sync::atomic::Ordering;

use acacia_core::Entity;

use crate::command::SpatialCommand;
use crate::spatial::paths::VoicePaths;
use crate::spatial::rooms::reflections::ReflectionScene;
use crate::spatial::rooms::{ReflectiveRoom, RoomGraph};
use crate::{AudioCommand, AudioState, ListenerSelection, ReverbZone};

impl AudioState {
    pub(crate) fn set_room_issues(&mut self, issues: Vec<String>) {
        self.lanes.spatial.issues = issues;
    }

    /// Publish each live voice's routes when they change. With no rooms and
    /// nothing published this returns at once, so a scene without rooms sends
    /// no commands. A full queue leaves the old value and retries next update.
    pub(crate) fn update_room_paths(&mut self, graph: &RoomGraph) {
        if graph.is_empty() && self.lanes.spatial.paths.is_empty() {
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
            let paths = position.map_or_else(VoicePaths::default, |position| {
                graph.paths(
                    position,
                    &listeners,
                    selection,
                    &self.lanes.spatial.diffraction,
                )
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

    /// Make the reverb zones owned by rooms match `desired`, one per room
    /// entity. A rejected zone is reported and tried again next update.
    /// Mirror each voice in the walls of the room it shares with its listeners
    /// and hand the mixer what that adds up to. With reflections off and nothing
    /// published no command leaves here, so this costs a scene nothing.
    pub(crate) fn update_room_reflections(
        &mut self,
        graph: &RoomGraph,
        rooms: &[ReflectiveRoom],
        issues: &mut Vec<String>,
    ) {
        let settings = *self.reflection_settings();
        if !self.has_published_taps() && !settings.enabled {
            return;
        }
        let mut desired = HashMap::new();
        if settings.enabled {
            let scene = ReflectionScene {
                graph,
                rooms,
                settings,
                speed_of_sound: self.speed_of_sound,
                sample_rate: self.clock.sample_rate(),
            };
            let listeners = self.listeners();
            for (&voice, tracked) in self.tracked_voices.iter() {
                if tracked.monitor.read().state.is_terminal() {
                    continue;
                }
                let position = *tracked
                    .position
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let Some(position) = position else { continue };
                let selection =
                    ListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire));
                let mut reflections = Vec::new();
                for (slot, listener, _) in listeners.select(selection, position).iter() {
                    scene.collect(
                        position,
                        position,
                        slot,
                        listener.state.position,
                        &mut reflections,
                    );
                }
                let taps = scene.taps(reflections);
                if !taps.is_empty() {
                    desired.insert(voice, taps.into_boxed_slice());
                }
            }
        }
        self.publish_voice_taps(desired, issues);
    }

    pub(crate) fn sync_room_zones(
        &mut self,
        desired: &[(Entity, ReverbZone)],
        issues: &mut Vec<String>,
    ) {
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
}
