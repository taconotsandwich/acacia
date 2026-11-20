use super::{AudioBankId, AudioBanks, invalid};
use acacia_audio_core::AudioError;

/// Retains a bank and its entries until dropped. Release may reclaim assets
/// and takes the bank's control-thread lock; do not drop a lease in a DSP callback.
#[must_use = "dropping the lease releases the bank's residency"]
pub struct AudioBankLease {
    pub(super) banks: AudioBanks,
    pub(super) id: AudioBankId,
    pub(super) _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl AudioBankLease {
    pub fn bank(&self) -> AudioBankId {
        self.id
    }
}

impl AudioBanks {
    /// Protect the complete bank from trim and entry removal. Explicit unload
    /// becomes pending until all leases have dropped. Each retain is independent.
    pub fn retain(&self, id: AudioBankId) -> Result<AudioBankLease, AudioError> {
        let mut registry = self.lock();
        let bank = registry
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?;
        if bank.unloading {
            return Err(invalid("bank unload is pending"));
        }
        bank.residency_leases = bank
            .residency_leases
            .checked_add(1)
            .ok_or_else(|| invalid("bank residency lease capacity exhausted"))?;
        Ok(AudioBankLease {
            banks: self.clone(),
            id,
            _storage: None,
        })
    }
}

impl Drop for AudioBankLease {
    fn drop(&mut self) {
        let mut registry = self.banks.lock();
        let bank = registry
            .banks
            .get_mut(&self.id)
            .expect("a lease retains its bank");
        bank.residency_leases -= 1;
        if bank.residency_leases == 0 && bank.unloading {
            registry.remove_bank(self.id);
            registry.memory.samples();
        }
    }
}
