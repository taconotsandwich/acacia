#![no_std]

extern crate alloc;
#[cfg(any(feature = "capture", test))]
extern crate std;

mod identity;
pub use identity::EngineBuildIdentity;

#[cfg(feature = "capture")]
pub mod capture;

pub const ENGINE_IDENTITY_FILE: &str = "engine-build.json";
pub const ENGINE_IDENTITY_ENV: &str = "ACACIA_ENGINE_IDENTITY";
pub const ENGINE_VERSION: &str = env!("ACACIA_ENGINE_VERSION");
pub const ENGINE_DESCRIPTION: &str = env!("ACACIA_ENGINE_DESCRIPTION");

/// Identity embedded when this engine artifact was compiled. Reading it never
/// consults the installation directory, the current project, or Git.
pub fn compiled() -> EngineBuildIdentity {
    EngineBuildIdentity::new(
        ENGINE_VERSION.into(),
        env!("ACACIA_ENGINE_COMMIT").into(),
        env!("ACACIA_ENGINE_DIRTY") == "true",
    )
    .expect("the engine build script validated the embedded identity")
}

#[cfg(test)]
mod tests;
