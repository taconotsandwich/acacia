pub mod manifest;
pub mod nativeaot;

pub use manifest::CSharpManifest;
pub use nativeaot::{NativeAotBuilder, NativeAotError};
