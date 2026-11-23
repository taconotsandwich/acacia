use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, table::Table, vector::DspVec};
use acacia_audio_mixer::{
    event::concurrency::ConcurrencyOptions, event::concurrency::ConcurrencySettings,
};
test_access! {

pub(in crate::event) struct GroupSettings {
    pub id: u64,
    pub value: ConcurrencySettings,
    pub _name: MemoryReservation,
}
}

pub struct AdmissionUndo {
    pub(super) id: ConcurrencyPlayback,
    order: u64,
    pub(super) victims: DspVec<(ConcurrencyPlayback, Member)>,
    history: DspVec<((u64, u64), Option<u64>)>,
    members_storage: Option<Table<ConcurrencyPlayback, Member>>,
    history_storage: Option<Table<(u64, u64), u64>>,
    stops_storage: Option<Table<ConcurrencyPlayback, Fade>>,
    ducking_storage: Option<DspVec<super::super::ducking::DuckCandidate>>,
}

impl MemberSource {
    pub(crate) fn voice(
        options: &ConcurrencyOptions,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        let bytes = options.groups.len() * size_of::<String>()
            + options.groups.iter().map(String::len).sum::<usize>();
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Self::Voice {
            options: options.clone(),
            _storage: storage,
        })
    }
}

impl Concurrency {
    pub fn admit(
        &mut self,
        id: ConcurrencyPlayback,
        mut member: Member,
        victims: &Victims,
        now: u64,
        rate: u32,
    ) -> Result<AdmissionUndo, AudioError> {
        let mut previous_members = DspVec::default();
        let growth = previous_members.prepare_growth(victims.len(), &self.memory)?;
        previous_members.commit_growth(growth);
        let mut previous_history = DspVec::default();
        let growth = previous_history.prepare_growth(member.groups().len(), &self.memory)?;
        previous_history.commit_growth(growth);
        let members_growth = self
            .members
            .prepare_growth(usize::from(!self.members.contains_key(&id)), &self.memory)?;
        let history_growth = self
            .history
            .prepare_growth(member.groups().len(), &self.memory)?;
        let stops_growth = self
            .forced_stops
            .prepare_growth(victims.len(), &self.memory)?;
        let ducking_growth = self
            .ducking_scratch
            .prepare_growth(self.members.len() + 1, &self.memory)?;
        let mut undo = AdmissionUndo {
            id,
            order: self.next_order,
            victims: previous_members,
            history: previous_history,
            members_storage: self.members.install_growth(members_growth),
            history_storage: self.history.install_growth(history_growth),
            stops_storage: self.forced_stops.install_growth(stops_growth),
            ducking_storage: self.ducking_scratch.install_growth(ducking_growth),
        };
        for id in victims.keys() {
            if let Some(member) = self.members.remove(id) {
                undo.victims.push_reserved((*id, member));
            }
        }
        self.history.retain(|_, deadline| now < *deadline);
        for name in member.groups() {
            let group = &self.settings[name];
            let settings = group.value;
            if settings.retrigger_seconds > 0.0 {
                let key = (
                    group.id,
                    if settings.limit_to_owner {
                        member.owner
                    } else {
                        0
                    },
                );
                let previous = self.history.replace_or_insert_reserved(
                    key,
                    now.saturating_add(retrigger_frames(settings, rate)),
                );
                undo.history.push_reserved((key, previous));
            }
        }
        member.order = self.next_order;
        self.next_order += 1;
        self.members.insert_reserved(id, member);
        Ok(undo)
    }

    pub fn rollback(&mut self, undo: AdmissionUndo) {
        self.members.remove(&undo.id);
        for (id, member) in undo.victims {
            self.members.insert_reserved(id, member);
        }
        self.next_order = undo.order;
        for (key, previous) in undo.history {
            if let Some(previous) = previous {
                self.history.replace_or_insert_reserved(key, previous);
            } else {
                self.history.remove(&key);
            }
        }
        if let Some(previous) = undo.members_storage {
            self.members.rollback_growth(previous);
        }
        if let Some(previous) = undo.history_storage {
            self.history.rollback_growth(previous);
        }
        if let Some(previous) = undo.stops_storage {
            self.forced_stops.rollback_growth(previous);
        }
        self.ducking_scratch.clear();
        if let Some(previous) = undo.ducking_storage {
            self.ducking_scratch.rollback_growth(previous);
        }
    }
}
