//! Scene rooms and portals resolved from co-located `Zone2D` / `Zone3D`
//! components into per-dimension voice routes, reverb sends, reflections, and
//! room tones.

use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};

use acacia_app::App;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::Quantization;
use acacia_audio_core::{AudioError, AudioEventId, AudioVoiceId};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{Audio, AudioMixer, AudioSourceDomain, AudioSourceKey, AudioState};
use acacia_audio_event_model::AudioEvent;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_spatial::spatial::rooms::descriptors::{
    register_audio_portal_descriptor, register_audio_room_descriptor, register_audio_surface_descriptor,
    register_multi_position_emitter_descriptor,
};
use acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter;
use acacia_audio_spatial::spatial::rooms::reflections::ReflectiveRoom;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph2D, Space2D};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph3D, Space3D};
use acacia_audio_spatial::{
    AudioGeometryDimension, AudioPortal, AudioRoom, AudioSurface, AudioZoneBindings, MultiPositionEmitter,
    compile_audio_reverb_zones,
};
use acacia_core::{AssetId, AssetState, Entity};
#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::WorldTransform3D;
use acacia_ecs::{Active, Phase, Resource, World};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeComponentRegistry;
use acacia_zone::engine::prepare_zones;
#[cfg(feature = "dimension-2d")]
use acacia_zone::{Zone2D, ZoneGeometry2D, ZoneShape2D};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{Zone3D, ZoneGeometry3D, ZoneShape3D};
use glam::{Quat, Vec3};

use super::surfaces::SurfaceMaterials;
use crate::{AudioEvents, EventState};

const TONE_FADE_OUT: AudioFade = AudioFade {
    seconds: 0.25,
    ..AudioFade::IMMEDIATE
};

#[derive(Default)]
struct ReverbSendRevision {
    next_revision: u64,
    pending_payload: Option<acacia_audio_spatial::RecordedAudioReverbZones>,
}

impl Resource for ReverbSendRevision {}

pub(in crate::plugin) fn install_rooms(app: &mut App) {
    app.world.register_component::<AudioRoom>("AudioRoom");
    app.world.register_component::<AudioPortal>("AudioPortal");
    app.world.register_component::<AudioSurface>("AudioSurface");
    app.world
        .register_component::<MultiPositionEmitter>("MultiPositionEmitter");
    let mut registry = app.world.resource_mut::<NodeComponentRegistry>();
    register_audio_room_descriptor(&mut registry);
    register_audio_portal_descriptor(&mut registry);
    register_audio_surface_descriptor(&mut registry);
    register_multi_position_emitter_descriptor(&mut registry);
    app.add_resource(RoomTones::default());
    app.add_resource(SurfaceMaterials::default());
    app.add_resource(ReverbSendRevision::default());
    app.add_exclusive_system_to_set(Phase::PreRender, "PrepareZones", prepare_zones);
    app.schedule
        .configure_set_order(Phase::PreRender, "PropagateTransforms", "PrepareZones");
    app.add_exclusive_system_to_set(Phase::PreRender, "UpdateAudioRooms", update_rooms);
    app.schedule
        .configure_set_order(Phase::PreRender, "PrepareZones", "UpdateAudioRooms");
    app.add_system(Phase::LateUpdate, super::surfaces::release_unnamed_materials);
}

#[cfg(feature = "dimension-2d")]
fn place_zone_2d(
    kind: &str,
    name: &str,
    zone: &Zone2D,
    tx: Option<&WorldTransform2D>,
    issues: &mut Vec<String>,
) -> Option<(ZoneGeometry2D, i32)> {
    if matches!(zone.shape(), ZoneShape2D::Global) {
        issues.push(format!("{kind} '{name}': Global Zone2D cannot define a boundary"));
        return None;
    }
    let Some(tx) = tx else {
        issues.push(format!(
            "{kind} '{name}': finite Zone2D requires an active WorldTransform2D"
        ));
        return None;
    };
    match ZoneGeometry2D::prepare(
        zone.shape(),
        tx.position().to_glam(),
        tx.rotation(),
        tx.scale().to_glam(),
    ) {
        Ok(geometry) => Some((geometry, zone.priority())),
        Err(error) => {
            issues.push(format!("{kind} '{name}': invalid Zone2D geometry: {error}"));
            None
        }
    }
}

#[cfg(feature = "dimension-3d")]
fn place_zone_3d(
    kind: &str,
    name: &str,
    zone: &Zone3D,
    tx: Option<&WorldTransform3D>,
    issues: &mut Vec<String>,
) -> Option<(ZoneGeometry3D, i32)> {
    if matches!(zone.shape(), ZoneShape3D::Global) {
        issues.push(format!("{kind} '{name}': Global Zone3D cannot define a boundary"));
        return None;
    }
    let Some(tx) = tx else {
        issues.push(format!(
            "{kind} '{name}': finite Zone3D requires an active WorldTransform3D"
        ));
        return None;
    };
    match ZoneGeometry3D::prepare(
        zone.shape(),
        tx.position().to_glam(),
        tx.rotation().to_glam(),
        tx.scale().to_glam(),
    ) {
        Ok(geometry) => Some((geometry, zone.priority())),
        Err(error) => {
            issues.push(format!("{kind} '{name}': invalid Zone3D geometry: {error}"));
            None
        }
    }
}

fn update_rooms(world: &mut World) {
    if world.get_resource::<Audio>().is_none() {
        return;
    }
    let mut audio = world.remove_resource::<Audio>().expect("checked");
    let mut tones = world.remove_resource::<RoomTones>();
    let mut events = world.remove_resource::<AudioEvents>();
    let mut materials = world.remove_resource::<SurfaceMaterials>();
    let mut send_revision = world.remove_resource::<ReverbSendRevision>();

    run_room_update(
        world,
        AudioState::of_mut(&mut audio),
        tones.as_mut(),
        events.as_mut(),
        materials.as_mut(),
        send_revision.as_mut(),
    );

    if let Some(send_revision) = send_revision {
        world.insert_resource(send_revision);
    }
    if let Some(materials) = materials {
        world.insert_resource(materials);
    }
    if let Some(events) = events {
        world.insert_resource(events);
    }
    if let Some(tones) = tones {
        world.insert_resource(tones);
    }
    world.insert_resource(audio);
}

#[allow(clippy::too_many_arguments)]
fn run_room_update(
    world: &World,
    audio: &mut AudioState,
    tones: Option<&mut RoomTones>,
    events: Option<&mut AudioEvents>,
    materials: Option<&mut SurfaceMaterials>,
    send_revision: Option<&mut ReverbSendRevision>,
) {
    let mut issues = Vec::new();
    #[cfg(feature = "dimension-2d")]
    let mut names_2d: HashSet<String> = HashSet::new();
    #[cfg(not(feature = "dimension-2d"))]
    let names_2d: HashSet<String> = HashSet::new();
    #[cfg(feature = "dimension-3d")]
    let mut names_3d: HashSet<String> = HashSet::new();
    #[cfg(not(feature = "dimension-3d"))]
    let names_3d: HashSet<String> = HashSet::new();
    #[cfg(feature = "dimension-2d")]
    let mut placed_rooms_2d: Vec<(Entity, AudioRoom, i32, ZoneGeometry2D)> = Vec::new();
    #[cfg(feature = "dimension-3d")]
    let mut placed_rooms_3d: Vec<(Entity, AudioRoom, i32, ZoneGeometry3D)> = Vec::new();

    world.query_each::<(Entity, &AudioRoom), Active, ()>(|(entity, room)| {
        #[cfg(feature = "dimension-2d")]
        let q_zone_2d = world.query_one::<&Zone2D, Active, ()>(entity);
        #[cfg(feature = "dimension-2d")]
        let zone_2d = q_zone_2d.as_ref().map(|r| r.get());
        #[cfg(not(feature = "dimension-2d"))]
        let zone_2d: Option<()> = None;

        #[cfg(feature = "dimension-3d")]
        let q_zone_3d = world.query_one::<&Zone3D, Active, ()>(entity);
        #[cfg(feature = "dimension-3d")]
        let zone_3d = q_zone_3d.as_ref().map(|r| r.get());
        #[cfg(not(feature = "dimension-3d"))]
        let zone_3d: Option<()> = None;

        match (zone_2d, zone_3d) {
            (Some(_), Some(_)) => {
                issues.push(format!(
                    "room '{}': entity has both enabled Zone2D and Zone3D; choose one dimension",
                    room.name
                ));
            }
            (None, None) => {
                issues.push(format!(
                    "room '{}': requires an enabled Zone2D or Zone3D component on the same entity",
                    room.name
                ));
            }
            (Some(_zone_2d), None) => {
                #[cfg(feature = "dimension-2d")]
                {
                    let q_tx = world.query_one::<&WorldTransform2D, Active, ()>(entity);
                    let tx = q_tx.as_ref().map(|r| r.get());
                    if let Some((geom, priority)) = place_zone_2d("room", &room.name, _zone_2d, tx, &mut issues) {
                        if room.validate().is_ok() {
                            names_2d.insert(room.name.clone());
                        }
                        placed_rooms_2d.push((entity, room.clone(), priority, geom));
                    }
                }
            }
            (None, Some(_zone_3d)) => {
                #[cfg(feature = "dimension-3d")]
                {
                    let q_tx = world.query_one::<&WorldTransform3D, Active, ()>(entity);
                    let tx = q_tx.as_ref().map(|r| r.get());
                    if let Some((geom, priority)) = place_zone_3d("room", &room.name, _zone_3d, tx, &mut issues) {
                        if room.validate().is_ok() {
                            names_3d.insert(room.name.clone());
                        }
                        placed_rooms_3d.push((entity, room.clone(), priority, geom));
                    }
                }
            }
        }
    });

    let mut room_entities: HashMap<Entity, &AudioRoom> = HashMap::new();
    #[cfg(feature = "dimension-2d")]
    for (entity, room, _, _) in &placed_rooms_2d {
        if room.validate().is_ok() {
            room_entities.insert(*entity, room);
        }
    }
    #[cfg(feature = "dimension-3d")]
    for (entity, room, _, _) in &placed_rooms_3d {
        if room.validate().is_ok() {
            room_entities.insert(*entity, room);
        }
    }

    #[cfg(feature = "dimension-2d")]
    let mut placed_portals_2d: Vec<(AudioPortal, ZoneGeometry2D)> = Vec::new();
    #[cfg(feature = "dimension-3d")]
    let mut placed_portals_3d: Vec<(AudioPortal, ZoneGeometry3D)> = Vec::new();

    world.query_each::<(Entity, &AudioPortal), Active, ()>(|(entity, portal)| {
        #[cfg(feature = "dimension-2d")]
        let q_zone_2d = world.query_one::<&Zone2D, Active, ()>(entity);
        #[cfg(feature = "dimension-2d")]
        let zone_2d = q_zone_2d.as_ref().map(|r| r.get());
        #[cfg(not(feature = "dimension-2d"))]
        let zone_2d: Option<()> = None;

        #[cfg(feature = "dimension-3d")]
        let q_zone_3d = world.query_one::<&Zone3D, Active, ()>(entity);
        #[cfg(feature = "dimension-3d")]
        let zone_3d = q_zone_3d.as_ref().map(|r| r.get());
        #[cfg(not(feature = "dimension-3d"))]
        let zone_3d: Option<()> = None;

        match (zone_2d, zone_3d) {
            (Some(_), Some(_)) => {
                issues.push(format!(
                    "portal '{}': entity has both enabled Zone2D and Zone3D; choose one dimension",
                    portal.name
                ));
            }
            (None, None) => {
                issues.push(format!(
                    "portal '{}': requires an enabled Zone2D or Zone3D component on the same entity",
                    portal.name
                ));
            }
            (Some(_zone_2d), None) => {
                #[cfg(feature = "dimension-2d")]
                {
                    if !matches!(_zone_2d.shape(), ZoneShape2D::Rect { .. } | ZoneShape2D::Circle { .. }) {
                        issues.push(format!(
                            "portal '{}': requires a Rect or Circle Zone2D boundary",
                            portal.name
                        ));
                        return;
                    }
                    let wrong_dim = [portal.front_room.as_deref(), portal.back_room.as_deref()]
                        .into_iter()
                        .flatten()
                        .any(|name| names_3d.contains(name) && !names_2d.contains(name));
                    if wrong_dim {
                        issues.push(format!(
                            "portal '{}': connects rooms across mismatched dimensions",
                            portal.name
                        ));
                        return;
                    }
                    let q_tx = world.query_one::<&WorldTransform2D, Active, ()>(entity);
                    let tx = q_tx.as_ref().map(|r| r.get());
                    if let Some((geom, _)) = place_zone_2d("portal", &portal.name, _zone_2d, tx, &mut issues) {
                        placed_portals_2d.push((portal.clone(), geom));
                    }
                }
            }
            (None, Some(_zone_3d)) => {
                #[cfg(feature = "dimension-3d")]
                {
                    if !matches!(_zone_3d.shape(), ZoneShape3D::Box { .. } | ZoneShape3D::Sphere { .. }) {
                        issues.push(format!(
                            "portal '{}': requires a Box or Sphere Zone3D boundary",
                            portal.name
                        ));
                        return;
                    }
                    let wrong_dim = [portal.front_room.as_deref(), portal.back_room.as_deref()]
                        .into_iter()
                        .flatten()
                        .any(|name| names_2d.contains(name) && !names_3d.contains(name));
                    if wrong_dim {
                        issues.push(format!(
                            "portal '{}': connects rooms across mismatched dimensions",
                            portal.name
                        ));
                        return;
                    }
                    let q_tx = world.query_one::<&WorldTransform3D, Active, ()>(entity);
                    let tx = q_tx.as_ref().map(|r| r.get());
                    if let Some((geom, _)) = place_zone_3d("portal", &portal.name, _zone_3d, tx, &mut issues) {
                        placed_portals_3d.push((portal.clone(), geom));
                    }
                }
            }
        }
    });

    let _ = (&names_2d, &names_3d);
    let assets_guard = world.get_resource::<AssetServer>();
    let assets = assets_guard.as_deref();

    #[cfg(feature = "dimension-2d")]
    let (mut graph_2d, mut reflective_2d) = {
        let room_refs: Vec<_> = placed_rooms_2d.iter().map(|(_, r, p, g)| (r, *p, g)).collect();
        let portal_refs: Vec<_> = placed_portals_2d.iter().map(|(p, g)| (p, g)).collect();
        let graph = RoomGraph2D::new(&room_refs, &portal_refs);
        issues.extend(graph.issues().iter().cloned());
        let reflective: Vec<_> = placed_rooms_2d
            .iter()
            .map(|(_, _, _, g)| ReflectiveRoom::<Space2D> {
                geometry: g.clone(),
                absorption: 0.0,
            })
            .collect();
        (graph, reflective)
    };

    #[cfg(feature = "dimension-3d")]
    let (mut graph_3d, mut reflective_3d) = {
        let room_refs: Vec<_> = placed_rooms_3d.iter().map(|(_, r, p, g)| (r, *p, g)).collect();
        let portal_refs: Vec<_> = placed_portals_3d.iter().map(|(p, g)| (p, g)).collect();
        let graph = RoomGraph3D::new(&room_refs, &portal_refs);
        issues.extend(graph.issues().iter().cloned());
        let reflective: Vec<_> = placed_rooms_3d
            .iter()
            .map(|(_, _, _, g)| ReflectiveRoom::<Space3D> {
                geometry: g.clone(),
                absorption: 0.0,
            })
            .collect();
        (graph, reflective)
    };

    if let Some(materials) = materials {
        let banks = audio.banks();
        #[cfg(feature = "dimension-2d")]
        {
            let room_refs: Vec<_> = placed_rooms_2d.iter().map(|(_, r, p, g)| (r, *p, g)).collect();
            graph_2d.resolve_walls(&room_refs, |reference| materials.transmission(reference, banks, assets));
            for ((_, room, _, _), reflective) in placed_rooms_2d.iter().zip(&mut reflective_2d) {
                if let Some(reference) = &room.wall_material {
                    reflective.absorption = materials.absorption(reference, banks, assets).unwrap_or(0.0);
                }
            }
        }
        #[cfg(feature = "dimension-3d")]
        {
            let room_refs: Vec<_> = placed_rooms_3d.iter().map(|(_, r, p, g)| (r, *p, g)).collect();
            graph_3d.resolve_walls(&room_refs, |reference| materials.transmission(reference, banks, assets));
            for ((_, room, _, _), reflective) in placed_rooms_3d.iter().zip(&mut reflective_3d) {
                if let Some(reference) = &room.wall_material {
                    reflective.absorption = materials.absorption(reference, banks, assets).unwrap_or(0.0);
                }
            }
        }
        issues.extend(materials.issues());
    }

    let voice_emitters = collect_voice_emitters(world, audio, &mut issues);
    audio.set_voice_emitters(voice_emitters);
    audio.update_room_paths(
        #[cfg(feature = "dimension-2d")]
        &graph_2d,
        #[cfg(feature = "dimension-3d")]
        &graph_3d,
    );
    audio.update_room_reflections(
        #[cfg(feature = "dimension-2d")]
        &graph_2d,
        #[cfg(feature = "dimension-2d")]
        &reflective_2d,
        #[cfg(feature = "dimension-3d")]
        &graph_3d,
        #[cfg(feature = "dimension-3d")]
        &reflective_3d,
        &mut issues,
    );

    if let Some(bindings) = world.get_resource::<AudioZoneBindings>() {
        let mixer_guard = world.get_resource::<AudioMixer>();
        let mixer = mixer_guard.as_deref();
        #[cfg(feature = "dimension-2d")]
        let snap_2d = acacia_zone::engine::snapshot_2d(world);
        #[cfg(feature = "dimension-3d")]
        let snap_3d = acacia_zone::engine::snapshot_3d(world);
        match compile_audio_reverb_zones(
            audio.reverb_sends(),
            &bindings,
            #[cfg(feature = "dimension-2d")]
            Some(&snap_2d),
            #[cfg(feature = "dimension-3d")]
            Some(&snap_3d),
            &room_entities,
            |bus_name| mixer.and_then(|m| m.find_bus(bus_name)),
        ) {
            Ok(prepared) => {
                if let Some(state) = send_revision {
                    let next_payload = prepared.recorded();
                    let matches_pending = audio.pending_reverb_revision().is_some()
                        && state.pending_payload.as_ref() == Some(next_payload);
                    let publish_result = if matches_pending {
                        audio.retry_pending_reverb_sends()
                    } else if next_payload != audio.reverb_sends().recorded()
                        || audio.pending_reverb_revision().is_some()
                    {
                        state.next_revision += 1;
                        state.pending_payload = Some(next_payload.clone());
                        audio.publish_reverb_sends(prepared, state.next_revision)
                    } else {
                        Ok(())
                    };
                    if let Err(error) = publish_result {
                        issues.push(format!("reverb sends: {error}"));
                    } else if audio.pending_reverb_revision().is_none() {
                        state.pending_payload = None;
                    }
                } else if let Err(error) = audio.publish_reverb_sends(prepared, 1) {
                    issues.push(format!("reverb sends: {error}"));
                }
            }
            Err(error) => issues.push(format!("reverb sends: {error}")),
        }
    }

    if let (Some(tones), Some(events)) = (tones, events) {
        let mut desired: HashMap<&str, (Vec3, AudioGeometryDimension, f32)> = HashMap::new();
        let listeners = audio.listeners();
        for (slot, listener) in listeners.iter().filter(|(_, listener)| listener.enabled) {
            let position = listener.position;
            let dimension = listeners.zone_filter(slot).dimension;
            let room: Option<&AudioRoom> = match dimension {
                AudioGeometryDimension::TwoD => {
                    #[cfg(feature = "dimension-2d")]
                    {
                        graph_2d
                            .room_index_at(position.to_glam().truncate())
                            .map(|idx| &placed_rooms_2d[idx].1)
                    }
                    #[cfg(not(feature = "dimension-2d"))]
                    {
                        None
                    }
                }
                AudioGeometryDimension::ThreeD => {
                    #[cfg(feature = "dimension-3d")]
                    {
                        graph_3d
                            .room_index_at(position.to_glam())
                            .map(|idx| &placed_rooms_3d[idx].1)
                    }
                    #[cfg(not(feature = "dimension-3d"))]
                    {
                        None
                    }
                }
            };
            if let Some(room) = room
                && let Some(tone) = room.room_tone.as_deref()
            {
                desired
                    .entry(tone)
                    .or_insert((position.to_glam(), dimension, room.room_tone_volume));
            }
        }
        tones.update(&desired, audio, events, assets, &mut issues);
    }

    audio.set_room_issues(issues);
}

fn emitter_pose(world: &World, entity: Entity) -> (Vec3, Quat) {
    #[cfg(feature = "dimension-3d")]
    if let Some(tx) = world.query_one::<&WorldTransform3D, Active, ()>(entity) {
        let tx = tx.get();
        return (tx.position().to_glam(), tx.rotation().to_glam());
    }
    #[cfg(feature = "dimension-2d")]
    if let Some(tx) = world.query_one::<&WorldTransform2D, Active, ()>(entity) {
        let tx = tx.get();
        return (
            tx.position().to_glam().extend(0.0),
            Quat::from_rotation_z(tx.rotation()),
        );
    }
    (Vec3::ZERO, Quat::IDENTITY)
}

/// Each active emitter in world space, for every voice its entity plays.
fn collect_voice_emitters(
    world: &World,
    audio: &AudioState,
    issues: &mut Vec<String>,
) -> HashMap<AudioVoiceId, VoiceEmitter> {
    let mut voices = HashMap::new();
    world.query_each::<(Entity, &MultiPositionEmitter), Active, ()>(|(entity, emitter)| {
        let (translation, rotation) = emitter_pose(world, entity);
        let placed = match VoiceEmitter::placed(emitter, translation, rotation) {
            Ok(placed) => placed,
            Err(error) => {
                issues.push(format!("multi-position emitter: {error}"));
                return;
            }
        };
        for domain in [AudioSourceDomain::Source3D, AudioSourceDomain::Source2D] {
            let key = AudioSourceKey { entity, domain };
            for voice in audio.tracked_audio_sources.get(&key).unwrap_or_default() {
                voices.insert(*voice, placed.clone());
            }
        }
    });
    voices
}

/// The tones playing, by asset reference, so walking between rooms that share
/// one does not restart it.
#[derive(Default)]
pub(super) struct RoomTones {
    playing: HashMap<String, RoomTone>,
}

impl Resource for RoomTones {}

struct RoomTone {
    definition: Handle<AudioEvent>,
    event: Option<AudioEventId>,
}

impl RoomTones {
    fn update(
        &mut self,
        desired: &HashMap<&str, (Vec3, AudioGeometryDimension, f32)>,
        audio: &AudioState,
        events: &mut AudioEvents,
        assets: Option<&AssetServer>,
        issues: &mut Vec<String>,
    ) {
        for (&reference, &(position, dimension, volume)) in desired {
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
            if let Err(error) = tone.drive(events, position, dimension, volume) {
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
        dimension: AudioGeometryDimension,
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
                let Some(definition) = acacia_audio_event_model::engine::loaded_event(&self.definition) else {
                    return match self.definition.state() {
                        AssetState::Failed | AssetState::Missing => {
                            Err(AudioError::InvalidEvent("the event could not be loaded".to_string()))
                        }
                        _ => Ok(()),
                    };
                };
                let id = events.create(definition)?;
                self.event = Some(id);
                id
            }
        };
        events.set_volume(id, volume)?;
        if let Some(placement) = tone_placement(position, dimension) {
            events.set_placement(id, placement)?;
        }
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

fn tone_placement(position: Vec3, dimension: AudioGeometryDimension) -> Option<AudioPlacement> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = position;
    match dimension {
        #[cfg(feature = "dimension-3d")]
        AudioGeometryDimension::ThreeD => Some(AudioPlacement::At3D(position.to_script())),
        #[cfg(feature = "dimension-2d")]
        AudioGeometryDimension::TwoD => Some(AudioPlacement::At2D(position.truncate().to_script())),
        #[cfg(not(all(feature = "dimension-2d", feature = "dimension-3d")))]
        _ => None,
    }
}

fn resolve_tone(
    audio: &AudioState,
    assets: Option<&AssetServer>,
    reference: &str,
) -> Result<Handle<AudioEvent>, AudioError> {
    if let Some(resolved) = audio.banks().resolve(reference) {
        return resolved;
    }
    let assets =
        assets.ok_or_else(|| AudioError::InvalidEvent("no asset server resolves this reference".to_string()))?;
    if let Ok(id) = reference.parse::<AssetId>() {
        return Ok(assets.load(id));
    }
    assets
        .load_key(reference)
        .map_err(|error| AudioError::InvalidEvent(error.to_string()))
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../../tests/plugin/rooms.rs"]
mod tests;
