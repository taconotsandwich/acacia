#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(any(feature = "capture", test))]
extern crate std;

mod identity;
pub use identity::{EngineBuildIdentity, EngineIdentityError};

#[cfg(feature = "capture")]
pub mod capture;

#[cfg(feature = "capture")]
pub mod toolchain;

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

/// Report the running binary's identity through the host's tracing subscriber.
/// Content from a different engine build is diagnosed without relabeling the binary.
pub fn report_runtime(content_identity: &EngineBuildIdentity) {
    let runtime_identity = compiled();
    tracing::info!("Acacia engine: {runtime_identity}");
    if content_identity != &runtime_identity {
        tracing::warn!("game content engine {content_identity} differs from runtime engine {runtime_identity}");
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
