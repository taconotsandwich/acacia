//! The modules the reload benchmark replaces, built before it runs: the C#
//! script test assembly with its metadata, and a native plugin in Rust that
//! carries scripts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_scripting_build::ensure_pinned_dotnet_sdk;
use acacia_scripting_build::script_test_assembly::{build_script_test_assembly, emit_script_test_metadata};

/// The C# module's entry assembly.
const MODULE: &str = "ScriptTestAssembly";

/// The name of the Rust plugin, in its manifest and as a crate.
pub const PLUGIN: &str = "script_plugin";

/// The directory of the C# module in a prepared `fixture`.
pub fn managed(fixture: &Path) -> PathBuf {
    fixture.join("managed")
}

/// The library of the Rust plugin in a prepared `fixture`.
pub fn plugin(fixture: &Path) -> PathBuf {
    fixture.join(acacia_dylib::dylib_filename(PLUGIN))
}

/// Build both modules for the workspace at `root` into `destination`.
pub fn prepare(root: &Path, destination: &Path) {
    prepare_managed(root, &managed(destination));
    prepare_plugin(root, destination);
}

fn prepare_plugin(root: &Path, destination: &Path) {
    let source = root.join("crates/acacia-dylib/tests/fixtures/script-plugin");
    let target = destination.join("plugin-target");
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--locked",
            "--release",
            "--package",
            "script-plugin",
            "--target-dir",
        ])
        .arg(&target)
        .current_dir(&source)
        .env_remove("CARGO_BUILD_TARGET")
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the script plugin builds");
    let library = plugin(destination);
    let built = library.file_name().expect("a library has a file name");
    fs::copy(target.join("release").join(built), &library).expect("the plugin is copied");
    fs::remove_dir_all(&target).expect("the build's own files are removed");
}

/// The assembly, its metadata and the settings of the runtime that hosts it.
fn prepare_managed(root: &Path, destination: &Path) {
    let built = build_script_test_assembly(root).expect("the script test assembly builds");
    let metadata = emit_script_test_metadata(root, &built, "acacia-script-reload-bench", true)
        .expect("the weaver writes the metadata");
    copy_files(&built.output_dir, destination);
    copy_files(&metadata, destination);

    let sdk = ensure_pinned_dotnet_sdk(&Default::default()).expect("the pinned .NET SDK");
    acacia_scripting_build::retain_coreclr_runtime_config(destination, Some(MODULE)).expect("one runtime config");
    let hostfxr = sdk.hostfxr_path().expect("the pinned hostfxr");
    let version = hostfxr
        .parent()
        .and_then(Path::file_name)
        .expect("hostfxr sits under its version");
    let config = destination.join(format!("{MODULE}.runtimeconfig.json"));
    fs::write(&config, runtime_config(&version.to_string_lossy())).expect("the runtime config is written");
    sdk.write_hostfxr_marker(&config)
        .expect("the hostfxr marker is written");
}

/// The pinned framework, with the background work that would make a count vary
/// turned off: recompiling warm methods and collecting on another thread.
fn runtime_config(version: &str) -> String {
    format!(
        r#"{{
  "runtimeOptions": {{
    "tfm": "net10.0",
    "rollForward": "Disable",
    "framework": {{ "name": "Microsoft.NETCore.App", "version": "{version}" }},
    "configProperties": {{
      "System.GC.Concurrent": false,
      "System.Runtime.TieredCompilation": false
    }}
  }}
}}
"#
    )
}

fn copy_files(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("the module's directory");
    for entry in fs::read_dir(source).expect("the built files") {
        let path = entry.expect("a built file").path();
        if path.is_file() {
            let name = path.file_name().expect("a file has a name");
            fs::copy(&path, destination.join(name)).expect("the file is copied");
        }
    }
}
