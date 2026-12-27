use std::path::{Path, PathBuf};

use acacia_asset::{Sha256Digest, hash_bytes, hash_file};

use super::sdk_prepare::write_if_different;
use super::{BuildContext, BuildError};

const WEB_BRIDGE_OBJECT_STAMP: &str = "acacia_web_bridge.o.stamp";

pub(super) struct WebBridgeArtifacts {
    pub(super) object_path: PathBuf,
    pub(super) js_library_path: PathBuf,
    pub(super) emcc_exports: Vec<String>,
    pub(super) js_path: PathBuf,
    pub(super) host_js_path: PathBuf,
    pub(super) browser_exports_cs_path: PathBuf,
}

#[derive(Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct WebBridgeObjectStamp {
    source: Sha256Digest,
    threaded: bool,
    rustc: Sha256Digest,
    object: Sha256Digest,
}

pub(super) fn write_web_bridge_artifacts(ctx: &BuildContext) -> Result<WebBridgeArtifacts, BuildError> {
    let model = acacia_bindgen::ApiModel::load_workspace(&ctx.engine_source_root)?;
    let rust_bridge = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_rust(&model);
    let threaded = ctx.uses_audio_worklet();
    let emcc_exports = rust_bridge.emcc_exported_functions(threaded);

    let bridge_dir = ctx.paths.web_bridge_dir();
    let rs_path = bridge_dir.join("acacia_web_bridge.rs");
    let object_path = bridge_dir.join("acacia_web_bridge.o");
    let js_library_path = bridge_dir.join("acacia_web_bridge.lib.js");
    let js_path = bridge_dir.join("acacia_web_bridge.js");
    let host_js_path = bridge_dir.join("acacia_web_host.js");
    let browser_exports_cs_path = bridge_dir.join("AcaciaBrowserExports.g.cs");

    write_if_different(&rs_path, rust_bridge.rust_source.as_bytes())?;
    write_if_different(&js_library_path, rust_bridge.js_library.as_bytes())?;
    write_if_different(
        &js_path,
        acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_js(&model).as_bytes(),
    )?;
    write_if_different(&host_js_path, b"export {};\n")?;
    write_if_different(
        &browser_exports_cs_path,
        emit_web_browser_exports_cs(ctx.test_host.is_some()).as_bytes(),
    )?;
    compile_web_bridge_object(
        ctx,
        &rs_path,
        &object_path,
        rust_bridge.rust_source.as_bytes(),
        threaded,
    )?;

    Ok(WebBridgeArtifacts {
        object_path,
        js_library_path,
        emcc_exports,
        js_path,
        host_js_path,
        browser_exports_cs_path,
    })
}

fn compile_web_bridge_object(
    ctx: &BuildContext,
    source_path: &Path,
    object_path: &Path,
    source_bytes: &[u8],
    threaded: bool,
) -> Result<(), BuildError> {
    let source_digest = hash_bytes(source_bytes);
    let rustc_digest = rustc_version_digest(ctx)?;
    let bridge_dir = object_path.parent().unwrap_or_else(|| Path::new("."));
    let stamp_path = bridge_dir.join(WEB_BRIDGE_OBJECT_STAMP);

    if object_path.is_file()
        && let Ok(encoded) = std::fs::read_to_string(&stamp_path)
        && let Ok(stamp) = toml::from_str::<WebBridgeObjectStamp>(&encoded)
        && stamp.source == source_digest
        && stamp.threaded == threaded
        && stamp.rustc == rustc_digest
        && hash_file(object_path).ok().as_ref() == Some(&stamp.object)
    {
        return Ok(());
    }

    std::fs::create_dir_all(bridge_dir)?;
    let temp = tempfile::Builder::new()
        .prefix("acacia_web_bridge-")
        .suffix(".o")
        .tempfile_in(bridge_dir)?;
    let mut command = web_bridge_rustc_command(ctx, source_path, temp.path(), threaded)?;
    let output = ctx.run_command(&mut command, "compile web bridge object")?;
    if !output.status.success() {
        return Err(crate::error::WebBuildError::CompileWebBridgeNonZeroExit {
            path: source_path.to_path_buf(),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }

    let object_bytes = std::fs::read(temp.path())?;
    let object_digest = hash_bytes(&object_bytes);
    write_if_different(object_path, &object_bytes)?;
    let stamp = WebBridgeObjectStamp {
        source: source_digest,
        threaded,
        rustc: rustc_digest,
        object: object_digest,
    };
    if let Ok(encoded) = toml::to_string_pretty(&stamp) {
        let _ = acacia_paths::durable_fs::atomic_write(&stamp_path, encoded.as_bytes());
    }
    Ok(())
}

fn web_bridge_rustc_command(
    ctx: &BuildContext,
    source_path: &Path,
    output_path: &Path,
    threaded: bool,
) -> Result<std::process::Command, BuildError> {
    let mut command = std::process::Command::new("rustc");
    command
        .args([
            "--crate-type=lib",
            "--crate-name",
            "acacia_web_bridge",
            "--edition=2024",
            "--target",
            "wasm32-unknown-unknown",
            "-C",
            "opt-level=z",
            "-C",
            "panic=abort",
            "-C",
            "target-cpu=mvp",
            "--emit=obj",
            "--check-cfg",
            "cfg(acacia_web_threads)",
        ])
        .arg("-o")
        .arg(output_path)
        .arg(source_path)
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    if threaded {
        command.args(["--cfg", "acacia_web_threads"]);
    }
    acacia_engine_identity::toolchain::pin(&mut command, &ctx.engine_source_root)?;
    Ok(command)
}

fn rustc_version_digest(ctx: &BuildContext) -> Result<Sha256Digest, BuildError> {
    let mut command = std::process::Command::new("rustc");
    command
        .arg("-vV")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    acacia_engine_identity::toolchain::pin(&mut command, &ctx.engine_source_root)?;
    let output = ctx.run_command(&mut command, "inspect web bridge rustc version")?;
    if !output.status.success() {
        return Err(crate::error::WebBuildError::InspectWebBridgeRustcNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }
    Ok(hash_bytes(&output.stdout))
}

pub(super) fn emit_web_browser_exports_cs(project_tests: bool) -> String {
    r#"// <auto-generated/>
#nullable enable
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.JavaScript;
using System.Threading.Tasks;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine
{
    public static partial class BrowserManagedExports
    {
        [JSExport]
        public static Task<string> BrowserGetEntryPoints() => Task.FromResult(EntryPoints());

        private static unsafe string EntryPoints() => String.Join(",", new uint[]
        {
            __ACACIA_MANAGED_ABI_VERSION__,
            (uint)(nuint)(delegate* unmanaged<int>)&Initialize,
            (uint)(nuint)(delegate* unmanaged<nint, uint, uint>)&ScriptBridge.DispatchPacket,
            (uint)(nuint)(delegate* unmanaged<nint, int, nint, nint, int>)&PlayModeRuntime.Enter,
            (uint)(nuint)(delegate* unmanaged<int>)&PlayModeRuntime.BeginGeneration,
            (uint)(nuint)(delegate* unmanaged<int>)&PlayModeRuntime.BeginExit,
            (uint)(nuint)(delegate* unmanaged<int>)&PlayModeRuntime.Exit,
            (uint)(nuint)(delegate* unmanaged<nint, void>)&PlayModeRuntime.Free,
            (uint)(nuint)(delegate* unmanaged<byte*, int, ulong, byte*, int, int>)&DataBridge.LoadDataAsset,
            (uint)(nuint)(delegate* unmanaged<byte*, int, int>)&DataBridge.EvictDataAsset,
            (uint)(nuint)(delegate* unmanaged<byte*, int, byte*, int, int>)&DataBridge.ReloadDataAsset,
            __ACACIA_TEST_ENTRY__,
        });

        [UnmanagedCallersOnly]
        private static int Initialize() => GeneratedRuntimeBootstrap.InitializeForAcaciaBrowserHostManaged();
    }
}
"#
    .replace(
        "__ACACIA_MANAGED_ABI_VERSION__",
        &acacia_bindgen::WEB_MANAGED_ABI_VERSION.to_string(),
    )
    .replace(
        "__ACACIA_TEST_ENTRY__",
        if project_tests {
            "(uint)(nuint)(delegate* unmanaged<nint, int, nint, int, int>)&global::Acacia.Testing.GeneratedTestBootstrap.Dispatch"
        } else {
            "0"
        },
    )
}

#[cfg(test)]
#[path = "../tests/build/web_bridge.rs"]
mod tests;
