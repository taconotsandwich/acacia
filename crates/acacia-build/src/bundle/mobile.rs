use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use crate::{BuildError, BuildProfile, TargetPlatform};

/// Assemble the platform project emitted by bundling into an installable application.
pub fn assemble_mobile_application(
    project: &Path,
    product: &str,
    target: TargetPlatform,
    profile: BuildProfile,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<PathBuf, BuildError> {
    acacia_process_supervisor::check_cancellation("assemble mobile application", deadline, canceled)?;
    let project = project.canonicalize()?;
    let (mut command, artifact) = match target {
        TargetPlatform::Android => {
            let mut command = Command::new(project.join(super::GRADLE_WRAPPER));
            command.arg("-p").arg(&project);
            let artifact = match profile {
                BuildProfile::Dev => {
                    command.args(["assembleDebug", "--no-daemon", "--console=plain"]);
                    project.join("app/build/outputs/apk/debug/app-debug.apk")
                }
                BuildProfile::Release => {
                    command.args([
                        "assembleRelease",
                        "-PacaciaDebugSignRelease",
                        "--no-daemon",
                        "--console=plain",
                    ]);
                    project.join("app/build/outputs/apk/release/app-release.apk")
                }
            };
            if let Some(java_home) = resolve_java_home(deadline, canceled)? {
                command.env("JAVA_HOME", java_home);
            }
            (command, artifact)
        }
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            let xcodebuild =
                acacia_fs::find_executable("xcodebuild").ok_or(crate::error::MobileBundleError::MissingXcodebuild)?;
            let configuration = match profile {
                BuildProfile::Dev => "Debug",
                BuildProfile::Release => "Release",
            };
            let sdk = if target == TargetPlatform::IosSimulator {
                "iphonesimulator"
            } else {
                "iphoneos"
            };
            let output = project.join(format!("build/{configuration}-{sdk}"));
            std::fs::create_dir_all(&output)?;
            let mut command = Command::new(xcodebuild);
            command
                .arg("-project")
                .arg(project.join(format!("{product}.xcodeproj")))
                .args([
                    "-target",
                    product,
                    "-configuration",
                    configuration,
                    "-sdk",
                    sdk,
                    "CODE_SIGNING_ALLOWED=NO",
                    "ARCHS=arm64",
                    "ONLY_ACTIVE_ARCH=YES",
                ])
                .arg(format!("CONFIGURATION_BUILD_DIR={}", output.display()))
                .arg("build");
            (command, output.join(format!("{product}.app")))
        }
        _ => {
            return Err(crate::error::MobileBundleError::UnsupportedTarget {
                target: target.as_str(),
            }
            .into());
        }
    };
    let output =
        acacia_process_supervisor::run_captured(&mut command, "assemble mobile application", deadline, canceled, &[])?;
    if !output.status.success() {
        return Err(crate::error::MobileBundleError::AssemblyNonZeroExit {
            status: output.status,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
        .into());
    }
    let exists = if target == TargetPlatform::Android {
        artifact.is_file()
    } else {
        artifact.join("Info.plist").is_file()
    };
    if !exists {
        return Err(crate::error::MobileBundleError::MissingArtifact { path: artifact }.into());
    }
    Ok(artifact)
}

fn resolve_java_home(
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Option<PathBuf>, BuildError> {
    if let Some(path) = std::env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
    {
        return Ok(Some(path));
    }
    if !cfg!(target_os = "macos") {
        return Ok(None);
    }
    let output = acacia_process_supervisor::run_captured(
        &mut Command::new("/usr/libexec/java_home"),
        "resolve Gradle Java runtime",
        deadline,
        canceled,
        &[],
    )?;
    if !output.status.success() {
        return Ok(None);
    }
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    Ok(path.is_dir().then_some(path))
}
