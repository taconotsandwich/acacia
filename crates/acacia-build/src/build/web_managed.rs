use std::path::{Path, PathBuf};

use super::browser_wasm::{clean_browser_wasm_publish_cache, stage_relinked_browser_native_assets};
use super::managed::{managed_engine_package_defines, msbuild_property_arg};
use super::managed_field_scanner::{generate_field_map_from_debug_il, managed_assembly_name};
use super::managed_source_generator::{
    ensure_source_generator_dll, inject_source_generator_targets_with_extra_compile,
    msbuild_absolute_path,
};
use super::{workspace_root, BuildContext, CliError};
use crate::platform::BuildProfile;

pub(super) fn write_web_bridge_artifacts(
    ctx: &BuildContext,
) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), CliError> {
    let api_dir = workspace_root().join("crates/acacia-bindgen/api");
    let model = acacia_bindgen::ApiModel::load_dir(&api_dir)
        .map_err(|err| CliError::Other(format!("failed to load Acacia API model: {err}")))?;

    let bridge_dir = ctx.cache_dir.join("web-bridge");
    std::fs::create_dir_all(&bridge_dir)?;
    let c_path = bridge_dir.join("acacia_web_bridge.c");
    let js_path = bridge_dir.join("acacia_web_bridge.js");
    let host_js_path = bridge_dir.join("acacia_web_host.js");
    let browser_exports_cs_path = bridge_dir.join("AcaciaBrowserExports.g.cs");
    std::fs::write(
        &c_path,
        acacia_bindgen::emit_web_bridge::emit_web_bridge_c(&model),
    )?;
    std::fs::write(
        &js_path,
        acacia_bindgen::emit_web_bridge::emit_web_bridge_js(&model),
    )?;
    std::fs::write(&host_js_path, "export {};\n")?;
    std::fs::write(&browser_exports_cs_path, emit_web_browser_exports_cs())?;
    Ok((c_path, js_path, host_js_path, browser_exports_cs_path))
}

pub(super) fn build_web_csharp_project(
    ctx: &BuildContext,
    csproj: &Path,
    output_dir: &Path,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;

    ensure_source_generator_dll()?;
    let (bridge_c, bridge_js, host_js, browser_exports_cs) = write_web_bridge_artifacts(ctx)?;
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let browser_engine_dll = build_browser_engine_dll(ctx, configuration)?;
    let injected_targets = inject_source_generator_targets_with_extra_compile(
        csproj,
        Some(&browser_exports_cs),
        Some(&browser_engine_dll),
    )?;
    let host_js_arg = msbuild_absolute_path(&host_js)?;
    let bridge_c_arg = msbuild_absolute_path(&bridge_c)?;
    let package_defines = managed_engine_package_defines(ctx);

    clean_browser_wasm_publish_cache(&ctx.project_dir, csproj, configuration)?;

    let publish_output = std::process::Command::new("dotnet")
        .arg("publish")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-r")
        .arg(ctx.target.dotnet_rid())
        .arg("-o")
        .arg(output_dir)
        .arg("--nologo")
        .arg("-p:WasmAppHost=false")
        .arg("-p:OutputType=Exe")
        .arg("-p:StartupObject=Acacia.Engine.GeneratedRuntimeBootstrap")
        .arg("-p:InvariantGlobalization=true")
        .arg("-p:UsingMicrosoftNETSdkWebAssembly=true")
        .arg("-p:WasmBuildNative=true")
        .arg(format!("-p:WasmMainJSPath={}", host_js_arg.display()))
        .arg("-p:AcaciaBrowser=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &package_defines,
        ))
        .arg(format!("-p:AcaciaWebBridgeC={}", bridge_c_arg.display()))
        .output();

    let _ = injected_targets.cleanup();
    let output = publish_output
        .map_err(|e| CliError::Other(format!("failed to run dotnet publish: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish browser-wasm failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    stage_relinked_browser_native_assets(ctx, output_dir, configuration)?;
    generate_field_map_from_debug_il(
        csproj,
        output_dir,
        &ctx.cache_dir.join("field-scanner/browser-il"),
        &ctx.cache_dir.join("field-scanner/browser"),
        &package_defines,
    )?;
    let assembly_name = managed_assembly_name(csproj);
    let browser_runtime_token = web_cache_token_for_files(
        output_dir,
        &[
            "dotnet.native.wasm",
            "dotnet.native.js",
            "dotnet.runtime.js",
            "dotnet.diagnostics.js",
        ],
    )?;
    write_dotnet_boot_config(output_dir, &assembly_name, Some(&browser_runtime_token))?;
    write_web_managed_config(output_dir, &assembly_name)?;
    std::fs::copy(&bridge_js, output_dir.join("acacia_web_bridge.js"))?;
    Ok(())
}

pub(super) fn build_browser_engine_dll(
    ctx: &BuildContext,
    configuration: &str,
) -> Result<PathBuf, CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-browser");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(&output_dir)
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaBrowser=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &managed_engine_package_defines(ctx),
        ))
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke browser Acacia.Engine build: {err}"
            ))
        })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }

    let dll = output_dir.join("Acacia.Engine.dll");
    if !dll.exists() {
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build did not produce {}",
            dll.display()
        )));
    }
    Ok(dll)
}

pub(super) fn emit_web_browser_exports_cs() -> &'static str {
    r#"// <auto-generated/>
#nullable enable
using System.Runtime.InteropServices.JavaScript;

namespace Acacia.Engine
{
    public static partial class BrowserManagedExports
    {
        [JSExport]
        public static int BrowserInitializeForAcaciaHost() => GeneratedRuntimeBootstrap.InitializeForAcaciaBrowserHostManaged();

        [JSExport]
        public static void BrowserOnAwake([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.Guard(nameof(BrowserOnAwake), U64(gcHandle), () => ScriptBridge.InvokeAwake(U64(gcHandle), U64(entityBits)));

        [JSExport]
        public static void BrowserBeginScriptFrame() => ScriptBridge.InvokeBeginScriptFrame();

        [JSExport]
        public static void BrowserEndScriptFrame() => ScriptBridge.InvokeEndScriptFrame();

        [JSExport]
        public static void BrowserOnEnable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.Guard(nameof(BrowserOnEnable), U64(gcHandle), () => ScriptBridge.InvokeEnable(U64(gcHandle), U64(entityBits)));

        [JSExport]
        public static void BrowserOnDisable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.Guard(nameof(BrowserOnDisable), U64(gcHandle), () => ScriptBridge.InvokeDisable(U64(gcHandle), U64(entityBits)));

        [JSExport]
        public static void BrowserOnStart([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.Guard(nameof(BrowserOnStart), U64(gcHandle), () => ScriptBridge.InvokeStart(U64(gcHandle), U64(entityBits)));

        [JSExport]
        public static void BrowserOnUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) =>
            ScriptBridge.Guard(nameof(BrowserOnUpdate), U64(gcHandle), () => ScriptBridge.InvokeUpdate(U64(gcHandle), U64(entityBits), deltaTime));

        [JSExport]
        public static void BrowserOnFixedUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float fixedDeltaTime) =>
            ScriptBridge.Guard(nameof(BrowserOnFixedUpdate), U64(gcHandle), () => ScriptBridge.InvokeFixedUpdate(U64(gcHandle), U64(entityBits), fixedDeltaTime));

        [JSExport]
        public static void BrowserOnLateUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) =>
            ScriptBridge.Guard(nameof(BrowserOnLateUpdate), U64(gcHandle), () => ScriptBridge.InvokeLateUpdate(U64(gcHandle), U64(entityBits), deltaTime));

        [JSExport]
        public static void BrowserOnDestroy([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.Guard(nameof(BrowserOnDestroy), U64(gcHandle), () => ScriptBridge.InvokeDestroy(U64(gcHandle), U64(entityBits)));

        [JSExport]
        public static void BrowserOnCollision(
            [JSMarshalAs<JSType.BigInt>] long gcHandle,
            [JSMarshalAs<JSType.BigInt>] long entityBits,
            [JSMarshalAs<JSType.BigInt>] long otherEntityBits,
            int kind,
            int contactsPtr,
            int contactsLen,
            float totalImpulse) =>
            ScriptBridge.Guard(nameof(BrowserOnCollision), U64(gcHandle), () => ScriptBridge.InvokeCollision(U64(gcHandle), U64(entityBits), U64(otherEntityBits), U8(kind), (nint)contactsPtr, contactsLen, totalImpulse));

        [JSExport]
        public static void BrowserOnTrigger(
            [JSMarshalAs<JSType.BigInt>] long gcHandle,
            [JSMarshalAs<JSType.BigInt>] long entityBits,
            [JSMarshalAs<JSType.BigInt>] long otherEntityBits,
            int kind) =>
            ScriptBridge.Guard(nameof(BrowserOnTrigger), U64(gcHandle), () => ScriptBridge.InvokeTrigger(U64(gcHandle), U64(entityBits), U64(otherEntityBits), U8(kind)));

        [JSExport]
        public static void BrowserSyncToEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize) =>
            ScriptBridge.Guard(nameof(BrowserSyncToEcs), U64(gcHandle), () => ScriptBridge.InvokeSyncToEcs(U64(gcHandle), (nint)blobPtr, U32(blobSize)));

        [JSExport]
        public static void BrowserSyncFromEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize) =>
            ScriptBridge.Guard(nameof(BrowserSyncFromEcs), U64(gcHandle), () => ScriptBridge.InvokeSyncFromEcs(U64(gcHandle), (nint)blobPtr, U32(blobSize)));

        [JSExport]
        public static void BrowserSwapEvents() => ScriptBridge.Guard(nameof(BrowserSwapEvents), 0, ScriptBridge.InvokeSwapEvents);

        [JSExport]
        public static int BrowserPlayEnter(int bufPtr, int bufLen, int outBufPtrPtr, int outBufLenPtr) =>
            PlayModeRuntime.InvokeEnter((nint)bufPtr, bufLen, (nint)outBufPtrPtr, (nint)outBufLenPtr);

        [JSExport]
        public static void BrowserPlayExit() => PlayModeRuntime.InvokeExit();

        [JSExport]
        public static void BrowserPlayFree(int ptr) => PlayModeRuntime.InvokeFree((nint)ptr);

        [JSExport]
        public static int BrowserDataLoad(int assetIdPtr, int assetIdLen, [JSMarshalAs<JSType.BigInt>] long typeId, int tomlPtr, int tomlLen) =>
            DataBridge.InvokeLoadDataAsset((nint)assetIdPtr, assetIdLen, U64(typeId), (nint)tomlPtr, tomlLen);

        [JSExport]
        public static int BrowserDataEvict(int assetIdPtr, int assetIdLen) =>
            DataBridge.InvokeEvictDataAsset((nint)assetIdPtr, assetIdLen);

        [JSExport]
        public static int BrowserDataReload(int assetIdPtr, int assetIdLen, int tomlPtr, int tomlLen) =>
            DataBridge.InvokeReloadDataAsset((nint)assetIdPtr, assetIdLen, (nint)tomlPtr, tomlLen);

        private static ulong U64(long value) => unchecked((ulong)value);

        private static uint U32(int value) => unchecked((uint)value);

        private static byte U8(int value) => unchecked((byte)value);
    }
}
"#
}

pub(super) fn write_dotnet_boot_config(
    output_dir: &Path,
    main_assembly_name: &str,
    cache_token: Option<&str>,
) -> Result<(), CliError> {
    let mut assemblies = Vec::new();
    let mut pdbs = Vec::new();
    let mut icu = Vec::new();
    let mut wasm_symbols = Vec::new();
    let mut has_native_wasm = false;
    let mut has_native_js = false;
    let mut has_runtime_js = false;
    let mut has_diagnostics_js = false;

    for entry in std::fs::read_dir(output_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        match name {
            "dotnet.native.wasm" => has_native_wasm = true,
            "dotnet.native.js" => has_native_js = true,
            "dotnet.runtime.js" => has_runtime_js = true,
            "dotnet.diagnostics.js" => has_diagnostics_js = true,
            _ => {
                if name.ends_with(".dll") {
                    assemblies.push(name.to_string());
                } else if name.ends_with(".pdb") {
                    pdbs.push(name.to_string());
                } else if name.ends_with(".dat") && name.starts_with("icudt") {
                    icu.push(name.to_string());
                } else if name == "dotnet.native.js.symbols" {
                    wasm_symbols.push(name.to_string());
                }
            }
        }
    }

    if !has_native_wasm || !has_native_js || !has_runtime_js {
        return Err(CliError::Other(format!(
            "browser-wasm publish output in {} is missing one or more required .NET runtime assets",
            output_dir.display()
        )));
    }

    assemblies.sort();
    pdbs.sort();
    icu.sort();
    wasm_symbols.sort();

    let mut config = String::new();
    config.push_str("// Auto-generated by acacia build. Do not edit.\n");
    config.push_str("export const config = {\n");
    config.push_str("  mainAssemblyName: ");
    config.push_str(&js_string_literal(main_assembly_name));
    config.push_str(",\n");
    config.push_str("  globalizationMode: \"invariant\",\n");
    config.push_str("  debugLevel: 0,\n");
    config.push_str("  resources: {\n");
    config.push_str("    wasmNative: [{ name: ");
    config.push_str(&js_string_literal(&cache_busted_resource_name(
        "dotnet.native.wasm",
        cache_token,
    )));
    config.push_str(" }],\n");
    config.push_str("    jsModuleNative: [{ name: ");
    config.push_str(&js_string_literal("dotnet.native.js"));
    config.push_str(" }],\n");
    config.push_str("    jsModuleRuntime: [{ name: ");
    config.push_str(&js_string_literal("dotnet.runtime.js"));
    config.push_str(" }],\n");
    if has_diagnostics_js {
        config.push_str("    jsModuleDiagnostics: [{ name: ");
        config.push_str(&js_string_literal("dotnet.diagnostics.js"));
        config.push_str(" }],\n");
    }
    config.push_str("    assembly: ");
    push_resource_array(&mut config, &assemblies);
    config.push_str(",\n");
    config.push_str("    pdb: ");
    push_resource_array(&mut config, &pdbs);
    config.push_str(",\n");
    if !icu.is_empty() {
        config.push_str("    icu: ");
        push_resource_array(&mut config, &icu);
        config.push_str(",\n");
    }
    if !wasm_symbols.is_empty() {
        config.push_str("    wasmSymbols: ");
        push_resource_array(&mut config, &wasm_symbols);
        config.push_str(",\n");
    }
    config.push_str("  },\n");
    config.push_str("};\n");
    std::fs::write(output_dir.join("dotnet.boot.js"), config)?;
    Ok(())
}

pub(super) fn write_web_managed_config(
    output_dir: &Path,
    assembly_name: &str,
) -> Result<(), CliError> {
    let mut config = String::new();
    config.push_str("// Auto-generated by acacia build. Do not edit.\n");
    config.push_str("export const mainAssemblyName = ");
    config.push_str(&js_string_literal(assembly_name));
    config.push_str(";\n");
    std::fs::write(output_dir.join("acacia_managed_config.js"), config)?;
    Ok(())
}

fn cache_busted_resource_name(name: &str, cache_token: Option<&str>) -> String {
    match cache_token {
        Some(token) if !token.is_empty() => format!("{name}?v={token}"),
        _ => name.to_string(),
    }
}

pub(super) fn web_cache_token_for_files(
    root: &Path,
    relative_files: &[&str],
) -> Result<String, CliError> {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut included = 0usize;
    for relative in relative_files {
        let path = root.join(relative);
        if !path.is_file() {
            continue;
        }
        included += 1;
        fnv1a_update(&mut hash, relative.as_bytes());
        fnv1a_update(&mut hash, &[0]);
        let bytes = std::fs::read(&path)?;
        fnv1a_update(&mut hash, &(bytes.len() as u64).to_le_bytes());
        fnv1a_update(&mut hash, &bytes);
    }
    fnv1a_update(&mut hash, &(included as u64).to_le_bytes());
    Ok(format!("{hash:016x}"))
}

fn fnv1a_update(hash: &mut u64, bytes: &[u8]) {
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn push_resource_array(out: &mut String, names: &[String]) {
    out.push('[');
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str("{ name: ");
        out.push_str(&js_string_literal(name));
        out.push_str(" }");
    }
    out.push(']');
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
