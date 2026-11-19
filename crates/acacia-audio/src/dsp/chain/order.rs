use super::MAX_EFFECTS;
use crate::AudioError;

/// Processing positions contain stable storage slots. Moving an entry never
/// relocates its processor, parameters, meters or automation.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct EffectOrder {
    slots: [usize; MAX_EFFECTS],
    len: usize,
}

impl EffectOrder {
    pub(crate) fn from_count(count: usize) -> Self {
        Self {
            slots: std::array::from_fn(|slot| slot),
            len: count.min(MAX_EFFECTS),
        }
    }

    pub(crate) fn slots(&self) -> &[usize] {
        &self.slots[..self.len]
    }

    pub(crate) fn position(&self, slot: usize) -> Option<usize> {
        self.slots().iter().position(|&entry| entry == slot)
    }

    /// Replacement keeps its position; a newly occupied slot is appended.
    pub(crate) fn install(&mut self, slot: usize, occupied: bool) {
        match (self.position(slot), occupied) {
            (None, true) => {
                self.slots[self.len] = slot;
                self.len += 1;
            }
            (Some(position), false) => {
                self.slots[position..self.len].rotate_left(1);
                self.len -= 1;
            }
            _ => {}
        }
    }

    pub(crate) fn move_to(&mut self, slot: usize, position: usize) -> Result<(), AudioError> {
        let current = self.position(slot).ok_or(AudioError::InvalidParameter {
            name: "effect",
            reason: "no effect in slot",
        })?;
        if position >= self.len {
            return Err(AudioError::InvalidParameter {
                name: "position",
                reason: "effect position must be less than the chain's effect count",
            });
        }
        if current < position {
            self.slots[current..=position].rotate_left(1);
        } else {
            self.slots[position..=current].rotate_right(1);
        }
        Ok(())
    }
}
