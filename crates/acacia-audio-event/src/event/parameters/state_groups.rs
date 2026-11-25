use acacia_audio_device::mixer::control::snapshots::AudioMixerInternal as _;
use acacia_audio_event_model::schema::state_group::AudioStateGroupInternal as _;
use std::sync::Arc;

use acacia_loader::{Handle, HandleState};
use serde::{Deserialize, Serialize};

use crate::event::runtime::AudioEvents;
use acacia_audio_clock::Fade;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioMixer;
use acacia_audio_event_model::parameter_value::invalid;
use acacia_audio_event_model::schema::AudioStateGroup;
use acacia_audio_mixer::event::snapshot::SnapshotData;

/// One registered group as the inspector sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStateGroupInspection {
    pub name: String,
    /// The state the game last asked for.
    pub state: String,
    /// The state the mix follows. It trails `state` while the next snapshot loads.
    pub applied_state: Option<String>,
    /// Name of the snapshot the group holds in the mix.
    pub snapshot: Option<String>,
    /// Why the group cannot reach `state`. Clears once it does.
    pub error: Option<String>,
}

struct HeldSnapshot {
    reference: String,
    data: Arc<SnapshotData>,
}

struct StateGroupRow {
    group: AudioStateGroup,
    /// The group's identity among a snapshot's owners in the mixer.
    claim: AudioEventId,
    requested: String,
    applied: Option<String>,
    held: Option<HeldSnapshot>,
    loading: Option<(String, Handle<SnapshotData>)>,
    error: Option<String>,
    retiring: bool,
}

impl StateGroupRow {
    fn update(
        &mut self,
        sample: u64,
        mixer: &mut AudioMixer,
        resolve: &mut impl FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
    ) -> Result<(), AudioError> {
        let wanted = self
            .group
            .states
            .iter()
            .find(|state| state.name == self.requested)
            .and_then(|state| state.snapshot.as_deref());
        let held = self.held.as_ref();
        let held_reference = held.map(|held| held.reference.as_str());
        if self.applied.as_deref() == Some(self.requested.as_str()) && held_reference == wanted {
            self.loading = None;
            self.error = None;
            return Ok(());
        }
        let next = match wanted {
            None => None,
            Some(reference) if held_reference == Some(reference) => {
                held.map(|held| Arc::clone(&held.data))
            }
            Some(reference) => match poll(&mut self.loading, reference, resolve)? {
                Some(data) => Some(data),
                // The current state holds the mix until the next one can take over.
                None => return Ok(()),
            },
        };
        if held.map(|held| &held.data) != next.as_ref() {
            // Acquire first: a refused snapshot leaves the current state in place.
            // The same fade from the same sample on both sides sums to a straight
            // crossfade in the mixer's blend.
            let fade = self.fade_to_requested();
            if let Some(data) = &next {
                mixer.acquire_snapshot_event(
                    self.claim,
                    Arc::clone(data),
                    ScheduledTime::DspSample(sample),
                    1.0,
                    fade,
                )?;
            }
            if let Some(held) = held {
                mixer.release_snapshot_event(self.claim, &held.data.name, sample, fade)?;
            }
        }
        self.held = wanted.zip(next).map(|(reference, data)| HeldSnapshot {
            reference: reference.to_owned(),
            data,
        });
        self.applied = Some(self.requested.clone());
        self.loading = None;
        self.error = None;
        Ok(())
    }

    /// Entering the first state is not a transition: the mix starts in it.
    fn fade_to_requested(&self) -> Fade {
        let Some(from) = &self.applied else {
            return Fade::NONE;
        };
        self.group
            .transitions
            .iter()
            .find(|transition| transition.from == *from && transition.to == self.requested)
            .map_or(self.group.default_transition, |transition| transition.fade)
    }

    fn retire(&mut self, sample: u64, mixer: &mut AudioMixer) -> Result<u64, AudioError> {
        let Some(held) = self.held.take() else {
            return Ok(sample);
        };
        mixer.release_snapshot_event(
            self.claim,
            &held.data.name,
            sample,
            self.group.default_transition,
        )
    }

    fn inspection(&self) -> AudioStateGroupInspection {
        AudioStateGroupInspection {
            name: self.group.name.clone(),
            state: self.requested.clone(),
            applied_state: self.applied.clone(),
            snapshot: self.held.as_ref().map(|held| held.data.name.clone()),
            error: self.error.clone(),
        }
    }
}

fn poll(
    loading: &mut Option<(String, Handle<SnapshotData>)>,
    reference: &str,
    resolve: &mut impl FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
) -> Result<Option<Arc<SnapshotData>>, AudioError> {
    let handle = match loading {
        Some((current, handle)) if current == reference => handle,
        _ => {
            let handle = resolve(reference)?;
            &loading.insert((reference.to_owned(), handle)).1
        }
    };
    if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
        return Err(AudioError::InvalidEvent(handle.error().map_or_else(
            || format!("snapshot asset '{reference}' is missing"),
            |error| error.to_string(),
        )));
    }
    Ok(handle.get())
}

/// Registration order, so the order claims reach the mixer never depends on a hash.
#[derive(Default)]
pub(in crate::event) struct StateGroupTable {
    rows: Vec<StateGroupRow>,
}

impl StateGroupTable {
    fn row(&self, name: &str) -> Option<&StateGroupRow> {
        self.rows
            .iter()
            .find(|row| !row.retiring && row.group.name == name)
    }

    fn row_mut(&mut self, name: &str) -> Option<&mut StateGroupRow> {
        self.rows
            .iter_mut()
            .find(|row| !row.retiring && row.group.name == name)
    }

    pub(in crate::event) fn update(
        &mut self,
        sample: u64,
        mixer: &mut AudioMixer,
        mut resolve: impl FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
    ) {
        self.rows.retain_mut(|row| {
            if row.retiring {
                // A release can only fail for a claim the mixer no longer has.
                let _ = row.retire(sample, mixer);
                return false;
            }
            if let Err(error) = row.update(sample, mixer, &mut resolve) {
                row.error = Some(error.to_string());
            }
            true
        });
    }
}

impl AudioEvents {
    /// Register a group in its default state. The next game sync tick enters
    /// that state without a fade. Registering a known name replaces its
    /// definition and keeps its state when the new definition still has it.
    pub fn register_audio_state_group(&mut self, group: AudioStateGroup) -> Result<(), AudioError> {
        group.validate()?;
        if let Some(row) = self.syncs.state_groups.row_mut(&group.name) {
            if !group.has_state(&row.requested) {
                row.requested.clone_from(&group.default_state);
            }
            row.group = group;
            return Ok(());
        }
        let claim = self.concurrency.lock().event_id()?;
        self.syncs.state_groups.rows.push(StateGroupRow {
            requested: group.default_state.clone(),
            group,
            claim,
            applied: None,
            held: None,
            loading: None,
            error: None,
            retiring: false,
        });
        Ok(())
    }

    /// Forget a group. The next game sync tick fades its snapshot out over the
    /// group's default transition.
    pub fn unregister_audio_state_group(&mut self, name: &str) -> Result<(), AudioError> {
        self.syncs
            .state_groups
            .row_mut(name)
            .ok_or_else(|| invalid("unknown audio state group"))?
            .retiring = true;
        Ok(())
    }

    /// Ask for a state. The next game sync tick moves the mix there, once the
    /// state's snapshot has loaded. Only the last request of a frame counts.
    pub fn set_audio_state(&mut self, group: &str, state: &str) -> Result<(), AudioError> {
        let row = self
            .syncs
            .state_groups
            .row_mut(group)
            .ok_or_else(|| invalid("unknown audio state group"))?;
        if !row.group.has_state(state) {
            return Err(invalid("unknown audio state"));
        }
        if row.requested != state {
            row.requested = state.to_owned();
            row.error = None;
        }
        Ok(())
    }

    /// The state the game last asked for.
    pub fn audio_state(&self, group: &str) -> Option<&str> {
        let row = self.syncs.state_groups.row(group)?;
        Some(&row.requested)
    }

    /// Why a group cannot reach its requested state.
    pub fn audio_state_error(&self, group: &str) -> Option<&str> {
        self.syncs.state_groups.row(group)?.error.as_deref()
    }

    pub fn audio_state_group_inspection(&self) -> Vec<AudioStateGroupInspection> {
        self.syncs
            .state_groups
            .rows
            .iter()
            .filter(|row| !row.retiring)
            .map(StateGroupRow::inspection)
            .collect()
    }
}
