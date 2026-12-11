//! Runs `[build.native.<id>]` project build steps and maps their outputs into
//! native-library bundle staging.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::bundle_staging::{host_platform_token, portable_bundle_path};
use crate::manifest::{BundleNativeLibrary, BundleSection, NativeBuildStep};

/// Minimum macOS deployment version passed to native build steps.
pub const MACOS_MIN_OS_VERSION: &str = "13.0";

/// Minimum iOS deployment version passed to native build steps.
pub const IOS_MIN_OS_VERSION: &str = "26.0";

/// Minimum Android API level passed to native build steps.
pub const ANDROID_MIN_OS_VERSION: &str = "26";

/// Resolved Android NDK compiler and archiver paths handed to Android native steps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidNativeToolchain {
    pub ndk_root: PathBuf,
    pub cc: PathBuf,
    pub cxx: PathBuf,
    pub ar: PathBuf,
}

/// Target and toolchain details exposed to a project's native build steps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeBuildContext {
    pub target: String,
    pub profile: String,
    pub target_triple: String,
    pub architecture: String,
    pub min_os_version: Option<String>,
    pub apple_sdk: Option<PathBuf>,
    pub android_toolchain: Option<AndroidNativeToolchain>,
}

impl NativeBuildContext {
    /// Context for running host `dev` native steps (Editor Play and host test images).
    pub fn host_dev() -> Result<Self, NativeBuildError> {
        let target = host_platform_token().to_string();
        let target_triple = crate::native_plugins::TARGET_TRIPLE.to_string();
        let architecture = target_triple
            .split('-')
            .next()
            .unwrap_or(std::env::consts::ARCH)
            .to_string();
        let min_os_version = default_min_os_version(&target).map(str::to_string);
        let apple_sdk = resolve_apple_sdk_path(&target)?;
        Ok(Self {
            target,
            profile: "dev".to_string(),
            target_triple,
            architecture,
            min_os_version,
            apple_sdk,
            android_toolchain: None,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NativeBuildError {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),

    #[error("native build step '{step}' failed for target '{target}' ({status}){detail}")]
    CommandFailed {
        step: String,
        target: String,
        status: std::process::ExitStatus,
        detail: String,
    },

    #[error("native build step '{step}' failed to spawn '{program}' for target '{target}': {source}")]
    SpawnFailed {
        step: String,
        target: String,
        program: String,
        source: std::io::Error,
    },

    #[error(
        "native build step '{step}' for target '{target}' did not produce expected output '{output}' in {}",
        out_dir.display()
    )]
    MissingOutput {
        step: String,
        target: String,
        output: String,
        out_dir: PathBuf,
    },

    #[error(
        "native build step '{step}' for target '{target}' output '{output}' resolves outside {}",
        out_dir.display()
    )]
    EscapingOutput {
        step: String,
        target: String,
        output: String,
        out_dir: PathBuf,
    },

    #[error("failed to resolve Apple SDK '{sdk}' for target '{target}': {detail}")]
    AppleSdkUnavailable {
        target: String,
        sdk: &'static str,
        detail: String,
    },
}

/// Default minimum OS version for targets that define one.
pub const fn default_min_os_version(target: &str) -> Option<&'static str> {
    match target.as_bytes() {
        b"macos" => Some(MACOS_MIN_OS_VERSION),
        b"ios" | b"ios-sim" => Some(IOS_MIN_OS_VERSION),
        b"android" => Some(ANDROID_MIN_OS_VERSION),
        _ => None,
    }
}

/// Apple `xcrun --sdk` name for Apple targets.
pub const fn apple_sdk_name(target: &str) -> Option<&'static str> {
    match target.as_bytes() {
        b"macos" => Some("macosx"),
        b"ios" => Some("iphoneos"),
        b"ios-sim" => Some("iphonesimulator"),
        _ => None,
    }
}

/// Resolve the Apple SDK path via `xcrun --sdk <sdk> --show-sdk-path`.
pub fn resolve_apple_sdk_path(target: &str) -> Result<Option<PathBuf>, NativeBuildError> {
    let Some(sdk) = apple_sdk_name(target) else {
        return Ok(None);
    };
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .map_err(|error| NativeBuildError::AppleSdkUnavailable {
            target: target.to_string(),
            sdk,
            detail: error.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("xcrun exited with {}", output.status)
        } else {
            stderr
        };
        return Err(NativeBuildError::AppleSdkUnavailable {
            target: target.to_string(),
            sdk,
            detail,
        });
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err(NativeBuildError::AppleSdkUnavailable {
            target: target.to_string(),
            sdk,
            detail: "xcrun returned an empty SDK path".to_string(),
        });
    }
    Ok(Some(PathBuf::from(path)))
}

/// Whether any declared step runs for `target`.
pub fn has_applicable_native_steps(steps: &BTreeMap<String, NativeBuildStep>, target: &str) -> bool {
    steps.values().any(|step| step.applies_to(target))
}

/// Project-relative directory where a step's `$ACACIA_OUT` lives under `caches/`.
pub fn native_step_output_dir(project_dir: &Path, step_id: &str, target: &str, profile: &str) -> PathBuf {
    acacia_paths::project_cache_dir(project_dir)
        .join("native")
        .join(step_id)
        .join(target)
        .join(profile)
}

/// Project-relative path to one declared output of a native build step.
pub fn native_step_output_relative_path(step_id: &str, target: &str, profile: &str, output: &str) -> String {
    let normalized = output.replace('\\', "/");
    format!(
        "{}/{}/native/{step_id}/{target}/{profile}/{normalized}",
        acacia_paths::PROJECT_MACHINE_LOCAL_DIR,
        acacia_paths::PROJECT_CACHE_DIR
    )
}

/// Return a copy of `bundle` with every native build step output for
/// `(target, profile)` appended as a native library declaration so existing
/// bundle and Play staging handles copying, signing, collision checks and iOS
/// force-loading identically.
pub fn bundle_with_native_build_outputs(
    bundle: &BundleSection,
    steps: &BTreeMap<String, NativeBuildStep>,
    target: &str,
    profile: &str,
) -> BundleSection {
    let mut effective = bundle.clone();
    for (step_id, step) in steps {
        let Some(outputs) = step.outputs_for_target(target) else {
            continue;
        };
        for output in outputs {
            effective.native_libraries.push(BundleNativeLibrary {
                source: native_step_output_relative_path(step_id, target, profile, output),
                platforms: vec![target.to_string()],
            });
        }
    }
    effective
}

/// Run all declared native steps matching the current host for the `dev` profile.
/// Returns immediately without probing SDKs when no step applies to the host.
pub fn run_host_dev_native_build_steps(
    project_dir: &Path,
    steps: &BTreeMap<String, NativeBuildStep>,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<PathBuf>, NativeBuildError> {
    if !has_applicable_native_steps(steps, host_platform_token()) {
        return Ok(Vec::new());
    }
    let context = NativeBuildContext::host_dev()?;
    run_native_build_steps(project_dir, steps, &context, deadline, canceled)
}

/// Execute every `[build.native.<id>]` step that applies to `context.target` in
/// deterministic step-id order, and verify every declared output file exists
/// under `$ACACIA_OUT`.
pub fn run_native_build_steps(
    project_dir: &Path,
    steps: &BTreeMap<String, NativeBuildStep>,
    context: &NativeBuildContext,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<PathBuf>, NativeBuildError> {
    if !has_applicable_native_steps(steps, &context.target) {
        return Ok(Vec::new());
    }

    let project_root = std::fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    let mut produced = Vec::new();

    for (step_id, step) in steps {
        let Some(outputs) = step.outputs_for_target(&context.target) else {
            continue;
        };
        let out_dir = native_step_output_dir(&project_root, step_id, &context.target, &context.profile);
        std::fs::create_dir_all(&out_dir)?;

        let mut command = build_step_command(&project_root, &out_dir, step, context);
        let description = format!("native build step '{step_id}' for target '{}'", context.target);
        let output = match acacia_process_supervisor::run_captured(&mut command, &description, deadline, canceled) {
            Ok(output) => output,
            Err(error)
                if error.kind == acacia_process_supervisor::ProcessRunErrorKind::Spawn && error.cleanup_complete =>
            {
                return Err(NativeBuildError::SpawnFailed {
                    step: step_id.clone(),
                    target: context.target.clone(),
                    program: step.run[0].clone(),
                    source: std::io::Error::other(error.to_string()),
                });
            }
            Err(error) => return Err(NativeBuildError::Process(error)),
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let combined = match (stderr.is_empty(), stdout.is_empty()) {
                (false, _) => stderr,
                (true, false) => stdout,
                (true, true) => String::new(),
            };
            let detail = if combined.is_empty() {
                String::new()
            } else {
                format!(":\n{combined}")
            };
            return Err(NativeBuildError::CommandFailed {
                step: step_id.clone(),
                target: context.target.clone(),
                status: output.status,
                detail,
            });
        }

        let canonical_out = std::fs::canonicalize(&out_dir)?;
        for expected in outputs {
            let relative = portable_bundle_path(expected);
            let candidate = out_dir.join(&relative);
            let resolved = match std::fs::canonicalize(&candidate) {
                Ok(path) => path,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(NativeBuildError::MissingOutput {
                        step: step_id.clone(),
                        target: context.target.clone(),
                        output: expected.clone(),
                        out_dir,
                    });
                }
                Err(error) => return Err(NativeBuildError::Io(error)),
            };
            if !resolved.starts_with(&canonical_out) {
                return Err(NativeBuildError::EscapingOutput {
                    step: step_id.clone(),
                    target: context.target.clone(),
                    output: expected.clone(),
                    out_dir,
                });
            }
            if !resolved.is_file() {
                return Err(NativeBuildError::MissingOutput {
                    step: step_id.clone(),
                    target: context.target.clone(),
                    output: expected.clone(),
                    out_dir,
                });
            }
            produced.push(resolved);
        }
    }

    Ok(produced)
}

fn build_step_command(
    project_root: &Path,
    out_dir: &Path,
    step: &NativeBuildStep,
    context: &NativeBuildContext,
) -> Command {
    let mut command = Command::new(&step.run[0]);
    command.args(&step.run[1..]);
    command.current_dir(project_root);
    command.env("ACACIA_TARGET", &context.target);
    command.env("ACACIA_PROFILE", &context.profile);
    command.env("ACACIA_OUT", out_dir);
    command.env("ACACIA_PROJECT", project_root);
    command.env("ACACIA_TARGET_TRIPLE", &context.target_triple);
    command.env("ACACIA_ARCH", &context.architecture);

    if let Some(min_os) = &context.min_os_version {
        command.env("ACACIA_MIN_OS_VERSION", min_os);
    } else {
        command.env_remove("ACACIA_MIN_OS_VERSION");
    }

    if let Some(apple_sdk) = &context.apple_sdk {
        command.env("ACACIA_APPLE_SDK", apple_sdk);
    } else {
        command.env_remove("ACACIA_APPLE_SDK");
    }

    if let Some(android) = &context.android_toolchain {
        command.env("CC", &android.cc);
        command.env("CXX", &android.cxx);
        command.env("AR", &android.ar);
        command.env("ANDROID_NDK_HOME", &android.ndk_root);
        command.env("ACACIA_ANDROID_NDK", &android.ndk_root);
    } else {
        command.env_remove("ACACIA_ANDROID_NDK");
    }

    command
}

#[cfg(test)]
#[path = "tests/native_build/mod.rs"]
mod tests;
