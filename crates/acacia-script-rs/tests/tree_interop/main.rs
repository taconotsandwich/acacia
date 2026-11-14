//! `#[serializable]` against the C#-written fixtures under `testdata/serialization/`: the
//! derived codecs of mirrors of the managed test types write the same bytes, read them back,
//! and fail Strict reads with the same paths, and the derive's own rules (keys, former
//! names, versions, hooks, `#[via_serde]`) behave as the managed generator's.

#![forbid(unsafe_code)]

mod bridged;
mod callbacks;
mod collections;
mod golden;
mod leaves;
mod naming;
mod persistence;
mod references;
mod support;
mod types;
mod versions;
