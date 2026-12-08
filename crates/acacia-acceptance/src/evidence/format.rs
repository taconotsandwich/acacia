mod codec;
#[cfg(test)]
#[path = "../tests/evidence/format/codec_tests/mod.rs"]
mod codec_tests;
mod wire;

pub(super) use codec::{
    decode_base64 as decode_canonical_base64, decode_document as decode_canonical_document,
    encode_base64 as encode_canonical_base64, encode_document as encode_canonical_document,
};
pub(super) use wire::CanonicalWireDocument;
#[cfg(test)]
pub(crate) use wire::QualificationExpectedValueAuthority;
pub(crate) use wire::{
    AutomatedQualificationProjection, QualificationMutationSource, QualificationNegativeControl,
    QualificationObservationContract, QualificationRun, QualificationScenario,
};

pub const FINAL_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1";
