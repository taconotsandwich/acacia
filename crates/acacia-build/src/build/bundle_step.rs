use std::path::{Path, PathBuf};

use super::{BuildContext, CliError, web_bundle};
use crate::platform::{ManagedHostMode, TargetPlatform};

pub(super) fn step_bundle(
    ctx: &BuildContext,
    linked_dir: &Path,
    managed_host_mode: Option<ManagedHostMode>,
) -> Result<PathBuf, CliError> {
    let _span = tracing::info_span!(
        target: "acacia::build",
        "step_bundle",
        target = ctx.target.as_str(),
    )
    .entered();
    eprintln!("  target: {}", ctx.target.as_str());

    let output_dir = ctx.bundle_dir.clone().unwrap_or_else(|| ctx.build_dir.join("bundle"));
    std::fs::create_dir_all(&output_dir)?;

    let product_name = ctx.product_name();
    let project_tests = ctx.test_host == Some(super::context::TestBuildHost::Player);

    let executable = match ctx.target {
        TargetPlatform::Windows => linked_dir.join(format!("{product_name}.exe")),
        _ => linked_dir.join(&product_name),
    };
    let canceled = || {
        ctx.process_cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    };

    match ctx.target {
        TargetPlatform::MacOS => {
            crate::bundle::bundle_macos(
                &output_dir,
                &product_name,
                &executable,
                managed_host_mode,
                ctx.codesign_identity.as_deref(),
                ctx.process_deadline,
                &canceled,
            )?;
            eprintln!("  bundled macOS .app to {}", output_dir.display());
        }
        TargetPlatform::Windows => {
            crate::bundle::bundle_windows(&output_dir, &product_name, &executable, ctx.process_deadline, &canceled)?;
            eprintln!("  bundled Windows package to {}", output_dir.display());
        }
        TargetPlatform::Linux | TargetPlatform::SteamOS | TargetPlatform::Fedora | TargetPlatform::Ubuntu => {
            let strip_annotations = ctx.profile == crate::platform::BuildProfile::Release
                && acacia_project::cargo_workspace::profile_value(
                    &ctx.project_dir,
                    ctx.runtime_cargo_profile(),
                    "strip",
                )
                .map_err(|error| CliError::Other(error.to_string()))?
                .is_some_and(|value| {
                    value != toml::Value::String("none".into()) && value != toml::Value::Boolean(false)
                });
            crate::bundle::bundle_linux(
                &output_dir,
                &product_name,
                &executable,
                strip_annotations.then_some(ctx.resolved_target.triple.as_str()),
            )?;
            eprintln!("  bundled Linux package to {}", output_dir.display());
        }
        TargetPlatform::Android => {
            let bundle = acacia_project::native_build::bundle_with_native_build_outputs(
                &ctx.manifest.bundle,
                &ctx.manifest.build.native,
                ctx.target.package_token(),
                ctx.profile.cargo_profile(),
            );
            crate::bundle::bundle_android(
                &output_dir,
                &product_name,
                linked_dir,
                &ctx.project_dir,
                &bundle,
                project_tests,
            )?;
            eprintln!("  bundled Android Gradle project to {}", output_dir.display());
        }
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            let bundle = acacia_project::native_build::bundle_with_native_build_outputs(
                &ctx.manifest.bundle,
                &ctx.manifest.build.native,
                ctx.target.package_token(),
                ctx.profile.cargo_profile(),
            );
            crate::bundle::bundle_ios(
                &output_dir,
                &product_name,
                linked_dir,
                &ctx.project_dir,
                &bundle,
                ctx.target,
                project_tests,
            )?;
            eprintln!(
                "  bundled iOS Xcode-ready project ({}) to {}",
                ctx.target.as_str(),
                output_dir.display()
            );
        }
        TargetPlatform::Web => {
            web_bundle::bundle_web(ctx, linked_dir, &output_dir, &product_name)?;
            eprintln!("  bundled web app to {}", output_dir.display());
        }
        TargetPlatform::Bare => {
            crate::bundle::bundle_bare(&output_dir, &product_name, linked_dir)?;
            eprintln!("  bundled bare host to {}", output_dir.display());
        }
    }

    Ok(output_dir)
}
