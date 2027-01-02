use acacia_audio_core::engine::RawId as _;
use acacia_audio_spatial::AudioGeometryDimension;
use acacia_audio_spatial::ListenerSelectionInternal;
use acacia_audio_spatial::RoomGraphInternal;
use acacia_audio_spatial::VoicePathsInternal;
use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use super::super::spatial::{ListenerRoomSnapshot, RoomPortalSnapshot, SpatialRoomSnapshot, VoicePortalRouteSnapshot};
use crate::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::SpatialCommand;
use acacia_audio_spatial::spatial::listeners::{AudioListenerSelection, ListenerSet, MAX_LISTENERS};
use acacia_audio_spatial::spatial::paths::VoicePaths;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::spatial::rooms::reflections::{ReflectionScene, ReflectiveRoom};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph2D, Space2D};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph3D, Space3D};

fn dimension_listener_mask(listeners: &ListenerSet, dimension: AudioGeometryDimension) -> u8 {
    let mut mask = 0u8;
    for (slot, _) in listeners.iter() {
        if listeners.zone_filter(slot).dimension == dimension {
            mask |= 1 << slot;
        }
    }
    mask
}

impl AudioState {
    pub(crate) fn set_room_issues(&mut self, issues: Vec<String>) {
        self.lanes.spatial.issues = issues;
    }

    /// Publish each live voice's routes when they change. With no rooms, no
    /// emitters, and nothing published this returns at once, so a scene with
    /// none of them sends no commands. A full queue leaves the old value and
    /// retries next update.
    pub(crate) fn update_room_paths(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
    ) {
        let mut graphs_empty = true;
        #[cfg(feature = "dimension-2d")]
        {
            graphs_empty &= graph_2d.is_empty();
        }
        #[cfg(feature = "dimension-3d")]
        {
            graphs_empty &= graph_3d.is_empty();
        }
        if graphs_empty && self.lanes.spatial.paths.is_empty() && !self.has_voice_emitters() {
            if !self.lanes.spatial.snapshot.is_empty() {
                self.lanes.spatial.snapshot = SpatialRoomSnapshot::default();
            }
            return;
        }
        let listeners = self.listeners();
        #[cfg(feature = "dimension-2d")]
        let mask_2d = dimension_listener_mask(&listeners, AudioGeometryDimension::TwoD);
        #[cfg(feature = "dimension-3d")]
        let mask_3d = dimension_listener_mask(&listeners, AudioGeometryDimension::ThreeD);
        let mut snapshot = SpatialRoomSnapshot::default();
        for (slot, listener) in listeners.iter().filter(|(_, listener)| listener.enabled) {
            let dimension = listeners.zone_filter(slot).dimension;
            let (room, priority) = match dimension {
                AudioGeometryDimension::TwoD => {
                    #[cfg(feature = "dimension-2d")]
                    {
                        graph_2d
                            .room_priority_at(listener.position.to_glam().truncate())
                            .map_or((None, None), |(name, priority)| (Some(name.to_owned()), Some(priority)))
                    }
                    #[cfg(not(feature = "dimension-2d"))]
                    {
                        (None, None)
                    }
                }
                AudioGeometryDimension::ThreeD => {
                    #[cfg(feature = "dimension-3d")]
                    {
                        graph_3d
                            .room_priority_at(listener.position.to_glam())
                            .map_or((None, None), |(name, priority)| (Some(name.to_owned()), Some(priority)))
                    }
                    #[cfg(not(feature = "dimension-3d"))]
                    {
                        (None, None)
                    }
                }
            };
            snapshot.listener_rooms.push(ListenerRoomSnapshot {
                listener: slot,
                dimension,
                room,
                priority,
            });
        }
        #[cfg(feature = "dimension-2d")]
        for portal in graph_2d.inspect_portals() {
            snapshot.portals.push(RoomPortalSnapshot {
                dimension: AudioGeometryDimension::TwoD,
                name: portal.name.clone(),
                front_room: portal.front_room.clone(),
                back_room: portal.back_room.clone(),
                openness: portal.openness,
                active: portal.active,
            });
        }
        #[cfg(feature = "dimension-3d")]
        for portal in graph_3d.inspect_portals() {
            snapshot.portals.push(RoomPortalSnapshot {
                dimension: AudioGeometryDimension::ThreeD,
                name: portal.name.clone(),
                front_room: portal.front_room.clone(),
                back_room: portal.back_room.clone(),
                openness: portal.openness,
                active: portal.active,
            });
        }
        let mut updates = Vec::new();
        for (&voice, tracked) in self.tracked_voices.iter() {
            if tracked.monitor.read().state.is_terminal() {
                continue;
            }
            let position = *tracked
                .position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let selection = AudioListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire));
            let diffraction = &self.lanes.spatial.diffraction;
            let paths = position.map_or_else(VoicePaths::default, |position| {
                let mut merged = VoicePaths::default();
                let emitter = self.voice_emitter(voice);
                #[cfg(feature = "dimension-2d")]
                {
                    let sel = AudioListenerSelection {
                        mask: selection.mask & mask_2d,
                        ..selection
                    };
                    if sel.mask != 0 {
                        let part = match emitter {
                            Some(emitter) => graph_2d.emitter_paths(position, emitter, &listeners, sel, diffraction),
                            None => graph_2d.paths(position.truncate(), &listeners, sel, diffraction),
                        };
                        for slot in 0..MAX_LISTENERS {
                            if part.0[slot].is_some() {
                                merged.0[slot] = part.0[slot];
                            }
                            if (sel.mask & (1 << slot)) != 0
                                && let Some(listener) = listeners.get(slot)
                            {
                                let l_pos = listener.position.to_glam().truncate();
                                let s_pos = emitter
                                    .map_or(position, |item| item.nearest_position(listener.position.to_glam()))
                                    .truncate();
                                if let Some((route, portals)) = graph_2d.route_with_portals(s_pos, l_pos, diffraction) {
                                    snapshot.routes.push(VoicePortalRouteSnapshot {
                                        voice,
                                        listener: slot,
                                        dimension: AudioGeometryDimension::TwoD,
                                        source_room: graph_2d.room_at(s_pos).map(str::to_owned),
                                        listener_room: graph_2d.room_at(l_pos).map(str::to_owned),
                                        portals,
                                        openness: route.openness,
                                        angle: route.angle,
                                        transmission_gain: part.0[slot].map_or(route.openness, |vp| vp.gain),
                                    });
                                }
                            }
                        }
                    }
                }
                #[cfg(feature = "dimension-3d")]
                {
                    let sel = AudioListenerSelection {
                        mask: selection.mask & mask_3d,
                        ..selection
                    };
                    if sel.mask != 0 {
                        let part = match emitter {
                            Some(emitter) => graph_3d.emitter_paths(position, emitter, &listeners, sel, diffraction),
                            None => graph_3d.paths(position, &listeners, sel, diffraction),
                        };
                        for slot in 0..MAX_LISTENERS {
                            if part.0[slot].is_some() {
                                merged.0[slot] = part.0[slot];
                            }
                            if (sel.mask & (1 << slot)) != 0
                                && let Some(listener) = listeners.get(slot)
                            {
                                let l_pos = listener.position;
                                let s_pos = emitter.map_or(position, |item| item.nearest_position(l_pos.to_glam()));
                                if let Some((route, portals)) =
                                    graph_3d.route_with_portals(s_pos, l_pos.to_glam(), diffraction)
                                {
                                    snapshot.routes.push(VoicePortalRouteSnapshot {
                                        voice,
                                        listener: slot,
                                        dimension: AudioGeometryDimension::ThreeD,
                                        source_room: graph_3d.room_at(s_pos).map(str::to_owned),
                                        listener_room: graph_3d.room_at(l_pos.to_glam()).map(str::to_owned),
                                        portals,
                                        openness: route.openness,
                                        angle: route.angle,
                                        transmission_gain: part.0[slot].map_or(route.openness, |vp| vp.gain),
                                    });
                                }
                            }
                        }
                    }
                }
                merged
            });
            if paths != self.voice_paths(voice) {
                updates.push((voice, paths));
            }
        }
        snapshot.routes.sort_by_key(|route| (route.voice.raw(), route.listener));
        self.lanes.spatial.snapshot = snapshot;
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
    pub fn update_room_reflections(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-2d")] rooms_2d: &[ReflectiveRoom<Space2D>],
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
        #[cfg(feature = "dimension-3d")] rooms_3d: &[ReflectiveRoom<Space3D>],
        issues: &mut Vec<String>,
    ) {
        let settings = *self.reflection_settings();
        if !self.has_published_taps() && !settings.enabled && !self.has_voice_emitters() {
            return;
        }
        #[cfg(feature = "dimension-2d")]
        let scene_2d = ReflectionScene::new(
            graph_2d,
            rooms_2d,
            settings,
            self.speed_of_sound,
            self.clock.sample_rate(),
        );
        #[cfg(feature = "dimension-3d")]
        let scene_3d = ReflectionScene::new(
            graph_3d,
            rooms_3d,
            settings,
            self.speed_of_sound,
            self.clock.sample_rate(),
        );
        let listeners = self.listeners();
        let diffraction = &self.lanes.spatial.diffraction;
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
            let selection = AudioListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire));
            // The listeners the mixer will mix this voice for, from the routes
            // it was given. What each of them hears is worked out from where it
            // really stands.
            let routed = self.voice_paths(voice).listeners(&listeners);
            let mix = routed.as_ref().unwrap_or(&listeners).select(selection, position);
            let mut taps = Vec::new();
            #[cfg(feature = "dimension-2d")]
            let mut reflections_2d = Vec::new();
            #[cfg(feature = "dimension-3d")]
            let mut reflections_3d = Vec::new();
            for (slot, _, _) in mix.iter() {
                let Some(listener) = listeners.get(slot) else {
                    continue;
                };
                let listener = listener.position;
                let source = emitter.map_or(position, |emitter| emitter.nearest_position(listener.to_glam()));
                match listeners.zone_filter(slot).dimension {
                    AudioGeometryDimension::TwoD => {
                        #[cfg(feature = "dimension-2d")]
                        {
                            if let Some(emitter) = emitter {
                                graph_2d.emitter_taps(
                                    position,
                                    emitter,
                                    slot,
                                    listener.to_glam(),
                                    diffraction,
                                    &mut taps,
                                );
                            }
                            if settings.enabled {
                                scene_2d.collect(
                                    position.truncate(),
                                    source.truncate(),
                                    slot,
                                    listener.to_glam().truncate(),
                                    &mut reflections_2d,
                                );
                            }
                        }
                    }
                    AudioGeometryDimension::ThreeD => {
                        #[cfg(feature = "dimension-3d")]
                        {
                            if let Some(emitter) = emitter {
                                graph_3d.emitter_taps(
                                    position,
                                    emitter,
                                    slot,
                                    listener.to_glam(),
                                    diffraction,
                                    &mut taps,
                                );
                            }
                            if settings.enabled {
                                scene_3d.collect(position, source, slot, listener.to_glam(), &mut reflections_3d);
                            }
                        }
                    }
                }
            }
            #[cfg(feature = "dimension-2d")]
            taps.extend(scene_2d.taps(reflections_2d));
            #[cfg(feature = "dimension-3d")]
            taps.extend(scene_3d.taps(reflections_3d));
            if !taps.is_empty() {
                desired.insert(voice, taps.into_boxed_slice());
            }
        }
        self.publish_voice_taps(desired, issues);
    }
}
