//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod processor;
pub use processor::NativeDspFactoryInternal;
pub use processor::spatializer::NativeSpatializerFactoryInternal;
