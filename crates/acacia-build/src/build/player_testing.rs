use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

use acacia_asset::RuntimeRole;

use super::{BuildContext, BuildError, BuildOptions, context::TestBuildHost};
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
) -> Result<TestPlayerBuild, BuildError> {
    let check = || {
        acacia_process_supervisor::check_cancellation("build packaged project tests", Some(deadline), &|| {
            canceled.load(std::sync::atomic::Ordering::Acquire)
        })
    };
    check()?;
    let TestPlayerBuildOptions {
        target,
        profile,
        options,
    } = selection;
    if target == TargetPlatform::Bare {
        return Err(crate::error::HostBuildError::PlayerTestEntryUnavailable {
            target: target.as_str(),
        }
        .into());
    }
    let mut context = BuildContext::new(project, profile, target, RuntimeRole::Client, options.host.as_deref())?;
    if context.host_kind().is_no_std() {
        return Err(crate::error::HostBuildError::PlayerTestsRequireStdHost.into());
    }
    context.use_test_host(TestBuildHost::Player);
    context.process_cancellation = Some(Arc::clone(canceled));
    context.process_deadline = Some(deadline);
    let _lock = lock_build(context.paths.cache_dir(), deadline, canceled)?;
    let product = context.product_name().to_owned();
    check()?;
    let paths = super::build_context(context, options)?;
    check()?;
    let bundle = paths.bundle_dir();
    if target == TargetPlatform::Web {
        return Ok(TestPlayerBuild {
            product_path: paths.bundle_entry(),
            bundle_dir: bundle,
            executable: None,
            bundle_id: None,
        });
    }
    if matches!(
        target,
        TargetPlatform::Android | TargetPlatform::Ios | TargetPlatform::IosSimulator
    ) {
        return Ok(TestPlayerBuild {
            product_path: crate::bundle::assemble_mobile_application(
                &paths.bundle_entry(),
                &product,
                target,
                profile,
                Some(deadline),
                &|| canceled.load(std::sync::atomic::Ordering::Acquire),
            )?,
            bundle_dir: bundle,
            executable: None,
            bundle_id: Some(format!(
                "com.acacia.{}",
                crate::bundle::identifier_suffix(&product, true)
            )),
        });
    }
    let executable = paths
        .bundle_executable()
        .expect("every desktop target has a bundle executable");
    if !executable.is_file() {
        return Err(crate::error::HostBuildError::MissingPlayerTestExecutable { path: executable }.into());
    }
    Ok(TestPlayerBuild {
        product_path: paths.bundle_entry(),
        bundle_dir: bundle,
        executable: Some(executable),
        bundle_id: None,
    })
}

fn lock_build(
    directory: &Path,
    deadline: Instant,
    canceled: &Arc<AtomicBool>,
) -> Result<acacia_file_lock::FileLock, BuildError> {
    acacia_process_supervisor::check_cancellation("lock Player test build", Some(deadline), &|| {
        canceled.load(std::sync::atomic::Ordering::Acquire)
    })?;
    std::fs::create_dir_all(directory)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("build.lock"))?;
    Ok(acacia_process_supervisor::lock_file(
        file,
        "lock Player test build",
        Some(deadline),
        &|| canceled.load(std::sync::atomic::Ordering::Acquire),
    )?)
}

#[cfg(test)]
#[path = "../tests/build/player_testing.rs"]
mod tests;
