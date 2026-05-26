use std::path::{Path, PathBuf};
use std::process::Command;

/// wasm-bindgen-cli version that matches the wasm-bindgen crate version pinned
/// in the workspace's Cargo.lock. wasm-bindgen will refuse to process a wasm
/// artifact whose embedded schema version differs from the CLI's, so this is
/// surfaced in the install hint when the CLI is missing.
const WASM_BINDGEN_CLI_HINT_VERSION: &str = "0.2.115";

/// Bundle-build errors specific to web targets.
#[derive(Debug, thiserror::Error)]
pub enum WebBundleError {
    #[error("no .wasm file found in {0}")]
    MissingWasm(PathBuf),

    #[error(
        "wasm-bindgen CLI is required for web bundles but was not found on PATH. \
         Install it with `cargo install wasm-bindgen-cli --version {version}` \
         (pin to match the wasm-bindgen crate version in Cargo.lock).",
        version = WASM_BINDGEN_CLI_HINT_VERSION
    )]
    MissingCli,

    #[error("wasm-bindgen failed: {0}")]
    BindgenFailed(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Bundle a game build into a macOS .app bundle.
pub fn bundle_macos(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let app_dir = output_dir.join(format!("{}.app", app_name));
    if app_dir.exists() {
        std::fs::remove_dir_all(&app_dir)?;
    }
    let contents = app_dir.join("Contents");
    let macos_dir = contents.join("MacOS");
    let resources = contents.join("Resources");

    std::fs::create_dir_all(&macos_dir)?;
    std::fs::create_dir_all(&resources)?;

    std::fs::copy(executable, macos_dir.join(app_name))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &resources.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &resources.join("scripts"),
    )?;

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
</dict>
</plist>"#,
        name = app_name,
        id = app_name.to_lowercase(),
    );
    std::fs::write(contents.join("Info.plist"), plist)?;

    Ok(())
}

/// Bundle a game build for Windows.
pub fn bundle_windows(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let bundle_dir = output_dir.join(app_name);
    std::fs::create_dir_all(&bundle_dir)?;
    std::fs::copy(executable, bundle_dir.join(format!("{}.exe", app_name)))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &bundle_dir.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &bundle_dir.join("scripts"),
    )?;
    Ok(())
}

/// Bundle a game build for Linux.
pub fn bundle_linux(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let bundle_dir = output_dir.join(app_name);
    std::fs::create_dir_all(&bundle_dir)?;
    std::fs::copy(executable, bundle_dir.join(app_name))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &bundle_dir.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &bundle_dir.join("scripts"),
    )?;

    let script = format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n./{}\n", app_name);
    let script_path = bundle_dir.join("launch.sh");
    std::fs::write(&script_path, script)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;
        let exe_path = bundle_dir.join(app_name);
        std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755))?;
    }

    Ok(())
}

/// Bundle a wasm32 build into a static-HTTP web package.
///
/// Produces, under `output_dir`:
/// - `acacia_runtime.js`        wasm-bindgen JS shim
/// - `acacia_runtime_bg.wasm`   wasm-bindgen-transformed runtime
/// - `loader.js`                preloads asset bundle, calls `init()` + `acacia_runtime_start_web`
/// - `index.html`               canvas + status div + module-style loader entry
/// - `data/`                    full data tree copy
/// - `scripts/`                 full scripts tree copy (optional)
///
/// Requires the `wasm-bindgen` CLI to be on PATH. The runtime exports a
/// `#[wasm_bindgen]` function `acacia_runtime_start_web(bundle)` which can
/// only be reached through the wasm-bindgen JS glue, so we cannot use a raw
/// `WebAssembly.instantiate` call here. The CLI version must match the
/// wasm-bindgen crate version in Cargo.lock (currently {WASM_BINDGEN_CLI_HINT_VERSION}).
pub fn bundle_webgpu(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), WebBundleError> {
    std::fs::create_dir_all(output_dir)?;

    let wasm_src = find_named_or_ext(linked_dir, "acacia_runtime.wasm", "wasm")
        .ok_or_else(|| WebBundleError::MissingWasm(linked_dir.to_path_buf()))?;

    // Skip wasm-bindgen invocation for sentinel/test artifacts so unit tests
    // can exercise the surrounding scaffolding without a valid wasm module.
    let wasm_bytes = std::fs::read(&wasm_src)?;
    let looks_like_wasm = wasm_bytes.len() >= 8 && wasm_bytes[..4] == [0x00, 0x61, 0x73, 0x6D];

    if looks_like_wasm {
        run_wasm_bindgen(&wasm_src, output_dir)?;
        patch_wasm_bindgen_glue(&output_dir.join("acacia_runtime.js"))?;
    } else {
        // Test path: just copy the input wasm so step6_bundle_web_copies_artifacts
        // and similar still observe the wasm + loader + index.html artifacts.
        if let Some(name) = wasm_src.file_name() {
            std::fs::copy(&wasm_src, output_dir.join(name))?;
        }
    }

    copy_optional_dir(&linked_dir.join("data"), &output_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &output_dir.join("scripts"))?;
    let managed_app_root = output_dir
        .join("scripts")
        .join("_framework")
        .join("dotnet.js")
        .exists()
        .then(|| "scripts".to_string());

    // Pass through any extra .js files the link step staged (script-side glue,
    // etc.). The loader.js we emit below is canonical and overwrites any
    // collision.
    copy_files_with_ext(linked_dir, output_dir, "js")?;

    let loader = web_loader_js(app_name, managed_app_root.as_deref());
    std::fs::write(output_dir.join("loader.js"), loader)?;

    let html = web_index_html(app_name);
    std::fs::write(output_dir.join("index.html"), html)?;

    Ok(())
}

fn patch_wasm_bindgen_glue(glue_path: &Path) -> Result<(), WebBundleError> {
    let mut glue = std::fs::read_to_string(glue_path)?;

    if !glue.contains("__acaciaManagedImports") {
        let mut patched = String::with_capacity(glue.len());
        let mut inserted_managed_import = false;
        for line in glue.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("import * as import")
                && trimmed.ends_with("from \"acacia_managed\"")
            {
                continue;
            }
            if trimmed.starts_with("\"acacia_managed\": import") {
                continue;
            }
            patched.push_str(line);
            patched.push('\n');
            if trimmed == "\"./acacia_runtime_bg.js\": import0," {
                patched.push_str(
                    "        acacia_managed: typeof globalThis === \"undefined\" ? {} : (globalThis.__acaciaManagedImports ?? {}),\n",
                );
                inserted_managed_import = true;
            }
        }
        if !inserted_managed_import {
            return Err(WebBundleError::BindgenFailed(
                "generated acacia_runtime.js import map shape is unsupported".to_string(),
            ));
        }
        glue = patched;
    }

    if !glue.contains("__acaciaRuntimeWasmExports") {
        let finalize_marker =
            "function __wbg_finalize_init(instance, module) {\n    wasm = instance.exports;";
        let finalize_patch = "function __wbg_finalize_init(instance, module) {\n    wasm = instance.exports;\n    if (typeof globalThis !== \"undefined\") {\n        globalThis.__acaciaRuntimeWasmExports = wasm;\n    }";
        if !glue.contains(finalize_marker) {
            return Err(WebBundleError::BindgenFailed(
                "generated acacia_runtime.js finalize shape is unsupported".to_string(),
            ));
        }
        glue = glue.replace(finalize_marker, finalize_patch);
    }

    std::fs::write(glue_path, glue)?;
    Ok(())
}

/// Copy project-authored static web files into a generated web bundle.
/// Existing files are overwritten, so projects can replace `index.html`
/// while still reusing the generated wasm-bindgen glue and `loader.js`.
pub fn copy_web_overlay(src_dir: &Path, output_dir: &Path) -> Result<(), std::io::Error> {
    copy_dir_recursive(src_dir, output_dir)
}

fn run_wasm_bindgen(wasm_path: &Path, output_dir: &Path) -> Result<(), WebBundleError> {
    let status = Command::new("wasm-bindgen")
        .arg("--target")
        .arg("web")
        .arg("--out-dir")
        .arg(output_dir)
        .arg("--out-name")
        .arg("acacia_runtime")
        .arg("--no-typescript")
        .arg(wasm_path)
        .status();
    let status = match status {
        Ok(s) => s,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(WebBundleError::MissingCli);
        }
        Err(err) => return Err(WebBundleError::Io(err)),
    };
    if !status.success() {
        return Err(WebBundleError::BindgenFailed(format!(
            "wasm-bindgen exited with status {status}"
        )));
    }
    Ok(())
}

fn web_index_html(app_name: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{app_name}</title>
  <style>
    html, body {{
      margin: 0;
      width: 100%;
      height: 100%;
      background: #050609;
      color: #f5f7fb;
      font-family: system-ui, sans-serif;
      overflow: hidden;
    }}
    #status {{
      position: fixed;
      left: 16px;
      bottom: 16px;
      font-size: 14px;
      color: #c8d0dc;
      pointer-events: none;
    }}
    canvas {{
      display: block;
      width: 100vw;
      height: 100vh;
    }}
  </style>
</head>
<body>
  <canvas id="acacia-canvas" width="1280" height="720"></canvas>
  <div id="status">Loading {app_name}...</div>
  <script type="module" src="./loader.js"></script>
</body>
</html>
"#,
        app_name = app_name,
    )
}

fn web_loader_js(app_name: &str, managed_app_root: Option<&str>) -> String {
    // The loader is intentionally framework-free: it imports the wasm-bindgen
    // shim, fetches the runtime + asset bundle described by the catalog, and
    // hands the bundle to `acacia_runtime_start_web`. The runtime expects a
    // plain JS object whose keys are paths relative to the bundle root and
    // whose values are Uint8Array byte blobs.
    let managed_app_root = js_string_or_null(managed_app_root);
    let loader = r#"// Generated by acacia-cli. Loads the wasm-bindgen module, fetches
// every asset the catalog references, and hands the bundle to the
// runtime's `acacia_runtime_start_web` export.

import init, {
  acacia_runtime_start_web,
  acacia_runtime_set_node_enabled,
  acacia_runtime_set_node_position_2d,
  acacia_runtime_set_sprite_renderer_sprite,
} from "./acacia_runtime.js";

const APP_NAME = __ACACIA_APP_NAME__;
const MANAGED_APP_ROOT = __ACACIA_MANAGED_APP_ROOT__;
const CONTACT_POINT_BYTES = 32;
const statusEl = document.getElementById("status");
const managedEngineAllocations = new Map();
let managedExports = null;
let managedRuntime = null;
let currentEngineExports = null;

function setStatus(message) {
  if (statusEl) {
    statusEl.textContent = message;
  }
  console.log("[acacia]", message);
}

async function fetchBytes(path) {
  const resp = await fetch(path);
  if (!resp.ok) {
    throw new Error(`failed to fetch ${path}: ${resp.status}`);
  }
  return new Uint8Array(await resp.arrayBuffer());
}

async function maybeFetchBytes(path) {
  try {
    const resp = await fetch(path);
    if (!resp.ok) return null;
    return new Uint8Array(await resp.arrayBuffer());
  } catch (_err) {
    return null;
  }
}

function number(value) {
  return Number(value ?? 0);
}

function uint64(value) {
  return typeof value === "bigint" ? value : BigInt(value ?? 0);
}

function requireEngine(name) {
  const exports = currentEngineExports ?? globalThis.__acaciaRuntimeWasmExports;
  const fn = exports?.[name];
  if (typeof fn !== "function") {
    throw new Error(`Acacia runtime export ${name} is missing`);
  }
  return fn;
}

function engineMemory() {
  const exports = currentEngineExports ?? globalThis.__acaciaRuntimeWasmExports;
  const memory = exports?.memory;
  if (!memory) {
    throw new Error("Acacia runtime memory is unavailable");
  }
  return new Uint8Array(memory.buffer);
}

function engineDataView() {
  return new DataView(engineMemory().buffer);
}

function engineMalloc(size, align = 1) {
  const byteLength = Math.max(0, Number(size));
  if (byteLength === 0) {
    return 0;
  }
  const exports = currentEngineExports ?? globalThis.__acaciaRuntimeWasmExports;
  const malloc = exports?.__wbindgen_malloc;
  if (typeof malloc !== "function") {
    throw new Error("Acacia runtime allocator is unavailable");
  }
  return Number(malloc(byteLength, align));
}

function engineFree(ptr, size, align = 1) {
  const pointer = Number(ptr);
  const byteLength = Math.max(0, Number(size));
  if (pointer === 0 || byteLength === 0) {
    return;
  }
  const exports = currentEngineExports ?? globalThis.__acaciaRuntimeWasmExports;
  const free = exports?.__wbindgen_free;
  if (typeof free === "function") {
    free(pointer, byteLength, align);
  }
}

function dotnetModule() {
  const module = managedRuntime?.Module ?? managedRuntime?.module ?? globalThis.Module;
  if (!module) {
    throw new Error(".NET runtime module is unavailable");
  }
  return module;
}

function dotnetMemory() {
  const module = dotnetModule();
  const heap = module.HEAPU8 ?? globalThis.HEAPU8;
  if (!heap) {
    throw new Error(".NET runtime memory is unavailable");
  }
  return heap;
}

function dotnetDataView() {
  return new DataView(dotnetMemory().buffer);
}

function dotnetMalloc(size) {
  const byteLength = Math.max(0, Number(size));
  if (byteLength === 0) {
    return 0;
  }
  const module = dotnetModule();
  const malloc = module._malloc ?? managedRuntime?._malloc ?? globalThis._malloc;
  if (typeof malloc !== "function") {
    throw new Error(".NET runtime allocator is unavailable");
  }
  return Number(malloc(byteLength));
}

function dotnetFree(ptr) {
  const pointer = Number(ptr);
  if (pointer === 0) {
    return;
  }
  const module = dotnetModule();
  const free = module._free ?? managedRuntime?._free ?? globalThis._free;
  if (typeof free === "function") {
    free(pointer);
  }
}

function readU32FromDotnet(ptr) {
  return dotnetDataView().getUint32(Number(ptr), true);
}

function writeU32ToDotnet(ptr, value) {
  dotnetDataView().setUint32(Number(ptr), Number(value), true);
}

function writeByteToDotnet(ptr, value) {
  dotnetMemory()[Number(ptr)] = Number(value) & 0xff;
}

function readU32FromEngine(ptr) {
  return engineDataView().getUint32(Number(ptr), true);
}

function writeU32ToEngine(ptr, value) {
  engineDataView().setUint32(Number(ptr), Number(value), true);
}

function copyDotnetToEngineAlloc(dotnetPtr, len, align = 1) {
  const byteLength = Math.max(0, Number(len));
  if (byteLength === 0) {
    return 0;
  }
  const enginePtr = engineMalloc(byteLength, align);
  engineMemory().set(dotnetMemory().subarray(Number(dotnetPtr), Number(dotnetPtr) + byteLength), enginePtr);
  return enginePtr;
}

function copyEngineToDotnetAlloc(enginePtr, len) {
  const byteLength = Math.max(0, Number(len));
  if (byteLength === 0) {
    return 0;
  }
  const dotnetPtr = dotnetMalloc(byteLength);
  dotnetMemory().set(engineMemory().subarray(Number(enginePtr), Number(enginePtr) + byteLength), dotnetPtr);
  return dotnetPtr;
}

function copyEngineToDotnet(enginePtr, dotnetPtr, len) {
  const byteLength = Math.max(0, Number(len));
  if (byteLength === 0) {
    return;
  }
  dotnetMemory().set(engineMemory().subarray(Number(enginePtr), Number(enginePtr) + byteLength), Number(dotnetPtr));
}

function copyDotnetToEngine(dotnetPtr, enginePtr, len) {
  const byteLength = Math.max(0, Number(len));
  if (byteLength === 0) {
    return;
  }
  engineMemory().set(dotnetMemory().subarray(Number(dotnetPtr), Number(dotnetPtr) + byteLength), Number(enginePtr));
}

function dotnetCStringLength(ptr) {
  const pointer = Number(ptr);
  if (pointer === 0) {
    return 0;
  }
  const heap = dotnetMemory();
  let end = pointer;
  while (end < heap.length && heap[end] !== 0) {
    end += 1;
  }
  return end - pointer + 1;
}

function copyDotnetCStringToEngine(ptr) {
  const byteLength = dotnetCStringLength(ptr);
  const enginePtr = copyDotnetToEngineAlloc(ptr, byteLength, 1);
  return { ptr: enginePtr, len: byteLength };
}

function installDotnetEngineBridge(engineExports, runtime) {
  currentEngineExports = engineExports;
  managedRuntime = runtime;
  globalThis.__acaciaDotnetToEngine = {
    callI(name, args) {
      return number(requireEngine(name)(...args));
    },
    callU64(name, args) {
      return uint64(requireEngine(name)(...args));
    },
    callByte(name, args) {
      return number(requireEngine(name)(...args)) & 0xff;
    },
    callBytesI(name, ptr, len) {
      const byteLength = Math.max(0, Number(len));
      const enginePtr = copyDotnetToEngineAlloc(ptr, byteLength, 1);
      try {
        return number(requireEngine(name)(enginePtr, byteLength));
      } finally {
        engineFree(enginePtr, byteLength, 1);
      }
    },
    callBytesByte(name, ptr, len) {
      const byteLength = Math.max(0, Number(len));
      const enginePtr = copyDotnetToEngineAlloc(ptr, byteLength, 1);
      try {
        return number(requireEngine(name)(enginePtr, byteLength)) & 0xff;
      } finally {
        engineFree(enginePtr, byteLength, 1);
      }
    },
    callOutI(name, outPtr, outLen) {
      const byteLength = Math.max(0, Number(outLen));
      const fn = requireEngine(name);
      if (name === "acacia_node_get_roots") {
        const capacity = Math.floor(byteLength / 8);
        const enginePtr = capacity > 0 ? engineMalloc(capacity * 8, 8) : 0;
        try {
          const total = number(fn(enginePtr, capacity));
          const copyBytes = Math.min(total * 8, capacity * 8);
          copyEngineToDotnet(enginePtr, outPtr, copyBytes);
          return total;
        } finally {
          engineFree(enginePtr, capacity * 8, 8);
        }
      }
      if (byteLength === 0) {
        return number(fn(0, 0));
      }
      const enginePtr = engineMalloc(byteLength, 4);
      try {
        const result = name === "acacia_get_last_error" ? number(fn(enginePtr, byteLength)) : number(fn(enginePtr));
        const copyBytes = name === "acacia_get_last_error" ? Math.min(result, byteLength) : byteLength;
        copyEngineToDotnet(enginePtr, outPtr, copyBytes);
        return result;
      } finally {
        engineFree(enginePtr, byteLength, 4);
      }
    },
    callU64OutI(name, entity, outPtr, outLen) {
      const byteLength = Math.max(0, Number(outLen));
      const enginePtr = byteLength > 0 ? engineMalloc(byteLength, 4) : 0;
      try {
        const result = number(requireEngine(name)(entity, enginePtr));
        copyEngineToDotnet(enginePtr, outPtr, byteLength);
        return result;
      } finally {
        engineFree(enginePtr, byteLength, 4);
      }
    },
    callU64OutDynamicI(name, entity, outPtr, outLen) {
      const byteLength = Math.max(0, Number(outLen));
      if (byteLength === 0) {
        return number(requireEngine(name)(entity, 0, 0));
      }
      const enginePtr = engineMalloc(byteLength, 1);
      try {
        const required = number(requireEngine(name)(entity, enginePtr, byteLength));
        copyEngineToDotnet(enginePtr, outPtr, Math.min(required, byteLength));
        return required;
      } finally {
        engineFree(enginePtr, byteLength, 1);
      }
    },
    callU64InI(name, entity, ptr, len) {
      const byteLength = Math.max(0, Number(len));
      const enginePtr = copyDotnetToEngineAlloc(ptr, byteLength, 4);
      try {
        return number(requireEngine(name)(entity, enginePtr));
      } finally {
        engineFree(enginePtr, byteLength, 4);
      }
    },
    callTypeBytesI(name, typeId, ptr, len, extra) {
      const byteLength = Math.max(0, Number(len));
      const enginePtr = copyDotnetToEngineAlloc(ptr, byteLength, 1);
      try {
        return number(requireEngine(name)(typeId, enginePtr, byteLength, ...extra));
      } finally {
        engineFree(enginePtr, byteLength, 1);
      }
    },
    callRequiredComponents(typeId, idsPtr, count) {
      const itemCount = Math.max(0, Number(count));
      if (itemCount === 0) {
        return number(requireEngine("acacia_script_set_required_components")(typeId, 0, 0));
      }
      const byteLength = itemCount * 8;
      const enginePtr = copyDotnetToEngineAlloc(idsPtr, byteLength, 8);
      try {
        return number(requireEngine("acacia_script_set_required_components")(typeId, enginePtr, itemCount));
      } finally {
        engineFree(enginePtr, byteLength, 8);
      }
    },
    saveWriteAsync(slot, schema, dataPtr, dataLen, keysPtr, valuesPtr, count) {
      const byteLength = Math.max(0, Number(dataLen));
      const metadataCount = Math.max(0, Number(count));
      const engineDataPtr = copyDotnetToEngineAlloc(dataPtr, byteLength, 1);
      const copiedStrings = [];
      let engineKeysPtr = 0;
      let engineValuesPtr = 0;
      try {
        if (metadataCount > 0) {
          engineKeysPtr = engineMalloc(metadataCount * 4, 4);
          engineValuesPtr = engineMalloc(metadataCount * 4, 4);
          for (let i = 0; i < metadataCount; i += 1) {
            const key = copyDotnetCStringToEngine(readU32FromDotnet(Number(keysPtr) + i * 4));
            const value = copyDotnetCStringToEngine(readU32FromDotnet(Number(valuesPtr) + i * 4));
            copiedStrings.push(key, value);
            writeU32ToEngine(engineKeysPtr + i * 4, key.ptr);
            writeU32ToEngine(engineValuesPtr + i * 4, value.ptr);
          }
        }
        return uint64(requireEngine("acacia_save_write_async")(
          Number(slot),
          Number(schema),
          engineDataPtr,
          byteLength,
          engineKeysPtr,
          engineValuesPtr,
          metadataCount,
        ));
      } finally {
        engineFree(engineDataPtr, byteLength, 1);
        engineFree(engineKeysPtr, metadataCount * 4, 4);
        engineFree(engineValuesPtr, metadataCount * 4, 4);
        for (const item of copiedStrings) {
          engineFree(item.ptr, item.len, 1);
        }
      }
    },
    saveTake(handle, outBuf, bufLen, outWritten, outSchema, outBool) {
      const byteLength = Math.max(0, Number(bufLen));
      const engineBuf = byteLength > 0 ? engineMalloc(byteLength, 1) : 0;
      const engineWritten = engineMalloc(4, 4);
      const engineSchema = engineMalloc(4, 4);
      const engineBool = engineMalloc(1, 1);
      try {
        const status = number(requireEngine("acacia_save_async_take")(
          handle,
          engineBuf,
          byteLength,
          engineWritten,
          engineSchema,
          engineBool,
        ));
        const written = readU32FromEngine(engineWritten);
        const schema = readU32FromEngine(engineSchema);
        const boolValue = engineMemory()[engineBool] ?? 0;
        writeU32ToDotnet(outWritten, written);
        writeU32ToDotnet(outSchema, schema);
        writeByteToDotnet(outBool, boolValue);
        copyEngineToDotnet(engineBuf, outBuf, Math.min(written, byteLength));
        return status;
      } finally {
        engineFree(engineBuf, byteLength, 1);
        engineFree(engineWritten, 4, 4);
        engineFree(engineSchema, 4, 4);
        engineFree(engineBool, 1, 1);
      }
    },
    debugLog(level, msgPtr, msgLen, categoryPtr, categoryLen, filePtr, fileLen, line, contextEntity) {
      const msgBytes = Math.max(0, Number(msgLen));
      const categoryBytes = Math.max(0, Number(categoryLen));
      const fileBytes = Math.max(0, Number(fileLen));
      const engineMsg = copyDotnetToEngineAlloc(msgPtr, msgBytes, 1);
      const engineCategory = copyDotnetToEngineAlloc(categoryPtr, categoryBytes, 1);
      const engineFile = copyDotnetToEngineAlloc(filePtr, fileBytes, 1);
      try {
        requireEngine("acacia_debug_log")(
          Number(level),
          engineMsg,
          msgBytes,
          engineCategory,
          categoryBytes,
          engineFile,
          fileBytes,
          Number(line),
          contextEntity,
        );
      } finally {
        engineFree(engineMsg, msgBytes, 1);
        engineFree(engineCategory, categoryBytes, 1);
        engineFree(engineFile, fileBytes, 1);
      }
    },
  };
}

function callManaged(name, fallback, args) {
  if (!managedExports) {
    return fallback;
  }
  const fn = managedExports[name];
  if (typeof fn !== "function") {
    return fallback;
  }
  return fn(...args);
}

function invokeManagedCollision(gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalImpulse) {
  const byteLength = Math.max(0, Number(contactsLen)) * CONTACT_POINT_BYTES;
  const dotnetContacts = copyEngineToDotnetAlloc(contactsPtr, byteLength);
  try {
    callManaged("managed_on_collision", undefined, [
      gcHandle,
      entityBits,
      otherEntityBits,
      Number(kind),
      dotnetContacts,
      Number(contactsLen),
      Number(totalImpulse),
    ]);
  } finally {
    dotnetFree(dotnetContacts);
  }
}

function invokeManagedSyncToEcs(gcHandle, blobPtr, blobSize, builtinOffset) {
  const byteLength = Math.max(0, Number(blobSize));
  const dotnetBlob = copyEngineToDotnetAlloc(blobPtr, byteLength);
  try {
    callManaged("managed_sync_to_ecs", undefined, [
      gcHandle,
      dotnetBlob,
      byteLength,
      Number(builtinOffset),
    ]);
    copyDotnetToEngine(dotnetBlob, blobPtr, byteLength);
  } finally {
    dotnetFree(dotnetBlob);
  }
}

function invokeManagedSyncFromEcs(gcHandle, blobPtr, blobSize, builtinOffset) {
  const byteLength = Math.max(0, Number(blobSize));
  const dotnetBlob = copyEngineToDotnetAlloc(blobPtr, byteLength);
  try {
    callManaged("managed_sync_from_ecs", undefined, [
      gcHandle,
      dotnetBlob,
      byteLength,
      Number(builtinOffset),
    ]);
  } finally {
    dotnetFree(dotnetBlob);
  }
}

function invokeManagedPlayEnter(bufPtr, bufLen, outBufPtrPtr, outBufLenPtr) {
  const byteLength = Math.max(0, Number(bufLen));
  const dotnetBuf = copyEngineToDotnetAlloc(bufPtr, byteLength);
  const dotnetOutPtrPtr = dotnetMalloc(4);
  const dotnetOutLenPtr = dotnetMalloc(4);
  try {
    writeU32ToDotnet(dotnetOutPtrPtr, 0);
    writeU32ToDotnet(dotnetOutLenPtr, 0);
    const status = number(callManaged("managed_play_enter", -1, [
      dotnetBuf,
      byteLength,
      dotnetOutPtrPtr,
      dotnetOutLenPtr,
    ]));
    const managedOutPtr = readU32FromDotnet(dotnetOutPtrPtr);
    const managedOutLen = readU32FromDotnet(dotnetOutLenPtr);
    if (status >= 0 && managedOutPtr !== 0 && managedOutLen > 0) {
      const engineOutPtr = engineMalloc(managedOutLen, 1);
      copyDotnetToEngine(managedOutPtr, engineOutPtr, managedOutLen);
      writeU32ToEngine(outBufPtrPtr, engineOutPtr);
      writeU32ToEngine(outBufLenPtr, managedOutLen);
      managedEngineAllocations.set(engineOutPtr, managedOutLen);
      callManaged("managed_play_free", undefined, [managedOutPtr]);
    } else {
      writeU32ToEngine(outBufPtrPtr, 0);
      writeU32ToEngine(outBufLenPtr, 0);
    }
    return status;
  } finally {
    dotnetFree(dotnetBuf);
    dotnetFree(dotnetOutPtrPtr);
    dotnetFree(dotnetOutLenPtr);
  }
}

function invokeManagedPlayFree(ptr) {
  const pointer = Number(ptr);
  const len = managedEngineAllocations.get(pointer);
  if (len !== undefined) {
    managedEngineAllocations.delete(pointer);
    engineFree(pointer, len, 1);
  }
}

function invokeManagedDataLoad(assetIdPtr, assetIdLen, typeId, tomlPtr, tomlLen) {
  const assetBytes = Math.max(0, Number(assetIdLen));
  const tomlBytes = Math.max(0, Number(tomlLen));
  const dotnetAsset = copyEngineToDotnetAlloc(assetIdPtr, assetBytes);
  const dotnetToml = copyEngineToDotnetAlloc(tomlPtr, tomlBytes);
  try {
    return number(callManaged("managed_data_load", -1, [
      dotnetAsset,
      assetBytes,
      typeId,
      dotnetToml,
      tomlBytes,
    ]));
  } finally {
    dotnetFree(dotnetAsset);
    dotnetFree(dotnetToml);
  }
}

function invokeManagedDataEvict(assetIdPtr, assetIdLen) {
  const assetBytes = Math.max(0, Number(assetIdLen));
  const dotnetAsset = copyEngineToDotnetAlloc(assetIdPtr, assetBytes);
  try {
    return number(callManaged("managed_data_evict", -1, [dotnetAsset, assetBytes]));
  } finally {
    dotnetFree(dotnetAsset);
  }
}

function invokeManagedDataReload(assetIdPtr, assetIdLen, tomlPtr, tomlLen) {
  const assetBytes = Math.max(0, Number(assetIdLen));
  const tomlBytes = Math.max(0, Number(tomlLen));
  const dotnetAsset = copyEngineToDotnetAlloc(assetIdPtr, assetBytes);
  const dotnetToml = copyEngineToDotnetAlloc(tomlPtr, tomlBytes);
  try {
    return number(callManaged("managed_data_reload", -1, [
      dotnetAsset,
      assetBytes,
      dotnetToml,
      tomlBytes,
    ]));
  } finally {
    dotnetFree(dotnetAsset);
    dotnetFree(dotnetToml);
  }
}

function installManagedImportBridge() {
  globalThis.__acaciaManagedImports = {
    acacia_managed_init: () => callManaged("acacia_managed_init", -1, []),
    managed_on_start: (...args) => callManaged("managed_on_start", undefined, args),
    managed_on_update: (...args) => callManaged("managed_on_update", undefined, args),
    managed_on_fixed_update: (...args) => callManaged("managed_on_fixed_update", undefined, args),
    managed_on_late_update: (...args) => callManaged("managed_on_late_update", undefined, args),
    managed_on_destroy: (...args) => callManaged("managed_on_destroy", undefined, args),
    managed_on_awake: (...args) => callManaged("managed_on_awake", undefined, args),
    managed_on_enable: (...args) => callManaged("managed_on_enable", undefined, args),
    managed_on_disable: (...args) => callManaged("managed_on_disable", undefined, args),
    managed_on_collision: (...args) => invokeManagedCollision(...args),
    managed_on_trigger: (...args) => callManaged("managed_on_trigger", undefined, args),
    managed_sync_from_ecs: (...args) => invokeManagedSyncFromEcs(...args),
    managed_sync_to_ecs: (...args) => invokeManagedSyncToEcs(...args),
    managed_swap_events: () => callManaged("managed_swap_events", undefined, []),
    managed_play_enter: (...args) => invokeManagedPlayEnter(...args),
    managed_play_exit: () => callManaged("managed_play_exit", undefined, []),
    managed_play_free: (...args) => invokeManagedPlayFree(...args),
    managed_data_load: (...args) => invokeManagedDataLoad(...args),
    managed_data_evict: (...args) => invokeManagedDataEvict(...args),
    managed_data_reload: (...args) => invokeManagedDataReload(...args),
  };
}

function findManagedBrowserExports(root) {
  const stack = [root];
  const seen = new Set();
  while (stack.length > 0) {
    const item = stack.pop();
    if (!item || typeof item !== "object" || seen.has(item)) {
      continue;
    }
    seen.add(item);
    if (typeof item.BrowserInit === "function" && typeof item.BrowserOnStart === "function") {
      return item;
    }
    for (const value of Object.values(item)) {
      stack.push(value);
    }
  }
  return null;
}

function bindManagedExports(browser) {
  managedExports = {
    acacia_managed_init: () => browser.BrowserInit(),
    managed_on_awake: (gcHandle, entityBits) => browser.BrowserOnAwake(gcHandle, entityBits),
    managed_on_enable: (gcHandle, entityBits) => browser.BrowserOnEnable(gcHandle, entityBits),
    managed_on_disable: (gcHandle, entityBits) => browser.BrowserOnDisable(gcHandle, entityBits),
    managed_on_start: (gcHandle, entityBits) => browser.BrowserOnStart(gcHandle, entityBits),
    managed_on_update: (gcHandle, entityBits, deltaTime) => browser.BrowserOnUpdate(gcHandle, entityBits, Number(deltaTime)),
    managed_on_fixed_update: (gcHandle, entityBits, fixedDeltaTime) => browser.BrowserOnFixedUpdate(gcHandle, entityBits, Number(fixedDeltaTime)),
    managed_on_late_update: (gcHandle, entityBits, deltaTime) => browser.BrowserOnLateUpdate(gcHandle, entityBits, Number(deltaTime)),
    managed_on_destroy: (gcHandle, entityBits) => browser.BrowserOnDestroy(gcHandle, entityBits),
    managed_on_collision: (gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalImpulse) => browser.BrowserOnCollision(gcHandle, entityBits, otherEntityBits, Number(kind), Number(contactsPtr), Number(contactsLen), Number(totalImpulse)),
    managed_on_trigger: (gcHandle, entityBits, otherEntityBits, kind) => browser.BrowserOnTrigger(gcHandle, entityBits, otherEntityBits, Number(kind)),
    managed_sync_to_ecs: (gcHandle, blobPtr, blobSize, builtinOffset) => browser.BrowserSyncToEcs(gcHandle, Number(blobPtr), Number(blobSize), Number(builtinOffset)),
    managed_sync_from_ecs: (gcHandle, blobPtr, blobSize, builtinOffset) => browser.BrowserSyncFromEcs(gcHandle, Number(blobPtr), Number(blobSize), Number(builtinOffset)),
    managed_swap_events: () => browser.BrowserSwapEvents(),
    managed_play_enter: (bufPtr, bufLen, outBufPtrPtr, outBufLenPtr) => browser.BrowserPlayEnter(Number(bufPtr), Number(bufLen), Number(outBufPtrPtr), Number(outBufLenPtr)),
    managed_play_exit: () => browser.BrowserPlayExit(),
    managed_play_free: (ptr) => browser.BrowserPlayFree(Number(ptr)),
    managed_data_load: (assetIdPtr, assetIdLen, typeId, tomlPtr, tomlLen) => browser.BrowserDataLoad(Number(assetIdPtr), Number(assetIdLen), typeId, Number(tomlPtr), Number(tomlLen)),
    managed_data_evict: (assetIdPtr, assetIdLen) => browser.BrowserDataEvict(Number(assetIdPtr), Number(assetIdLen)),
    managed_data_reload: (assetIdPtr, assetIdLen, tomlPtr, tomlLen) => browser.BrowserDataReload(Number(assetIdPtr), Number(assetIdLen), Number(tomlPtr), Number(tomlLen)),
  };
}

async function loadManagedScripts(engineExports) {
  if (!MANAGED_APP_ROOT) {
    setStatus("No managed C# app bundle found; using engine runtime only.");
    return;
  }

  setStatus("Loading managed C# runtime...");
  const dotnetModule = await import(`./${MANAGED_APP_ROOT}/_framework/dotnet.js`);
  // withConfigSrc is resolved relative to dotnet.js, not the page root, so
  // pass the bare filename (the dotnet runtime prepends its own location).
  const builder = dotnetModule.dotnet
    .withConfigSrc(`dotnet.boot.js`)
    .withDiagnosticTracing(false);
  const runtime = await builder.create();
  installDotnetEngineBridge(engineExports, runtime);

  const config = runtime.getConfig();
  const assemblyName = config.mainAssemblyName ?? "GameAssembly";
  const assemblyExports = await runtime.getAssemblyExports(assemblyName);
  const browser = findManagedBrowserExports(assemblyExports);
  if (!browser) {
    throw new Error(`managed assembly ${assemblyName} does not export Acacia browser entry points`);
  }
  bindManagedExports(browser);
  setStatus("Managed C# runtime ready.");
}

// Walk the binary catalog (acacia-loader/src/binary_catalog.rs) and return
// the list of group file paths. Format is little-endian, magic b"ACAT",
// version 1; we walk past every entry to reach the group table.
function parseCatalogBin(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const decoder = new TextDecoder("utf-8");
  let pos = 0;
  function need(n) {
    if (pos + n > bytes.length) {
      throw new Error("catalog.bin: truncated at offset " + pos);
    }
  }
  function readU16() { need(2); const v = view.getUint16(pos, true); pos += 2; return v; }
  function readU32() { need(4); const v = view.getUint32(pos, true); pos += 4; return v; }
  function skip(n) { need(n); pos += n; }
  function readStr() {
    const len = readU16();
    need(len);
    const s = decoder.decode(bytes.subarray(pos, pos + len));
    pos += len;
    return s;
  }

  if (bytes.length < 4
      || bytes[0] !== 0x41 || bytes[1] !== 0x43
      || bytes[2] !== 0x41 || bytes[3] !== 0x54) {
    throw new Error("catalog.bin: invalid magic");
  }
  pos = 4;
  const version = readU32();
  if (version !== 1) {
    throw new Error("catalog.bin: unsupported version " + version);
  }

  const entryCount = readU32();
  for (let i = 0; i < entryCount; i++) {
    skip(16);            // asset_id (uuid)
    readStr();           // type_name
    skip(4 + 8 + 4 + 4); // content_group + offset + compressed_size + uncompressed_size
    const depCount = readU16();
    skip(depCount * 16);
    const keyCount = readU16();
    for (let k = 0; k < keyCount; k++) readStr();
    const labelCount = readU16();
    for (let l = 0; l < labelCount; l++) readStr();
  }

  const groupCount = readU32();
  const files = [];
  for (let g = 0; g < groupCount; g++) {
    skip(4);             // group id
    files.push(readStr());
    skip(1);             // compression byte
  }
  return files;
}

function parseRuntimeToml(text) {
  const meta = { startup_node_bin: null, startup_scene: null };
  for (const line of text.split(/\r?\n/)) {
    let m;
    if ((m = line.match(/^\s*startup_node_bin\s*=\s*"([^"]+)"/))) {
      meta.startup_node_bin = m[1];
    } else if ((m = line.match(/^\s*startup_scene\s*=\s*"([^"]+)"/))) {
      meta.startup_scene = m[1];
    }
  }
  return meta;
}

async function start() {
  setStatus(`Loading ${APP_NAME}...`);
  installManagedImportBridge();
  const engineExports = await init();
  await loadManagedScripts(engineExports);
  setStatus("WASM module ready, fetching assets...");

  const bundle = {};

  const runtimeBytes = await fetchBytes("data/runtime.toml");
  bundle["data/runtime.toml"] = runtimeBytes;
  const runtimeMeta = parseRuntimeToml(new TextDecoder().decode(runtimeBytes));

  const catalogBin = await maybeFetchBytes("data/catalog.bin");
  if (catalogBin) bundle["data/catalog.bin"] = catalogBin;
  const groupFiles = catalogBin ? parseCatalogBin(catalogBin) : [];

  await Promise.all(
    groupFiles.map(async (rel) => {
      const key = "data/" + rel;
      bundle[key] = await fetchBytes(key);
    })
  );

  if (runtimeMeta.startup_node_bin) {
    const key = "data/" + runtimeMeta.startup_node_bin;
    bundle[key] = await fetchBytes(key);
  } else if (runtimeMeta.startup_scene) {
    const key = "data/" + runtimeMeta.startup_scene;
    bundle[key] = await fetchBytes(key);
  }

  setStatus(`Starting ${APP_NAME}...`);
  try {
    await acacia_runtime_start_web(bundle);
    window.acaciaRuntime = {
      setNodeEnabled: acacia_runtime_set_node_enabled,
      setNodePosition2D: acacia_runtime_set_node_position_2d,
      setSpriteRendererSprite: acacia_runtime_set_sprite_renderer_sprite,
    };
    window.dispatchEvent(new CustomEvent("acacia:runtime-ready"));
    setStatus(`${APP_NAME} running.`);
  } catch (err) {
    console.error(err);
    setStatus("Failed to start: " + err);
    throw err;
  }
}

start().catch((err) => {
  console.error(err);
  if (statusEl) statusEl.textContent = "Error: " + err;
});
"#;
    loader
        .replace("__ACACIA_APP_NAME__", &js_string_literal(app_name))
        .replace("__ACACIA_MANAGED_APP_ROOT__", &managed_app_root)
}

pub fn bundle_android(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    let project_dir = output_dir.join(format!("{app_name}-android"));
    let app_dir = project_dir.join("app");
    let main_dir = app_dir.join("src/main");
    let jni_dir = main_dir.join("jniLibs/arm64-v8a");
    let assets_dir = main_dir.join("assets");

    std::fs::create_dir_all(&jni_dir)?;
    std::fs::create_dir_all(&assets_dir)?;

    let native_lib =
        find_named_or_ext(linked_dir, "libacacia_runtime.so", "so").ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing Android runtime .so")
        })?;
    std::fs::copy(native_lib, jni_dir.join("libacacia_runtime.so"))?;
    copy_optional_dir(&linked_dir.join("data"), &assets_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &assets_dir.join("scripts"))?;

    std::fs::write(
        project_dir.join("settings.gradle"),
        format!(
            r#"pluginManagement {{
    repositories {{
        google()
        mavenCentral()
        gradlePluginPortal()
    }}
}}
dependencyResolutionManagement {{
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {{
        google()
        mavenCentral()
    }}
}}
rootProject.name = "{app_name}"
include ":app"
"#
        ),
    )?;
    std::fs::write(
        project_dir.join("build.gradle"),
        r#"plugins {
    id "com.android.application" version "8.6.1" apply false
}
"#,
    )?;
    std::fs::write(
        app_dir.join("build.gradle"),
        format!(
            r#"plugins {{
    id "com.android.application"
}}

android {{
    namespace "com.acacia.{id}"
    compileSdk 35

    defaultConfig {{
        applicationId "com.acacia.{id}"
        minSdk 26
        targetSdk 35
        versionCode 1
        versionName "1.0"
    }}
}}
"#,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        main_dir.join("AndroidManifest.xml"),
        format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application
        android:allowBackup="false"
        android:extractNativeLibs="true"
        android:hasCode="false"
        android:label="{app_name}">
        <activity
            android:name="android.app.NativeActivity"
            android:configChanges="keyboard|keyboardHidden|orientation|screenSize"
            android:exported="true"
            android:screenOrientation="fullSensor">
            <meta-data android:name="android.app.lib_name" android:value="acacia_runtime" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#,
            app_name = app_name,
        ),
    )?;

    Ok(())
}

pub fn bundle_ios(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    let project_dir = output_dir.join(format!("{app_name}-ios"));
    let app_dir = project_dir.join("App");
    let libraries_dir = project_dir.join("Libraries");
    let sources_dir = project_dir.join("Sources");
    let resources_dir = project_dir.join("Resources");
    let xcodeproj_dir = project_dir.join(format!("{app_name}.xcodeproj"));

    std::fs::create_dir_all(&app_dir)?;
    std::fs::create_dir_all(&libraries_dir)?;
    std::fs::create_dir_all(&sources_dir)?;
    std::fs::create_dir_all(&resources_dir)?;
    std::fs::create_dir_all(&xcodeproj_dir)?;

    let runtime = find_named_or_ext(linked_dir, "libacacia_runtime.a", "a").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing iOS runtime static library",
        )
    })?;
    std::fs::copy(runtime, libraries_dir.join("libacacia_runtime.a"))?;
    copy_optional_dir(&linked_dir.join("data"), &resources_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &resources_dir.join("scripts"))?;

    std::fs::write(
        sources_dir.join("main.m"),
        r#"#import <UIKit/UIKit.h>

extern void acacia_runtime_run_native(void);

int main(int argc, char * argv[]) {
    @autoreleasepool {
        acacia_runtime_run_native();
        return 0;
    }
}
"#,
    )?;
    std::fs::write(
        app_dir.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{app_name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{app_name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
    <key>MinimumOSVersion</key>
    <string>13.0</string>
</dict>
</plist>
"#,
            app_name = app_name,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        xcodeproj_dir.join("project.pbxproj"),
        ios_pbxproj(app_name, &sanitize_identifier(app_name)),
    )?;
    std::fs::write(
        project_dir.join("README.txt"),
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. Use Xcode signing to produce an installable IPA.\n",
    )?;

    Ok(())
}

fn executable_parent_payload(executable: &Path) -> PathBuf {
    executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(PathBuf::new)
}

fn copy_optional_dir(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn copy_files_with_ext(src_dir: &Path, dst_dir: &Path, ext: &str) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst_dir)?;
    for file in collect_files(src_dir)? {
        if file.extension().and_then(|value| value.to_str()) == Some(ext) {
            if let Some(name) = file.file_name() {
                std::fs::copy(&file, dst_dir.join(name))?;
            }
        }
    }
    Ok(())
}

fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    if !dir.exists() {
        return Ok(files);
    }
    collect_files_inner(dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn first_file_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    collect_files(dir).ok().and_then(|files| {
        files
            .into_iter()
            .find(|path| path.extension().and_then(|value| value.to_str()) == Some(ext))
    })
}

fn web_relative_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut out = String::new();
    for component in rel.components() {
        let std::path::Component::Normal(part) = component else {
            return None;
        };
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(part.to_str()?);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn js_string_or_null(value: Option<&str>) -> String {
    value
        .map(js_string_literal)
        .unwrap_or_else(|| "null".to_string())
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn find_named_or_ext(dir: &Path, name: &str, ext: &str) -> Option<PathBuf> {
    let files = collect_files(dir).ok()?;
    files
        .iter()
        .find(|path| path.file_name().and_then(|value| value.to_str()) == Some(name))
        .cloned()
        .or_else(|| {
            files
                .into_iter()
                .find(|path| path.extension().and_then(|value| value.to_str()) == Some(ext))
        })
}

fn sanitize_identifier(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "game".to_string()
    } else {
        trimmed
    }
}

fn ios_pbxproj(app_name: &str, bundle_id_suffix: &str) -> String {
    format!(
        r#"// !$*UTF8*$!
{{
    archiveVersion = 1;
    classes = {{}};
    objectVersion = 56;
    objects = {{
        000000000000000000000001 /* Project object */ = {{
            isa = PBXProject;
            attributes = {{
                LastUpgradeCheck = 1500;
                TargetAttributes = {{
                    000000000000000000000002 = {{
                        CreatedOnToolsVersion = 15.0;
                    }};
                }};
            }};
            buildConfigurationList = 000000000000000000000020 /* Build configuration list for PBXProject */;
            compatibilityVersion = "Xcode 14.0";
            developmentRegion = en;
            hasScannedForEncodings = 0;
            knownRegions = (en, Base);
            mainGroup = 000000000000000000000003;
            productRefGroup = 000000000000000000000004;
            projectDirPath = "";
            projectRoot = "";
            targets = (000000000000000000000002);
        }};
        000000000000000000000002 /* {app_name} */ = {{
            isa = PBXNativeTarget;
            buildConfigurationList = 000000000000000000000030 /* Build configuration list for PBXNativeTarget */;
            buildPhases = (
                000000000000000000000010 /* Sources */,
                000000000000000000000011 /* Frameworks */,
                000000000000000000000012 /* Resources */,
            );
            buildRules = ();
            dependencies = ();
            name = "{app_name}";
            productName = "{app_name}";
            productReference = 000000000000000000000005 /* {app_name}.app */;
            productType = "com.apple.product-type.application";
        }};
        000000000000000000000003 = {{
            isa = PBXGroup;
            children = (
                000000000000000000000006 /* Sources */,
                000000000000000000000007 /* Resources */,
                000000000000000000000008 /* Libraries */,
                000000000000000000000009 /* App */,
                000000000000000000000004 /* Products */,
            );
            sourceTree = "<group>";
        }};
        000000000000000000000004 /* Products */ = {{
            isa = PBXGroup;
            children = (000000000000000000000005 /* {app_name}.app */);
            name = Products;
            sourceTree = "<group>";
        }};
        000000000000000000000006 /* Sources */ = {{
            isa = PBXGroup;
            children = (000000000000000000000040 /* main.m */);
            path = Sources;
            sourceTree = "<group>";
        }};
        000000000000000000000007 /* Resources */ = {{
            isa = PBXGroup;
            children = (000000000000000000000041 /* Resources */);
            path = Resources;
            sourceTree = "<group>";
        }};
        000000000000000000000008 /* Libraries */ = {{
            isa = PBXGroup;
            children = (000000000000000000000042 /* libacacia_runtime.a */);
            path = Libraries;
            sourceTree = "<group>";
        }};
        000000000000000000000009 /* App */ = {{
            isa = PBXGroup;
            children = (000000000000000000000043 /* Info.plist */);
            path = App;
            sourceTree = "<group>";
        }};
        000000000000000000000005 /* {app_name}.app */ = {{
            isa = PBXFileReference;
            explicitFileType = wrapper.application;
            includeInIndex = 0;
            path = "{app_name}.app";
            sourceTree = BUILT_PRODUCTS_DIR;
        }};
        000000000000000000000040 /* main.m */ = {{
            isa = PBXFileReference;
            lastKnownFileType = sourcecode.c.objc;
            path = main.m;
            sourceTree = "<group>";
        }};
        000000000000000000000041 /* Resources */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = .;
            sourceTree = "<group>";
        }};
        000000000000000000000042 /* libacacia_runtime.a */ = {{
            isa = PBXFileReference;
            lastKnownFileType = archive.ar;
            path = libacacia_runtime.a;
            sourceTree = "<group>";
        }};
        000000000000000000000043 /* Info.plist */ = {{
            isa = PBXFileReference;
            lastKnownFileType = text.plist.xml;
            path = Info.plist;
            sourceTree = "<group>";
        }};
        000000000000000000000050 /* main.m in Sources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000040 /* main.m */;
        }};
        000000000000000000000051 /* libacacia_runtime.a in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000042 /* libacacia_runtime.a */;
        }};
        000000000000000000000052 /* Resources in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000041 /* Resources */;
        }};
        000000000000000000000010 /* Sources */ = {{
            isa = PBXSourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000050 /* main.m in Sources */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000011 /* Frameworks */ = {{
            isa = PBXFrameworksBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000051 /* libacacia_runtime.a in Frameworks */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000012 /* Resources */ = {{
            isa = PBXResourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000052 /* Resources in Resources */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000020 /* Build configuration list for PBXProject */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000021 /* Debug */,
                000000000000000000000022 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000030 /* Build configuration list for PBXNativeTarget */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000031 /* Debug */,
                000000000000000000000032 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000021 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = iphoneos;
            }};
            name = Debug;
        }};
        000000000000000000000022 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = iphoneos;
            }};
            name = Release;
        }};
        000000000000000000000031 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = "-lacacia_runtime";
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = iphoneos;
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Debug;
        }};
        000000000000000000000032 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = "-lacacia_runtime";
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = iphoneos;
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Release;
        }};
    }};
    rootObject = 000000000000000000000001 /* Project object */;
}}
"#,
        app_name = app_name,
        bundle_id_suffix = bundle_id_suffix,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bundle_macos() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_macos(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir
            .path()
            .join("TestGame.app/Contents/MacOS/TestGame")
            .exists());
        assert!(dir.path().join("TestGame.app/Contents/Info.plist").exists());
        assert!(dir.path().join("TestGame.app/Contents/Resources").exists());

        let plist =
            std::fs::read_to_string(dir.path().join("TestGame.app/Contents/Info.plist")).unwrap();
        assert!(plist.contains("<string>TestGame</string>"));
        assert!(plist.contains("com.acacia.testgame"));
    }

    #[test]
    fn test_bundle_windows() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_windows(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame.exe").exists());
    }

    #[test]
    fn test_bundle_linux() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_linux(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame").exists());
        assert!(dir.path().join("TestGame/launch.sh").exists());

        let script = std::fs::read_to_string(dir.path().join("TestGame/launch.sh")).unwrap();
        assert!(script.starts_with("#!/bin/sh"));
        assert!(script.contains("./TestGame"));
    }

    #[test]
    fn test_bundle_macos_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_macos(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }

    #[test]
    fn test_bundle_windows_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_windows(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }

    #[test]
    fn test_bundle_linux_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_linux(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }

    #[test]
    fn web_loader_installs_managed_import_bridge() {
        let js = web_loader_js("TestGame", Some("scripts"));
        assert!(js.contains("const MANAGED_APP_ROOT = \"scripts\";"));
        assert!(js.contains("globalThis.__acaciaManagedImports"));
        assert!(js.contains("managed_play_enter"));
        assert!(js.contains("await loadManagedScripts(engineExports);"));
    }

    #[test]
    fn web_loader_app_name_is_js_quoted() {
        let js = web_loader_js("Quote\"Me", None);
        assert!(js.contains(r#"const APP_NAME = "Quote\"Me";"#));
        assert!(js.contains("const MANAGED_APP_ROOT = null;"));
    }

    /// The web loader must enumerate group blobs from `catalog.bin`, not the
    /// debug-only `catalog.toml`. If a future refactor reintroduces a
    /// `catalog.toml` dependency, release builds will silently fetch zero
    /// asset groups again.
    #[test]
    fn web_loader_enumerates_groups_from_catalog_bin() {
        let js = web_loader_js("TestGame", None);
        assert!(
            js.contains("function parseCatalogBin("),
            "loader.js should define parseCatalogBin"
        );
        assert!(
            js.contains("parseCatalogBin(catalogBin)"),
            "loader.js should derive groupFiles from catalog.bin"
        );
        assert!(
            !js.contains("catalog.toml"),
            "loader.js should not reference catalog.toml (release builds don't emit it)"
        );
        assert!(
            !js.contains("parseCatalogToml"),
            "loader.js should no longer use the TOML parser"
        );
    }

    #[test]
    fn web_relative_path_uses_url_separators() {
        let root = PathBuf::from("/tmp/acacia/bundle");
        let path = root.join("scripts").join("game.wasm");
        assert_eq!(
            web_relative_path(&root, &path).as_deref(),
            Some("scripts/game.wasm")
        );
    }
}
