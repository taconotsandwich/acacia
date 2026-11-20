use acacia_dylib::DynamicLibrary;
use objc2::runtime::AnyClass;
use std::{path::Path, sync::OnceLock};

static FRAMEWORK: OnceLock<Result<DynamicLibrary, String>> = OnceLock::new();

pub fn load() -> Result<(), String> {
    // Keep the framework loaded for process lifetime: Objective-C classes and
    // callbacks may outlive an individual stream. Runtime loading also leaves
    // older supported OS versions able to use CoreAudio without loading PHASE.
    FRAMEWORK
        .get_or_init(|| {
            let path = Path::new("/System/Library/Frameworks/PHASE.framework/PHASE");
            // SAFETY: the system PHASE framework only registers Objective-C
            // classes when loaded; it runs no initializers that need setup here.
            unsafe { DynamicLibrary::load(path) }
                .map_err(|error| format!("PHASE framework unavailable: {error}"))
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

pub fn available() -> bool {
    objc2::rc::autoreleasepool(|_| {
        load().is_ok() && AnyClass::get(c"PHASEPullStreamNodeDefinition").is_some()
    })
}
