use acacia_validation::EvidenceDigest;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationValueKind {
    Bool,
    I64,
    U64,
    F32Bits,
    F64Bits,
    Text,
    EvidenceDigest,
}

impl ObservationValueKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::F32Bits => "f32-bits",
            Self::F64Bits => "f64-bits",
            Self::Text => "text",
            Self::EvidenceDigest => "evidence-digest",
        }
    }

    pub(super) const fn is_numeric(self) -> bool {
        matches!(self, Self::I64 | Self::U64 | Self::F32Bits | Self::F64Bits)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    F32Bits(u32),
    F64Bits(u64),
    Text(String),
    EvidenceDigest(EvidenceDigest),
}

impl ObservationValue {
    #[must_use]
    pub const fn from_f32(value: f32) -> Self {
        Self::F32Bits(value.to_bits())
    }

    #[must_use]
    pub const fn from_f64(value: f64) -> Self {
        Self::F64Bits(value.to_bits())
    }

    #[must_use]
    pub const fn kind(&self) -> ObservationValueKind {
        match self {
            Self::Bool(_) => ObservationValueKind::Bool,
            Self::I64(_) => ObservationValueKind::I64,
            Self::U64(_) => ObservationValueKind::U64,
            Self::F32Bits(_) => ObservationValueKind::F32Bits,
            Self::F64Bits(_) => ObservationValueKind::F64Bits,
            Self::Text(_) => ObservationValueKind::Text,
            Self::EvidenceDigest(_) => ObservationValueKind::EvidenceDigest,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationUnit {
    Unitless,
    Count,
    Bytes,
    Frames,
    Seconds,
    Pixels,
    Degrees,
    Radians,
    WorldUnits,
    WorldUnitsPerSecond,
    WorldUnitsPerSecondSquared,
}

impl ObservationUnit {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unitless => "unitless",
            Self::Count => "count",
            Self::Bytes => "bytes",
            Self::Frames => "frames",
            Self::Seconds => "seconds",
            Self::Pixels => "pixels",
            Self::Degrees => "degrees",
            Self::Radians => "radians",
            Self::WorldUnits => "world-units",
            Self::WorldUnitsPerSecond => "world-units-per-second",
            Self::WorldUnitsPerSecondSquared => "world-units-per-second-squared",
        }
    }

    pub(super) const fn accepts(self, kind: ObservationValueKind) -> bool {
        kind.is_numeric() || matches!(self, Self::Unitless)
    }
}
