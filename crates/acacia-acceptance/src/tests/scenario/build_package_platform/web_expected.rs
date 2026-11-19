pub(super) fn index(cache_token: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover, interactive-widget=resizes-content">
  <link rel="icon" href="data:,">
  <title>c11-platform-probe</title>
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
      display: block;
      width: 100%;
      height: 100%;
      outline: none;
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
  <canvas id="acacia-canvas" tabindex="0"></canvas>
  <script type="module" src="./main.js?v={cache_token}"></script>
</body>
</html>
"#
    )
}

pub(super) fn main(cache_token: &str) -> String {
    format!(
        r#"import init, {{ acacia_runtime_run_web }} from "./pkg/acacia_runtime.js?v={cache_token}";

const canvasId = "acacia-canvas";
const cacheToken = "{cache_token}";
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
  if (false) {{
    // Traces compiled on an audio pthread can leave shared interpreter state
    // referring to functions absent from another worker's Wasm table.
    dotnetBuilder.withRuntimeOptions(["--no-jiterpreter-traces-enabled"]);
  }}
  const dotnetApi = await dotnetBuilder.create();
  const exportsRoot = await dotnetApi.getAssemblyExports(managedConfig.mainAssemblyName);
  const managedBridge = await bridgeModule.installAcaciaManagedBridge(dotnetApi, exportsRoot, rust);
}}
"#
    )
}
