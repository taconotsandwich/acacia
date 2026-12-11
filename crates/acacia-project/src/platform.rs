//! Shared minimum operating-system versions for Acacia targets, bundles and
//! native build steps.

/// Minimum macOS version required by Acacia app bundles and native build steps.
pub const MACOS_MIN_OS_VERSION: &str = "13.0";

/// Minimum iOS version required by generated Xcode projects, runtime builds
/// and native build steps. The window scene sizes its window from
/// `UIWindowSceneGeometry.coordinateSpace`, which iOS 26 added.
pub const IOS_MIN_OS_VERSION: &str = "26.0";

/// Minimum Android API level required by generated Gradle projects, NDK
/// toolchains and native build steps.
pub const ANDROID_MIN_OS_VERSION: &str = "26";

/// Default minimum OS version for targets that define one.
pub const fn default_min_os_version(target: &str) -> Option<&'static str> {
    match target.as_bytes() {
        b"macos" => Some(MACOS_MIN_OS_VERSION),
        b"ios" | b"ios-sim" => Some(IOS_MIN_OS_VERSION),
        b"android" => Some(ANDROID_MIN_OS_VERSION),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/platform.rs"]
mod tests;
