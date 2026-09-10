#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplicationPolicy {
    pub replicated: bool,
    pub predict: bool,
    pub interpolate: bool,
}

impl ReplicationPolicy {
    pub const NONE: Self = Self {
        replicated: false,
        predict: false,
        interpolate: false,
    };

    pub const fn replicated(predict: bool, interpolate: bool) -> Self {
        Self {
            replicated: true,
            predict,
            interpolate,
        }
    }

    pub const fn wire_bits(self) -> u8 {
        (self.replicated as u8) | ((self.predict as u8) << 1) | ((self.interpolate as u8) << 2)
    }

    #[cfg(feature = "managed-data")]
    pub fn from_wire_bits(bits: u8) -> std::io::Result<Self> {
        if bits & !0b111 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                alloc::format!("replication policy contains reserved bits: {bits:#04x}"),
            ));
        }
        let policy = Self {
            replicated: bits & 1 != 0,
            predict: bits & 2 != 0,
            interpolate: bits & 4 != 0,
        };
        if (policy.predict || policy.interpolate) && !policy.replicated {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "prediction and interpolation require replication",
            ));
        }
        Ok(policy)
    }
}
