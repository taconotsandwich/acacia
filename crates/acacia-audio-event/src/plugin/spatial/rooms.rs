//! Scene rooms and portals, read each update into a graph and applied as voice
//! routes, reverb zones, and room tones.

use acacia_audio_clock::Fade;
use acacia_audio_device::state::reflect::AudioStateBoundary2Internal as _;
use acacia_audio_device::state::spatial::rooms::AudioStateInternal as _;
use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{AssetId, Entity};
#[cfg(feature = "dimension-2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Active, Phase, Query, Res, ResMut};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_node::NodeComponentRegistry;
use glam::{Quat, Vec3};

use super::surfaces::SurfaceMaterials;
use crate::{AudioEvents, EventState};
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_device::{AudioSourceDomain, AudioSourceKey};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_spatial::spatial::rooms::descriptors::{
    register_audio_portal_descriptor, register_audio_room_descriptor,
    register_audio_surface_descriptor, register_multi_position_emitter_descriptor,
};
use acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter;
use acacia_audio_spatial::spatial::rooms::{ReflectiveRoom, RoomGraph, world_bounds};
use acacia_audio_spatial::{
    reverb_zone::ReverbZone, reverb_zone::ReverbZoneBounds, schema::AudioPortal, schema::AudioRoom,
    schema::AudioSurface, schema::MultiPositionEmitter,
};

const TONE_FADE_OUT: Fade = Fade {
    seconds: 0.25,
    ..Fade::NONE
};

/// A room's bounds and its entity's optional pose. A dimension the build leaves
/// out reads as no pose, and an entity with no transform is in world space.
trait Pose {
    fn pose(self) -> Option<(Vec3, Quat)>;
}

impl Pose for () {
    fn pose(self) -> Option<(Vec3, Quat)> {
        None
    }
}

#[cfg(feature = "dimension-3d")]
type Pose3D = Option<&'static GlobalTransform3D>;
#[cfg(not(feature = "dimension-3d"))]
type Pose3D = ();

#[cfg(feature = "dimension-3d")]
impl Pose for Option<&GlobalTransform3D> {
    fn pose(self) -> Option<(Vec3, Quat)> {
        self.map(|transform| (transform.position, transform.rotation))
    }
}

#[cfg(feature = "dimension-2d")]
type Pose2D = Option<&'static GlobalTransform2D>;
#[cfg(not(feature = "dimension-2d"))]
type Pose2D = ();

#[cfg(feature = "dimension-2d")]
impl Pose for Option<&GlobalTransform2D> {
    fn pose(self) -> Option<(Vec3, Quat)> {
        self.map(|transform| {
            (
                transform.position.extend(0.0),
                Quat::from_rotation_z(transform.rotation),
            )
        })
    }
}

fn placed(bounds: ReverbZoneBounds, pose_3d: impl Pose, pose_2d: impl Pose) -> ReverbZoneBounds {
    match pose_3d.pose().or_else(|| pose_2d.pose()) {
        Some((translation, rotation)) => world_bounds(bounds, translation, rotation),
        None => bounds,
    }
}

pub(in crate::plugin) fn install_rooms(app: &mut App) {
    app.world.register_component::<AudioRoom>("AudioRoom");
    app.world.register_component::<AudioPortal>("AudioPortal");
    app.world.register_component::<AudioSurface>("AudioSurface");
    app.world
        .register_component::<MultiPositionEmitter>("MultiPositionEmitter");
    let registry = app.world.resource_mut::<NodeComponentRegistry>();
    register_audio_room_descriptor(registry);
    register_audio_portal_descriptor(registry);
    register_audio_surface_descriptor(registry);
    register_multi_position_emitter_descriptor(registry);
    app.add_resource(RoomTones::default());
    app.add_resource(SurfaceMaterials::default());
    app.add_system(Phase::LateUpdate, update_rooms);
    app.add_system(
        Phase::LateUpdate,
        super::surfaces::release_unnamed_materials,
    );
}

#[allow(clippy::too_many_arguments)]
fn update_rooms(
    rooms: Query<'_, (Entity, &'static AudioRoom, Pose3D, Pose2D), Active>,
    portals: Query<'_, (&'static AudioPortal, Pose3D, Pose2D), Active>,
    emitters: EmitterQuery<'_>,
    audio: Option<ResMut<'_, AudioState>>,
    mixer: Option<Res<'_, AudioMixer>>,
    events: Option<ResMut<'_, AudioEvents>>,
    assets: Option<Res<'_, AssetServer>>,
    tones: Option<ResMut<'_, RoomTones>>,
    materials: Option<ResMut<'_, SurfaceMaterials>>,
) {
    let Some(mut audio) = audio else { return };
    let mut entities = Vec::new();
    let mut placed_rooms = Vec::new();
    for (entity, room, pose_3d, pose_2d) in rooms.iter() {
        entities.push(entity);
        placed_rooms.push((room, placed(room.bounds, pose_3d, pose_2d)));
    }
    let placed_portals: Vec<_> = portals
        .iter()
        .map(|(portal, pose_3d, pose_2d)| (portal, placed(portal.bounds, pose_3d, pose_2d)))
        .collect();
    let mut graph = RoomGraph::new(&placed_rooms, &placed_portals);
    let mut issues = graph.issues().to_vec();
    let mut reflective: Vec<_> = placed_rooms
        .iter()
        .map(|(_, bounds)| ReflectiveRoom {
            bounds: *bounds,
            absorption: 0.0,
        })
        .collect();
    if let Some(mut materials) = materials {
        let banks = audio.banks();
        graph.resolve_walls(&placed_rooms, |reference| {
            materials.transmission(reference, banks, assets.as_deref())
        });
        for ((room, _), reflective) in placed_rooms.iter().zip(&mut reflective) {
            if let Some(reference) = &room.wall_material {
                reflective.absorption = materials
                    .absorption(reference, banks, assets.as_deref())
                    .unwrap_or(0.0);
            }
        }
        issues.extend(materials.issues());
    }

    let voice_emitters = voice_emitters(&emitters, &audio, &mut issues);
    audio.set_voice_emitters(voice_emitters);
    audio.update_room_paths(&graph);
    audio.update_room_reflections(&graph, &reflective, &mut issues);
    let zones = room_zones(&entities, &placed_rooms, mixer.as_deref(), &mut issues);
    audio.sync_room_zones(&zones, &mut issues);
    if let (Some(mut tones), Some(mut events)) = (tones, events) {
        let desired = desired_tones(&graph, &placed_rooms, &audio);
        tones.update(
            &desired,
            &audio,
            &mut events,
            assets.as_deref(),
            &mut issues,
        );
    }
    audio.set_room_issues(issues);
}

type EmitterQuery<'w> = Query<'w, (Entity, &'static MultiPositionEmitter, Pose3D, Pose2D), Active>;

/// Each active emitter in world space, for every voice its entity plays. An
/// entity with no transform is in world space. An invalid emitter is reported,
/// and its voices play from where they are.
fn voice_emitters(
    emitters: &EmitterQuery<'_>,
    audio: &AudioState,
    issues: &mut Vec<String>,
) -> HashMap<VoiceId, VoiceEmitter> {
    let mut voices = HashMap::new();
    for (entity, emitter, pose_3d, pose_2d) in emitters.iter() {
        let (translation, rotation) = pose_3d
            .pose()
            .or_else(|| pose_2d.pose())
            .unwrap_or((Vec3::ZERO, Quat::IDENTITY));
        let placed = match VoiceEmitter::placed(emitter, translation, rotation) {
            Ok(placed) => placed,
            Err(error) => {
                issues.push(format!("multi-position emitter: {error}"));
                continue;
            }
        };
        for domain in [AudioSourceDomain::Source3D, AudioSourceDomain::Source2D] {
            let key = AudioSourceKey { entity, domain };
            for voice in audio.tracked_audio_sources.get(&key).unwrap_or_default() {
                voices.insert(*voice, placed.clone());
            }
        }
    }
    voices
}

/// One zone per valid room with a reverb bus. A zone covers only the room, so
/// the listener inside it sends every voice to that bus.
fn room_zones(
    entities: &[Entity],
    rooms: &[(&AudioRoom, ReverbZoneBounds)],
    mixer: Option<&AudioMixer>,
    issues: &mut Vec<String>,
) -> Vec<(Entity, ReverbZone)> {
    let mut zones = Vec::new();
    for (&entity, &(room, bounds)) in entities.iter().zip(rooms) {
        let Some(bus) = room
            .reverb_bus
            .as_deref()
            .filter(|_| room.validate().is_ok())
        else {
            continue;
        };
        match mixer.and_then(|mixer| mixer.find_bus(bus)) {
            Some(bus) => zones.push((
                entity,
                ReverbZone {
                    bus,
                    bounds,
                    level: room.reverb_level,
                    blend_distance: 0.0,
                    priority: room.priority,
                    ..Default::default()
                },
            )),
            None => issues.push(format!("room '{}': unknown reverb bus '{bus}'", room.name)),
        }
    }
    zones
}

/// The tone of each room holding an enabled listener, placed on that listener.
/// A tone two listeners want follows the lower slot.
fn desired_tones<'a>(
    graph: &RoomGraph,
    rooms: &[(&'a AudioRoom, ReverbZoneBounds)],
    audio: &AudioState,
) -> HashMap<&'a str, (Vec3, f32)> {
    let mut desired = HashMap::new();
    if graph.is_empty() {
        return desired;
    }
    let listeners = audio.listeners();
    for (_, listener) in listeners.iter().filter(|(_, listener)| listener.enabled) {
        let position = listener.state.position;
        let Some(index) = graph.room_index_at(position) else {
            continue;
        };
        let room = rooms[index].0;
        if let Some(tone) = room.room_tone.as_deref() {
            desired
                .entry(tone)
                .or_insert((position, room.room_tone_volume));
        }
    }
    desired
}

/// The tones playing, by asset reference, so walking between rooms that share
/// one does not restart it.
#[derive(Default)]
pub(super) struct RoomTones {
    playing: HashMap<String, RoomTone>,
}

impl acacia_ecs::Resource for RoomTones {}

struct RoomTone {
    definition: Handle<AudioEventDefinition>,
    event: Option<AudioEventId>,
}

impl RoomTones {
    fn update(
        &mut self,
        desired: &HashMap<&str, (Vec3, f32)>,
        audio: &AudioState,
        events: &mut AudioEvents,
        assets: Option<&AssetServer>,
        issues: &mut Vec<String>,
    ) {
        for (&reference, &(position, volume)) in desired {
            if !self.playing.contains_key(reference) {
                match resolve_tone(audio, assets, reference) {
                    Ok(definition) => {
                        self.playing.insert(
                            reference.to_owned(),
                            RoomTone {
                                definition,
                                event: None,
                            },
                        );
                    }
                    Err(error) => {
                        issues.push(format!("room tone '{reference}': {error}"));
                        continue;
                    }
                }
            }
            let tone = self.playing.get_mut(reference).expect("tone just inserted");
            if let Err(error) = tone.drive(events, position, volume) {
                issues.push(format!("room tone '{reference}': {error}"));
            }
        }
        self.playing.retain(|reference, tone| {
            let wanted = desired.contains_key(reference.as_str());
            if !wanted {
                tone.retire(events);
            }
            wanted
        });
    }
}

impl RoomTone {
    /// Keep the event on the listener, starting it once the definition loads
    /// and again whenever it ends on its own.
    fn drive(
        &mut self,
        events: &mut AudioEvents,
        position: Vec3,
        volume: f32,
    ) -> Result<(), AudioError> {
        if let Some(id) = self.event
            && events.state(id) == EventState::Stopped
        {
            events.release(id).ok();
            self.event = None;
        }
        let id = match self.event {
            Some(id) => id,
            None => {
                let Some(definition) = self.definition.get() else {
                    return match self.definition.state() {
                        HandleState::Failed | HandleState::Missing => Err(
                            AudioError::InvalidEvent("the event could not be loaded".to_string()),
                        ),
                        _ => Ok(()),
                    };
                };
                let id = events.create(definition)?;
                self.event = Some(id);
                id
            }
        };
        events.set_volume(id, volume)?;
        events.set_placement(id, tone_placement(position))?;
        if events.state(id) == EventState::Created {
            events.start(id, Quantization::Immediate)?;
        }
        Ok(())
    }

    fn retire(&mut self, events: &mut AudioEvents) {
        if let Some(id) = self.event.take() {
            events.stop(id, TONE_FADE_OUT).ok();
            events.release(id).ok();
        }
    }
}

fn tone_placement(position: Vec3) -> Placement {
    #[cfg(feature = "dimension-3d")]
    {
        Placement::At3D(position)
    }
    #[cfg(not(feature = "dimension-3d"))]
    {
        Placement::At2D(position.truncate())
    }
}

fn resolve_tone(
    audio: &AudioState,
    assets: Option<&AssetServer>,
    reference: &str,
) -> Result<Handle<AudioEventDefinition>, AudioError> {
    if let Some(resolved) = audio.banks().resolve(reference) {
        return resolved;
    }
    let assets = assets.ok_or_else(|| {
        AudioError::InvalidEvent("no asset server resolves this reference".to_string())
    })?;
    if let Ok(id) = reference.parse::<AssetId>() {
        return Ok(assets.load(id));
    }
    assets
        .load_key(reference)
        .map_err(|error| AudioError::InvalidEvent(error.to_string()))
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../tests/plugin/rooms.rs"]
mod tests;
