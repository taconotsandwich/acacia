//! The output root a managed engine build holds while its MSBuild runs.
//!
//! The rule that names the root, the arguments that point MSBuild at it and
//! the lock live in `acacia-scripting-build`, which every engine build shares.

use acacia_file_lock::FileLock;
use acacia_scripting_build::{EngineBuildSettings, lock_engine_output_root};

use super::BuildError;

/// The root of one engine build, locked until this drops, and the MSBuild
/// arguments that compile the build's settings into it.
pub(super) struct DotnetOutput {
    arguments: Vec<String>,
    _lock: FileLock,
}

/// The engine a CoreCLR game build compiles through its project reference:
/// the player's, with no editor, no browser and no NativeAOT.
pub(super) fn game_engine_settings(package_defines: &str) -> EngineBuildSettings<'_> {
    EngineBuildSettings {
        package_defines,
        editor: false,
        browser: false,
        native_aot: false,
    }
}

/// The engine a project's scripts compile against: the player's, or the
/// editor's when the project's tests run in the editor app.
pub(super) fn script_engine_settings(
    package_defines: &str,
    test_host: Option<super::context::TestBuildHost>,
) -> EngineBuildSettings<'_> {
    EngineBuildSettings {
        editor: test_host == Some(super::context::TestBuildHost::App),
        ..game_engine_settings(package_defines)
    }
}

/// The engine a browser-wasm build compiles: the player's, for the browser.
pub(super) fn browser_engine_settings(package_defines: &str) -> EngineBuildSettings<'_> {
    EngineBuildSettings {
        browser: true,
        ..game_engine_settings(package_defines)
    }
}

impl DotnetOutput {
    pub(super) fn acquire(ctx: &super::BuildContext, settings: &EngineBuildSettings<'_>) -> Result<Self, BuildError> {
        let root = settings.output_root(&super::engine_output_root()?);
        let lock = lock_engine_output_root(&root, ctx.process_deadline, &|| ctx.is_canceled())?;
        let arguments = settings.msbuild_arguments(&root);
        Ok(Self { arguments, _lock: lock })
    }

    pub(super) fn arguments(&self) -> &[String] {
        &self.arguments
    }
}
