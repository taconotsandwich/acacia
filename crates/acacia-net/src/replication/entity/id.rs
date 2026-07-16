use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use super::error::NetworkEntityError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct NetworkEntityId(NonZeroU64);

impl NetworkEntityId {
    pub const fn new(raw: u64) -> Option<Self> {
        match NonZeroU64::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl TryFrom<u64> for NetworkEntityId {
    type Error = NetworkEntityError;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(NetworkEntityError::MalformedIdentity(value))
    }
}

impl From<NetworkEntityId> for u64 {
    fn from(value: NetworkEntityId) -> Self {
        value.get()
    }
}

#[derive(Debug)]
pub struct NetworkEntityAllocator {
    pub(super) next: u64,
}

impl NetworkEntityAllocator {
    pub const fn new() -> Self {
        Self { next: 1 }
    }

    pub fn allocate(&mut self) -> Result<NetworkEntityId, NetworkEntityError> {
        let id =
            NetworkEntityId::new(self.next).ok_or(NetworkEntityError::IdentitySpaceExhausted)?;
        self.next = self.next.checked_add(1).unwrap_or(0);
        Ok(id)
    }

    pub const fn next_raw(&self) -> Option<u64> {
        if self.next == 0 {
            None
        } else {
            Some(self.next)
        }
    }

    pub(super) fn can_allocate(&self, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        self.next != 0 && count as u64 <= u64::MAX - self.next + 1
    }
}

impl Default for NetworkEntityAllocator {
    fn default() -> Self {
        Self::new()
    }
}
