use std::path::{Component, Path};

use acacia_app::{PlayerSettings, SettingsProvider, WebCanvasResizePolicy};
use acacia_fs::{WalkOptions, walk_files};
use serde::Serialize;

use super::{BuildContext, BuildError, runtime_stage::copy_payload_dir, web_boot::web_cache_token_for_files};

pub const WEB_ASSET_MANIFEST_VERSION: u32 = 0;
const WEB_ASSET_MANIFEST_FILE: &str = "asset-manifest.json";
const WEB_WORKLET_HEADERS: &str =
    "/*\n  Cross-Origin-Opener-Policy: same-origin\n  Cross-Origin-Embedder-Policy: require-corp\n";

#[derive(Serialize)]
#[cfg_attr(test, derive(Debug, serde::Deserialize, PartialEq))]
pub(super) struct WebAssetManifest {
    pub(super) schema: String,
    pub(super) version: u32,
    pub(super) files: Vec<WebAssetManifestEntry>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(Debug, serde::Deserialize, PartialEq))]
pub(super) struct WebAssetManifestEntry {
    pub(super) path: String,
    pub(super) byte_length: u64,
    pub(super) digest: String,
}

pub(super) fn bundle_web(
    ctx: &BuildContext,
    linked_dir: &Path,
    output_dir: &Path,
    app_name: &str,
) -> Result<(), BuildError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    copy_payload_dir(&linked_dir.join("pkg"), &output_dir.join("pkg"))?;
    copy_payload_dir(&linked_dir.join("data"), &output_dir.join("data"))?;
    copy_payload_dir(&linked_dir.join("scripts"), &output_dir.join("scripts"))?;
    copy_web_public_assets(ctx, output_dir)?;
    let player_config = load_player_config(ctx)?;
    write_web_bundle_files(
        output_dir,
        app_name,
        &player_config,
        ctx.uses_audio_worklet(),
        ctx.test_host.is_some(),
    )?;
    // The manifest binds every other bundle file's length and digest, so it can
    // only be written after the bundle is complete.
    write_web_asset_manifest(output_dir)
}

pub(super) fn write_web_asset_manifest(output_dir: &Path) -> Result<(), BuildError> {
    let manifest_path = output_dir.join(WEB_ASSET_MANIFEST_FILE);
    let mut files = Vec::new();
    for path in
        walk_files(output_dir, WalkOptions::default()).map_err(|source| crate::error::WebBuildError::WalkWebBundle {
            dir: output_dir.to_path_buf(),
            source,
        })?
    {
        if path == manifest_path {
            continue;
        }
        let relative =
            path.strip_prefix(output_dir)
                .map_err(|source| crate::error::WebBuildError::WebBundleRelativePath {
                    path: path.clone(),
                    dir: output_dir.to_path_buf(),
                    source,
                })?;
        let mut components = Vec::new();
        for component in relative.components() {
            let Component::Normal(component) = component else {
                return Err(crate::error::WebBuildError::EncodeWebBundleRelativePath {
                    path: relative.to_path_buf(),
                }
                .into());
            };
            components.push(
                component
                    .to_str()
                    .ok_or_else(|| crate::error::WebBuildError::NonUtf8WebBundlePath {
                        path: relative.to_path_buf(),
                    })?,
            );
        }
        let relative_path = components.join("/");
        let byte_length = std::fs::metadata(&path)
            .map_err(|source| crate::error::WebBuildError::ReadWebBundleMetadata {
                path: path.clone(),
                source,
            })?
            .len();
        let digest =
            acacia_asset::hash_file(&path).map_err(|source| crate::error::WebBuildError::HashWebBundleFile {
                path: path.clone(),
                source,
            })?;
        files.push(WebAssetManifestEntry {
            path: relative_path,
            byte_length,
            digest: format!("sha256:{digest}"),
        });
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    let manifest = WebAssetManifest {
        schema: "acacia-web-asset-manifest".to_string(),
        version: WEB_ASSET_MANIFEST_VERSION,
        files,
    };
    let bytes = serde_json::to_vec(&manifest).map_err(crate::error::WebBuildError::EncodeWebAssetManifest)?;
    std::fs::write(&manifest_path, bytes).map_err(|source| {
        crate::error::WebBuildError::WriteWebAssetManifest {
            path: manifest_path,
            source,
        }
        .into()
    })
}

pub(super) fn copy_web_public_assets(ctx: &BuildContext, output_dir: &Path) -> Result<(), BuildError> {
    copy_payload_dir(&ctx.project_dir.join("web"), output_dir)
}

pub(super) fn write_web_bundle_files(
    output_dir: &Path,
    app_name: &str,
    player_config: &PlayerSettings,
    audio_web_worklet: bool,
    project_tests: bool,
) -> Result<(), BuildError> {
    let title = html_escape(app_name);
    let canvas_id = "acacia-canvas";
    let canvas_id_json =
        serde_json::to_string(canvas_id).map_err(|source| crate::error::WebBuildError::EncodeWebIndexJson {
            field: "canvas id",
            source,
        })?;
    let canvas_attrs = web_canvas_attributes(player_config);
    let canvas_css = web_canvas_css(player_config);
    let cache_token = web_cache_token_for_files(
        output_dir,
        &[
            "pkg/acacia_runtime.js",
            "pkg/acacia_runtime_bg.wasm",
            "scripts/dotnet.js",
            "scripts/dotnet.boot.js",
            "scripts/dotnet.native.js",
            "scripts/dotnet.native.wasm",
            "scripts/dotnet.runtime.js",
            "scripts/acacia_web_bridge.js",
            "scripts/acacia_managed_config.js",
        ],
    )?;
    let cache_token_json =
        serde_json::to_string(&cache_token).map_err(|source| crate::error::WebBuildError::EncodeWebIndexJson {
            field: "web cache token",
            source,
        })?;
    let main_js_src = format!("./main.js?v={cache_token}");
    let runtime_js_src = format!("./pkg/acacia_runtime.js?v={cache_token}");
    let boot_script = if audio_web_worklet {
        let main_js_src_json =
            serde_json::to_string(&main_js_src).map_err(|source| crate::error::WebBuildError::EncodeWebIndexJson {
                field: "main.js URL",
                source,
            })?;
        format!(
            r#"<script type="module">
    if (!globalThis.crossOriginIsolated) {{
      const message = document.createElement("pre");
      message.id = "acacia-error";
      message.textContent = "Audio web worklets require hosting with Cross-Origin-Opener-Policy: same-origin and Cross-Origin-Embedder-Policy: require-corp.";
      document.getElementById("acacia-canvas").replaceWith(message);
    }} else {{
      await import({main_js_src_json});
    }}
  </script>"#
        )
    } else {
        format!(r#"<script type="module" src="{main_js_src}"></script>"#)
    };

    let index = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover, interactive-widget=resizes-content">
  <link rel="icon" href="data:,">
  <title>{title}</title>
  <style>
    html, body {{
      margin: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      overscroll-behavior: none;
      background: #0b0f14;
    }}
    body {{
      position: fixed;
      inset: 0;
    }}
    canvas {{
      touch-action: none;
      user-select: none;
      -webkit-user-select: none;
{canvas_css}
    }}
    pre#acacia-error {{
      position: fixed;
      inset: 16px;
      margin: 0;
      padding: 16px;
      overflow: auto;
      color: #ffd7d7;
      background: #2a1010;
      border: 1px solid #7c2d2d;
      font: 13px/1.4 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      white-space: pre-wrap;
    }}
  </style>
</head>
<body>
  <canvas id="{canvas_id}" tabindex="0"{canvas_attrs}></canvas>
  {boot_script}
</body>
</html>
"#
    );

    let (runtime_entry, start_runtime, install_tests) = if project_tests {
        (
            "WebTestWorker",
            "const worker = new WebTestWorker(canvasId, \"data/\", \"scripts/\");\n  globalThis.__acaciaTestExchange = request => worker.exchange(request);",
            "\n  const dispatch = managedBridge.testDispatcher;\n  if (typeof dispatch !== \"function\") throw new Error(\"managed Player test dispatcher is missing\");\n  globalThis.__acaciaManagedDispatchTests = request => dispatch(request);",
        )
    } else {
        (
            "acacia_runtime_run_web",
            "await acacia_runtime_run_web(canvasId, \"data/\", \"scripts/\");",
            "",
        )
    };
    let install_audio = if audio_web_worklet {
        "\n  bridgeModule.installAcaciaAudioProducerHost(dotnetApi.Module ?? dotnetApi.module);"
    } else {
        ""
    };
    let main = format!(
        r#"import init, {{ {runtime_entry} }} from "{runtime_js_src}";

const canvasId = {canvas_id_json};
const cacheToken = {cache_token_json};
const dotnetBootConfigUrl = new URL("./scripts/dotnet.boot.js", import.meta.url).toString();
const dotnetBootConfigProbeUrl = `${{dotnetBootConfigUrl}}?v=${{cacheToken}}`;

installAcaciaErrorHandlers();

try {{
  await ensureWebGpuAvailable();
  installDefaultManagedBridge();
  const rust = await init({{ module_or_path: new URL(`./pkg/acacia_runtime_bg.wasm?v=${{cacheToken}}`, import.meta.url) }});
  await installManagedScriptsIfPresent(rust);
  {start_runtime}
}} catch (error) {{
  console.error(error);
  showAcaciaError(error);
}}

function installAcaciaErrorHandlers() {{
  globalThis.__acaciaShowError = showAcaciaError;
  globalThis.addEventListener?.("error", (event) => {{
    showAcaciaError(event.error ?? event.message ?? "unknown browser error");
  }});
  globalThis.addEventListener?.("unhandledrejection", (event) => {{
    showAcaciaError(event.reason ?? "unhandled browser rejection");
  }});
}}

function showAcaciaError(error) {{
  const pre = document.getElementById("acacia-error") ?? document.createElement("pre");
  pre.id = "acacia-error";
  pre.textContent = error instanceof Error ? error.stack ?? error.message : String(error);
  if (!pre.isConnected) {{
    document.body.append(pre);
  }}
}}

async function ensureWebGpuAvailable() {{
  const gpu = globalThis.navigator?.gpu;
  if (!gpu || typeof gpu.requestAdapter !== "function") {{
    throw new Error("Acacia web target requires WebGPU (navigator.gpu). Use a browser/runtime with WebGPU enabled.");
  }}
  const adapter = await gpu.requestAdapter();
  if (!adapter) {{
    throw new Error("Acacia web target requires a usable WebGPU adapter. Headless browsers may need WebGPU flags or a headed browser with WebGPU enabled.");
  }}
}}

function installDefaultManagedBridge() {{
  globalThis.__acaciaManagedHasScripts = () => false;
  globalThis.__acaciaManagedInit = () => 0;
  globalThis.__acaciaManagedDispatchPacket = missingManagedCallback("DispatchPacket");
  globalThis.__acaciaManagedDataLoad = missingManagedCallback("DataLoad");
  globalThis.__acaciaManagedDataEvict = missingManagedCallback("DataEvict");
  globalThis.__acaciaManagedDataReload = missingManagedCallback("DataReload");
  globalThis.__acaciaManagedPlayEnter = missingManagedCallback("PlayEnter");
  globalThis.__acaciaManagedPlayExit = missingManagedCallback("PlayExit");
  globalThis.__acaciaManagedPlayFree = missingManagedCallback("PlayFree");
}}

function missingManagedCallback(name) {{
  return () => {{
    throw new Error(`Acacia managed callback ${{name}} was invoked before browser scripts were installed`);
  }};
}}

async function installManagedScriptsIfPresent(rust) {{
  let probe;
  try {{
    probe = await fetch(dotnetBootConfigProbeUrl, {{ method: "HEAD", cache: "no-store" }});
  }} catch (error) {{
    throw new Error(`failed to check Acacia managed browser bundle: ${{error}}`);
  }}
  if (probe.status === 404) {{
    return;
  }}
  if (!probe.ok) {{
    throw new Error(`failed to check Acacia managed browser bundle: HTTP ${{probe.status}}`);
  }}

  const [dotnetModule, bridgeModule, managedConfig] = await Promise.all([
    import(`./scripts/dotnet.js?v=${{cacheToken}}`),
    import(`./scripts/acacia_web_bridge.js?v=${{cacheToken}}`),
    import(`./scripts/acacia_managed_config.js?v=${{cacheToken}}`),
  ]);
  bridgeModule.installAcaciaWebBridge(rust);
  const dotnetBuilder = dotnetModule.dotnet
    .withConfigSrc(dotnetBootConfigUrl)
    .withMainAssembly(managedConfig.mainAssemblyName);
  if ({audio_web_worklet}) {{
    // Traces compiled on an audio pthread can leave shared interpreter state
    // referring to functions absent from another worker's Wasm table.
    dotnetBuilder.withRuntimeOptions(["--no-jiterpreter-traces-enabled"]);
  }}
  const dotnetApi = await dotnetBuilder.create();
  const exportsRoot = await dotnetApi.getAssemblyExports(managedConfig.mainAssemblyName);
  const managedBridge = await bridgeModule.installAcaciaManagedBridge(dotnetApi, exportsRoot, rust);{install_audio}{install_tests}
}}
"#
    );

    std::fs::write(output_dir.join("index.html"), index)?;
    std::fs::write(output_dir.join("main.js"), main)?;
    if audio_web_worklet {
        std::fs::write(output_dir.join("_headers"), WEB_WORKLET_HEADERS)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/web_testing.rs"]
mod testing;

fn load_player_config(ctx: &BuildContext) -> Result<PlayerSettings, BuildError> {
    let path = ctx.project_dir.join("settings/player/player.acaciadata");
    if !path.exists() {
        return Ok(PlayerSettings::default());
    }

    let text = std::fs::read_to_string(&path)?;
    let table = toml::from_str::<acacia_binary::Table>(&text).map_err(|source| {
        crate::error::WebBuildError::ParsePlayerSettings {
            path: path.clone(),
            source,
        }
    })?;
    PlayerSettings::from_settings_table(&table)
        .map_err(|source| crate::error::WebBuildError::LoadPlayerSettings { path, source }.into())
}

fn web_canvas_attributes(config: &PlayerSettings) -> String {
    match config.web_canvas_resize_policy {
        WebCanvasResizePolicy::Browser => String::new(),
        WebCanvasResizePolicy::Project | WebCanvasResizePolicy::Manual => format!(
            " width=\"{}\" height=\"{}\"",
            config.default_width.max(1),
            config.default_height.max(1)
        ),
    }
}

fn web_canvas_css(config: &PlayerSettings) -> String {
    match config.web_canvas_resize_policy {
        WebCanvasResizePolicy::Browser => {
            "      display: block;\n      width: 100%;\n      height: 100%;\n      outline: none;".to_string()
        }
        WebCanvasResizePolicy::Project => format!(
            "      display: block;\n      width: {}px;\n      height: {}px;\n      outline: none;",
            config.default_width.max(1),
            config.default_height.max(1)
        ),
        WebCanvasResizePolicy::Manual => "      display: block;\n      outline: none;".to_string(),
    }
}

fn html_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}
