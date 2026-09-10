use std::{
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

use super::{context::TestBuildHost, BuildContext, BuildOptions, CliError};
use crate::platform::{BuildProfile, TargetPlatform};

#[derive(Clone, Debug)]
pub struct TestPlayerBuildOptions {
    pub target: TargetPlatform,
    pub profile: BuildProfile,
    pub options: BuildOptions,
}

#[derive(Clone, Debug)]
pub struct TestPlayerBuild {
    pub bundle_dir: PathBuf,
    pub product_path: PathBuf,
    pub executable: Option<PathBuf>,
    pub bundle_id: Option<String>,
}

pub fn build_packaged_project_tests(
    project: &Path,
    selection: TestPlayerBuildOptions,
    canceled: &Arc<AtomicBool>,
    deadline: Instant,
) -> Result<TestPlayerBuild, CliError> {
    let check = || {
        acacia_process_supervisor::check_cancellation(
            "build packaged project tests",
            Some(deadline),
            &|| canceled.load(std::sync::atomic::Ordering::Acquire),
        )
    };
    check()?;
    let TestPlayerBuildOptions {
        target,
        profile,
        options,
    } = selection;
    if !target.supports_server_build() {
        return Err(CliError::Other(format!(
            "packaged Player test entry is not available for {}",
            target.as_str()
        )));
    }
    let mut context =
        BuildContext::new_with_host(project, profile, target, options.host.as_deref())?;
    if context.host_kind().is_no_std() {
        return Err(CliError::Other(
            "Player tests require a standard-library application host".into(),
        ));
    }
    context.test_host = Some(TestBuildHost::Player);
    context.process_cancellation = Some(Arc::clone(canceled));
    context.process_deadline = Some(deadline);
    context.build_dir = context
        .project_dir
        .join("build/tests")
        .join(target.as_str())
        .join(match profile {
            BuildProfile::Dev => "debug",
            BuildProfile::Release => "release",
        });
    context.cache_dir = context.cache_dir.join("player-tests");
    let product = context.product_name();
    check()?;
    let bundle = super::build_context(context, options)?;
    check()?;
    let executable = match target {
        TargetPlatform::MacOS => bundle.join(format!("{product}.app/Contents/MacOS/{product}")),
        TargetPlatform::Windows => bundle.join(&product).join(format!("{product}.exe")),
        _ => bundle.join(&product).join(&product),
    };
    if !executable.is_file() {
        return Err(CliError::Other(format!(
            "Player test build did not produce {}",
            executable.display()
        )));
    }
    Ok(TestPlayerBuild {
        product_path: if target == TargetPlatform::MacOS {
            bundle.join(format!("{product}.app"))
        } else {
            bundle.join(&product)
        },
        bundle_dir: bundle,
        executable: Some(executable),
        bundle_id: None,
    })
}

#[cfg(test)]
#[path = "../tests/build/player_testing.rs"]
mod tests;
