use super::concurrency::{Concurrency, ConcurrencyPlayback};
use acacia_audio_mixer::event::ducking::DuckGains;

pub(crate) struct DuckCandidate {
    id: ConcurrencyPlayback,
    owner: u64,
    order: u64,
    distance: f32,
    priority: u8,
}

impl Concurrency {
    pub fn ducking_gains(&mut self) -> impl Iterator<Item = (ConcurrencyPlayback, DuckGains)> + '_ {
        for member in self.members.values_mut() {
            member.ducking = [None; 8];
        }
        for (name, group) in self.settings.iter() {
            let settings = &group.value;
            self.ducking_scratch.clear();
            for (id, member) in self.members.iter() {
                if member.groups().contains(name) {
                    self.ducking_scratch.push_reserved(DuckCandidate {
                        id: *id,
                        owner: if settings.limit_to_owner {
                            member.owner
                        } else {
                            0
                        },
                        order: member.order,
                        distance: member.distance,
                        priority: member.priority,
                    });
                }
            }
            self.ducking_scratch.sort_unstable_by(|a, b| {
                let rank = match settings.ducking.mode {
                    acacia_audio_mixer::event::ducking::DuckingMode::Age => {
                        std::cmp::Ordering::Equal
                    }
                    acacia_audio_mixer::event::ducking::DuckingMode::Distance => {
                        a.distance.total_cmp(&b.distance)
                    }
                    acacia_audio_mixer::event::ducking::DuckingMode::Priority => {
                        b.priority.cmp(&a.priority)
                    }
                };
                a.owner
                    .cmp(&b.owner)
                    .then(rank)
                    .then_with(|| b.order.cmp(&a.order))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let mut owner = None;
            let mut rank = 0;
            for candidate in &self.ducking_scratch {
                if owner != Some(candidate.owner) {
                    owner = Some(candidate.owner);
                    rank = 0;
                }
                let gains = &mut self.members[&candidate.id].ducking;
                *gains
                    .iter_mut()
                    .find(|gain| gain.is_none())
                    .expect("validated group count") = Some((
                    group.id,
                    settings.ducking.volume_scale.powi(rank),
                    settings.ducking,
                ));
                rank += 1;
            }
        }
        self.ducking_scratch.clear();
        self.members
            .iter()
            .map(|(id, member)| (*id, member.ducking))
    }
}
