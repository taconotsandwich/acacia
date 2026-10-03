use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

use crate::test_artifacts::{
    capture_cargo_artifacts, publish_executable, CargoArtifactSelector, DYNAMIC_LIBRARY_KIND,
};
use crate::workspace_artifacts::{require_produced, ArtifactKind};

#[cfg(windows)]
pub(crate) const MANAGED_HTTP_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/acacia_http.dll";
#[cfg(target_os = "macos")]
pub(crate) const MANAGED_HTTP_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_http.dylib";
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) const MANAGED_HTTP_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_http.so";

#[cfg(windows)]
pub(crate) const MANAGED_NET_LIBRARY: &str = "target/acacia-dev/managed-native-ffi/acacia_net.dll";
#[cfg(target_os = "macos")]
pub(crate) const MANAGED_NET_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_net.dylib";
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) const MANAGED_NET_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_net.so";

#[cfg(windows)]
pub(crate) const MANAGED_RUNTIME_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/acacia_runtime.dll";
#[cfg(target_os = "macos")]
pub(crate) const MANAGED_RUNTIME_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_runtime.dylib";
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) const MANAGED_RUNTIME_LIBRARY: &str =
    "target/acacia-dev/managed-native-ffi/libacacia_runtime.so";

const RUNTIME_FEATURES: &str = "acacia-runtime/acacia-ui,acacia-runtime/acacia-rendering2d,\
    acacia-runtime/acacia-animation2d,acacia-runtime/acacia-rendering3d,acacia-runtime/acacia-physics3d,\
    acacia-runtime/acacia-terrain3d,acacia-runtime/acacia-collections,acacia-runtime/internal-navigation,\
    acacia-runtime/acacia-video";

struct ManagedNativeLibrary {
    package: &'static str,
    /// Cargo target name, which uses underscores even though the package uses dashes.
    target: &'static str,
    features: &'static str,
    destination: &'static str,
}

const MANAGED_NATIVE_LIBRARIES: [ManagedNativeLibrary; 3] = [
    ManagedNativeLibrary {
        package: "acacia-http-cdylib",
        target: "acacia_http",
        features: "acacia-http/ffi",
        destination: MANAGED_HTTP_LIBRARY,
    },
    ManagedNativeLibrary {
        package: "acacia-net-cdylib",
        target: "acacia_net",
        features: "acacia-net/ffi",
        destination: MANAGED_NET_LIBRARY,
    },
    ManagedNativeLibrary {
        package: "acacia-runtime-cdylib",
        target: "acacia_runtime",
        features: RUNTIME_FEATURES,
        destination: MANAGED_RUNTIME_LIBRARY,
    },
];

pub(crate) fn stage_managed_native_ffi(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err(format!(
            "managed-native-ffi accepts no arguments; received {args:?}"
        ));
    }
    let root = super::workspace_root()?;
    for library in &MANAGED_NATIVE_LIBRARIES {
        stage_library(&root, library)?;
    }
    Ok(())
}

fn stage_library(root: &Path, library: &ManagedNativeLibrary) -> Result<(), String> {
    let label = format!("{} cdylib", library.package);
    let selector = CargoArtifactSelector {
        label: &label,
        target_names: std::slice::from_ref(&library.target),
        target_kind: DYNAMIC_LIBRARY_KIND,
        test_profile: false,
    };
    let mut command = build_command(root, library);
    let built = capture_cargo_artifacts(&label, &selector, &mut command)?;
    let source = only_library(&label, &built)?;
    publish_executable(&label, &source, &root.join(library.destination))?;
    require_produced(root, library.destination, ArtifactKind::File)
}

// Cargo, not this harness, decides where it writes the cdylib; the json message
// stream reports the exact file and the publication below dictates where the
// managed tests read it. CARGO_BUILD_TARGET is cleared because the library is
// loaded into the managed test host and so must be host-native.
fn build_command(root: &Path, library: &ManagedNativeLibrary) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env_remove("CARGO_BUILD_TARGET")
        .args([
            "build",
            "-p",
            library.package,
            "--lib",
            "--features",
            library.features,
            "--message-format=json-render-diagnostics",
        ]);
    command
}

fn only_library(label: &str, built: &BTreeSet<PathBuf>) -> Result<PathBuf, String> {
    let mut libraries = built.iter();
    match (libraries.next(), libraries.next()) {
        (Some(source), None) => Ok(source.clone()),
        _ => Err(format!(
            "{label} build reported {built:?} instead of exactly one dynamic library"
        )),
    }
}
