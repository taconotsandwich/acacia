use acacia_dylib::{DylibError, DynamicLibrary};
use objc2::runtime::AnyClass;
use std::{
    fmt,
    path::Path,
    sync::{Arc, OnceLock},
};

/// Failure when loading the system PHASE framework.
#[derive(Debug, Clone)]
pub enum PhaseLoadError {
    FrameworkUnavailable(Arc<DylibError>),
}

impl From<DylibError> for PhaseLoadError {
    fn from(error: DylibError) -> Self {
        Self::FrameworkUnavailable(Arc::new(error))
    }
}

impl fmt::Display for PhaseLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameworkUnavailable(error) => write!(f, "PHASE framework unavailable: {error}"),
        }
    }
}

impl std::error::Error for PhaseLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::FrameworkUnavailable(error) => Some(error.as_ref()),
        }
    }
}

static FRAMEWORK: OnceLock<Result<DynamicLibrary, PhaseLoadError>> = OnceLock::new();

pub fn load() -> Result<(), PhaseLoadError> {
    // Keep the framework loaded for process lifetime: Objective-C classes and
    // callbacks may outlive an individual stream. Runtime loading also leaves
    // older supported OS versions able to use CoreAudio without loading PHASE.
    FRAMEWORK
        .get_or_init(|| {
            let path = Path::new("/System/Library/Frameworks/PHASE.framework/PHASE");
            // SAFETY: the system PHASE framework only registers Objective-C
            // classes when loaded; it runs no initializers that need setup here.
            unsafe { DynamicLibrary::load(path) }.map_err(|source| {
                PhaseLoadError::from(DylibError::LoadFailed {
                    path: path.to_path_buf(),
                    source,
                })
            })
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

pub fn available() -> bool {
    objc2::rc::autoreleasepool(|_| load().is_ok() && AnyClass::get(c"PHASEPullStreamNodeDefinition").is_some())
}
