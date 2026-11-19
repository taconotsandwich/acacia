/// Footprint of this decoded allocation only, excluding separately loaded
/// dependencies, GPU memory, allocator overhead, and temporary decode buffers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResidentFootprint {
    #[default]
    Unknown,
    Measured(u64),
    Declared(u64),
    SerializedEstimate(u64),
}

impl ResidentFootprint {
    pub fn bytes(self) -> u64 {
        match self {
            Self::Unknown => 0,
            Self::Measured(bytes) | Self::Declared(bytes) | Self::SerializedEstimate(bytes) => {
                bytes
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResidentMemory {
    pub measured_bytes: u64,
    pub declared_bytes: u64,
    pub estimated_bytes: u64,
    pub unknown_allocations: u64,
    pub allocations: u64,
}

impl ResidentMemory {
    pub fn bytes(self) -> u64 {
        self.measured_bytes
            .saturating_add(self.declared_bytes)
            .saturating_add(self.estimated_bytes)
    }
    #[cfg(feature = "std")]
    fn add(&mut self, footprint: ResidentFootprint) {
        self.allocations += 1;
        match footprint {
            ResidentFootprint::Unknown => self.unknown_allocations += 1,
            ResidentFootprint::Measured(bytes) => {
                self.measured_bytes = self.measured_bytes.saturating_add(bytes)
            }
            ResidentFootprint::Declared(bytes) => {
                self.declared_bytes = self.declared_bytes.saturating_add(bytes)
            }
            ResidentFootprint::SerializedEstimate(bytes) => {
                self.estimated_bytes = self.estimated_bytes.saturating_add(bytes)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResidentMemorySnapshot {
    pub referenced: ResidentMemory,
    pub unreferenced: ResidentMemory,
    pub pinned: ResidentMemory,
    /// Live allocations no longer installed in their registered payload slot.
    pub retained_revisions: ResidentMemory,
}

impl ResidentMemorySnapshot {
    pub fn total_bytes(self) -> u64 {
        self.referenced
            .bytes()
            .saturating_add(self.unreferenced.bytes())
            .saturating_add(self.pinned.bytes())
            .saturating_add(self.retained_revisions.bytes())
    }
    pub fn unknown_allocations(self) -> u64 {
        self.referenced.unknown_allocations
            + self.unreferenced.unknown_allocations
            + self.pinned.unknown_allocations
            + self.retained_revisions.unknown_allocations
    }
}

#[cfg(feature = "std")]
mod ledger;
#[cfg(feature = "std")]
pub(crate) use ledger::{ResidencyClass, ResidencyLedger};

#[cfg(all(test, feature = "std"))]
#[path = "tests/memory.rs"]
mod tests;
