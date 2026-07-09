use std::path::Path;

use acacia_app::{PlayerConfig, SettingsProvider, WebCanvasResizePolicy};

use super::{
    runtime_stage::copy_payload_dir, web_boot::web_cache_token_for_files, BuildContext, CliError,
};

pub(super) fn bundle_web(
    ctx: &BuildContext,
    linked_dir: &Path,
    output_dir: &Path,
    app_name: &str,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    copy_payload_dir(&linked_dir.join("pkg"), &output_dir.join("pkg"))?;
    copy_payload_dir(&linked_dir.join("data"), &output_dir.join("data"))?;
    copy_payload_dir(&linked_dir.join("scripts"), &output_dir.join("scripts"))?;
    copy_web_public_assets(ctx, output_dir)?;
    let player_config = load_player_config(ctx)?;
    write_web_bundle_files(output_dir, app_name, &player_config)
}

pub(super) fn copy_web_public_assets(
    ctx: &BuildContext,
    output_dir: &Path,
) -> Result<(), CliError> {
    copy_payload_dir(&ctx.project_dir.join("web"), output_dir)
}

pub(super) fn write_web_bundle_files(
    output_dir: &Path,
    app_name: &str,
    player_config: &PlayerConfig,
) -> Result<(), CliError> {
    let title = html_escape(app_name);
    let canvas_id = "acacia-canvas";
    let canvas_id_json = serde_json::to_string(canvas_id)
        .map_err(|err| CliError::Other(format!("failed to encode canvas id: {err}")))?;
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
    let cache_token_json = serde_json::to_string(&cache_token)
        .map_err(|err| CliError::Other(format!("failed to encode web cache token: {err}")))?;
    let main_js_src = format!("./main.js?v={cache_token}");
    let runtime_js_src = format!("./pkg/acacia_runtime.js?v={cache_token}");

    let index = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="icon" href="data:,">
  <title>{title}</title>
  <style>
    html, body {{
      margin: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      background: #0b0f14;
    }}
    canvas {{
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
  <script type="module" src="{main_js_src}"></script>
</body>
</html>
"#
    );

    let main = format!(
        r#"import init, {{ acacia_runtime_run_web }} from "{runtime_js_src}";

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
  await acacia_runtime_run_web(canvasId, "data/", "scripts/");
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
  const adapter = await gpu.requestAdapter({{ powerPreference: "high-performance" }});
  if (!adapter) {{
    throw new Error("Acacia web target requires a usable WebGPU adapter. Headless browsers may need WebGPU flags or a headed browser with WebGPU enabled.");
  }}
}}

function installDefaultManagedBridge() {{
  globalThis.__acaciaManagedHasScripts = () => false;
  globalThis.__acaciaManagedInit = () => 0;
  globalThis.__acaciaManagedOnAwake = missingManagedCallback("OnAwake");
  globalThis.__acaciaManagedBeginScriptFrame = () => {{}};
  globalThis.__acaciaManagedEndScriptFrame = () => {{}};
  globalThis.__acaciaManagedOnEnable = missingManagedCallback("OnEnable");
  globalThis.__acaciaManagedOnDisable = missingManagedCallback("OnDisable");
  globalThis.__acaciaManagedOnStart = missingManagedCallback("OnStart");
  globalThis.__acaciaManagedOnUpdate = missingManagedCallback("OnUpdate");
  globalThis.__acaciaManagedOnFixedUpdate = missingManagedCallback("OnFixedUpdate");
  globalThis.__acaciaManagedOnLateUpdate = missingManagedCallback("OnLateUpdate");
  globalThis.__acaciaManagedOnDestroy = missingManagedCallback("OnDestroy");
  globalThis.__acaciaManagedOnCollision3D = missingManagedCallback("OnCollision3D");
  globalThis.__acaciaManagedOnTrigger3D = missingManagedCallback("OnTrigger3D");
  globalThis.__acaciaManagedOnCollision2D = missingManagedCallback("OnCollision2D");
  globalThis.__acaciaManagedOnTrigger2D = missingManagedCallback("OnTrigger2D");
  globalThis.__acaciaManagedSyncFromEcs = missingManagedCallback("SyncFromEcs");
  globalThis.__acaciaManagedSyncToEcs = missingManagedCallback("SyncToEcs");
  globalThis.__acaciaManagedSwapEvents = missingManagedCallback("SwapEvents");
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
  const dotnetApi = await dotnetModule.dotnet
    .withConfigSrc(dotnetBootConfigUrl)
    .withMainAssembly(managedConfig.mainAssemblyName)
    .create();
  const exportsRoot = await dotnetApi.getAssemblyExports(managedConfig.mainAssemblyName);
  bridgeModule.installAcaciaManagedBridge(dotnetApi, exportsRoot, rust);
}}
"#
    );

    std::fs::write(output_dir.join("index.html"), index)?;
    std::fs::write(output_dir.join("main.js"), main)?;
    Ok(())
}

fn load_player_config(ctx: &BuildContext) -> Result<PlayerConfig, CliError> {
    let path = ctx.project_dir.join("ProjectSettings/player.acaciadata");
    if !path.exists() {
        return Ok(PlayerConfig::default());
    }

    let text = std::fs::read_to_string(&path)?;
    let table = text.parse::<toml::Table>().map_err(|err| {
        CliError::Other(format!(
            "failed to parse player settings {}: {err}",
            path.display()
        ))
    })?;
    PlayerConfig::from_toml_table(&table).map_err(|err| {
        CliError::Other(format!(
            "failed to load player settings {}: {err}",
            path.display()
        ))
    })
}

fn web_canvas_attributes(config: &PlayerConfig) -> String {
    match config.web_canvas_resize_policy {
        WebCanvasResizePolicy::Browser => String::new(),
        WebCanvasResizePolicy::Project | WebCanvasResizePolicy::Manual => format!(
            " width=\"{}\" height=\"{}\"",
            config.default_width.max(1),
            config.default_height.max(1)
        ),
    }
}

fn web_canvas_css(config: &PlayerConfig) -> String {
    match config.web_canvas_resize_policy {
        WebCanvasResizePolicy::Browser => {
            "      display: block;\n      width: 100vw;\n      height: 100vh;\n      outline: none;"
                .to_string()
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
