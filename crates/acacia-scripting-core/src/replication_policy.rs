#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplicationPolicy {
    pub replicated: bool,
    pub predict: bool,
}

impl ReplicationPolicy {
    pub const NONE: Self = Self {
        replicated: false,
        predict: false,
    };

    pub const fn replicated(predict: bool) -> Self {
        Self {
            replicated: true,
            predict,
        }
    }

    pub const fn wire_bits(self) -> u8 {
        (self.replicated as u8) | ((self.predict as u8) << 1)
    }

    #[cfg(feature = "managed-data")]
    pub(crate) fn from_wire_bits(bits: u8) -> std::io::Result<Self> {
        if bits & !0b11 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                alloc::format!("replication policy contains reserved bits: {bits:#04x}"),
            ));
        }
        let policy = Self {
            replicated: bits & 1 != 0,
            predict: bits & 2 != 0,
        };
        if policy.predict && !policy.replicated {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "prediction requires replication",
            ));
        }
        Ok(policy)
    }
}
