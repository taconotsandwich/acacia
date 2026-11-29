//! The C# fixture plugin build the managed editor tests share.

use std::path::{Path, PathBuf};

/// The fixture's build processor, in its own file because its namespace is what
/// the declaration's `typeName` is made of.
const FIXTURE_BUILD_PROCESSOR_SOURCE: &str = include_str!("fixture_build_processor.cs");
const FIXTURE_ASSET_POSTPROCESSOR_SOURCE: &str = include_str!("fixture_asset_postprocessor.cs");

/// Build the C# fixture with `plugin_source` as its plugin and the fixture's
/// build processor beside it, and return its dll.
pub fn build_fixture_assembly(dotnet_dir: &Path, directory: &Path, plugin_source: &str) -> PathBuf {
    crate::managed_editor::fixture::build_fixture_assembly(
        dotnet_dir,
        directory,
        &[
            ("FixturePlugin.cs", plugin_source),
            ("StripDebugSymbols.cs", FIXTURE_BUILD_PROCESSOR_SOURCE),
            ("GenerateThumbnails.cs", FIXTURE_ASSET_POSTPROCESSOR_SOURCE),
        ],
    )
}
