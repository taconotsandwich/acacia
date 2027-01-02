use acacia_app::{App, Time};
use acacia_audio_clock::ports::ScheduleHost as _;
use acacia_audio_core::engine::Validate;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::WorldTransform3D;
use acacia_ecs::{Active, Phase, Query, Res, ResMut};

use acacia_audio_device::{Audio, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::AudioListener3D;
use acacia_audio_spatial::{
    AudioGeometryDimension, spatial::listeners::AudioListener, spatial::listeners::ListenerZoneFilter,
    spatial::listeners::MAX_LISTENERS,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Owner {
    dimension: u8,
    entity: Entity,
}

#[derive(Clone, Copy)]
struct Candidate {
    owner: Owner,
    listener: AudioListener,
    zone_filter: ListenerZoneFilter,
}

#[derive(Default)]
struct Slot {
    published_owner: Option<Owner>,
    observed: Option<(Owner, glam::Vec3)>,
}

#[derive(Default)]
pub(super) struct ListenerSync {
    slots: [Slot; MAX_LISTENERS],
    generation: Option<u64>,
    cursor: usize,
}

impl acacia_ecs::Resource for ListenerSync {}

pub(super) fn install(app: &mut App) {
    app.add_resource(ListenerSync::default());
    app.add_system(Phase::LateUpdate, sync);
}

fn collect(slots: &mut [Option<Candidate>; MAX_LISTENERS], index: u8, candidate: Candidate) {
    let Some(slot) = slots.get_mut(usize::from(index)) else {
        return;
    };
    if candidate.listener.validate().is_err() {
        return;
    }
    if slot.is_none_or(|current| candidate.owner < current.owner) {
        *slot = Some(candidate);
    }
}

fn sync(
    #[cfg(feature = "dimension-3d")] listeners_3d: Query<
        '_,
        (Entity, &'static AudioListener3D, &'static WorldTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] listeners_2d: Query<
        '_,
        (Entity, &'static AudioListener2D, &'static WorldTransform2D),
        Active,
    >,
    mut cache: ResMut<'_, ListenerSync>,
    time: Option<Res<'_, Time>>,
    audio: Option<Res<'_, Audio>>,
) {
    let Some(audio) = audio else { return };
    let state = AudioState::of(&audio);
    let mut candidates = [None; MAX_LISTENERS];
    #[cfg(feature = "dimension-3d")]
    for (entity, listener, transform) in listeners_3d.iter() {
        collect(
            &mut candidates,
            listener.index(),
            Candidate {
                owner: Owner { dimension: 0, entity },
                listener: AudioListener::default()
                    .with_position(transform.position())
                    .with_forward((transform.rotation().to_glam() * glam::Vec3::Z).to_script())
                    .with_up((transform.rotation().to_glam() * glam::Vec3::Y).to_script())
                    .with_velocity(Vector3::ZERO)
                    .with_volume(listener.volume())
                    .with_weight(listener.weight())
                    .with_enabled(true),
                zone_filter: ListenerZoneFilter::default()
                    .with_dimension(AudioGeometryDimension::ThreeD)
                    .with_layers(listener.zone_layers()),
            },
        );
    }
    #[cfg(feature = "dimension-2d")]
    for (entity, listener, transform) in listeners_2d.iter() {
        collect(
            &mut candidates,
            listener.index(),
            Candidate {
                owner: Owner { dimension: 1, entity },
                listener: AudioListener::default()
                    .with_position(transform.position().to_glam().extend(0.0).to_script())
                    .with_forward(-Vector3::UNIT_Z)
                    .with_up(Vector3::UNIT_Y)
                    .with_velocity(Vector3::ZERO)
                    .with_volume(listener.volume())
                    .with_weight(listener.weight())
                    .with_enabled(true),
                zone_filter: ListenerZoneFilter::default()
                    .with_dimension(AudioGeometryDimension::TwoD)
                    .with_layers(listener.zone_layers()),
            },
        );
    }
    cache.update(state, candidates, time.map_or(0.0, |time| time.delta_time()));
}

impl ListenerSync {
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    pub(super) fn owner(&self, index: usize) -> Option<Entity> {
        self.slots.get(index)?.published_owner.map(|owner| owner.entity)
    }

    fn update(&mut self, state: &AudioState, mut candidates: [Option<Candidate>; MAX_LISTENERS], dt: f32) {
        let generation = state.schedule_generation();
        if self.generation != Some(generation) {
            *self = Self {
                generation: Some(generation),
                ..Default::default()
            };
        }
        // Observe every pose before publishing: a full queue must not turn
        // elapsed movement into an artificial velocity spike on a later frame.
        for (slot, candidate) in self.slots.iter_mut().zip(&mut candidates) {
            if let Some(candidate) = candidate {
                let previous = slot
                    .observed
                    .filter(|(owner, _)| *owner == candidate.owner)
                    .map(|(_, position)| position);
                let position = candidate.listener.position;
                candidate.listener.velocity = acacia_audio_device::state::velocity_from_delta(
                    previous,
                    position.to_glam(),
                    if dt.is_finite() { dt } else { 0.0 },
                )
                .to_script();
                slot.observed = Some((candidate.owner, position.to_glam()));
            } else {
                slot.observed = None;
            }
        }
        for offset in 0..MAX_LISTENERS {
            let index = (self.cursor + offset) % MAX_LISTENERS;
            self.slots[index].publish(state, index, candidates[index]);
        }
        self.cursor = (self.cursor + 1) % MAX_LISTENERS;
    }
}

impl Slot {
    fn publish(&mut self, state: &AudioState, index: usize, candidate: Option<Candidate>) {
        let current = state.listener(index).expect("bounded listener index");
        let Some(candidate) = candidate else {
            if self.published_owner.is_some() && (current.is_none() || state.set_listener(index, None).is_ok()) {
                self.published_owner = None;
            }
            return;
        };
        if self.published_owner != Some(candidate.owner) && current.is_some() {
            // Clear old DSP history before another entity takes this index.
            // The accepted listener set remembers successful clears if the
            // following add has to wait for command-queue space.
            if state.set_listener(index, None).is_err() {
                return;
            }
            self.published_owner = None;
        }
        if self.published_owner != Some(candidate.owner) || current != Some(candidate.listener) {
            if state.set_listener(index, Some(candidate.listener)).is_err() {
                return;
            }
            self.published_owner = Some(candidate.owner);
        }
        let current_filter = state.get_listener_zone_filter(index).expect("bounded listener index");
        if current_filter != candidate.zone_filter {
            let _ = state.set_listener_zone_filter(index, candidate.zone_filter);
        }
    }
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../tests/plugin/listeners.rs"]
mod tests;
