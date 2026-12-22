use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{Browser, Launch, chrome_for_testing};
use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{export_support, support};

const PUBLIC_SENTINEL_SOURCE: &str = "web/c11-public-sentinel.txt";
const PUBLIC_SENTINEL_FILE: &str = "c11-public-sentinel.txt";
const PUBLIC_SENTINEL_BYTES: &[u8] = b"c11-public-sentinel-v1\n";
const WEB_ENTRY_EXPORT: &str = "acacia_runtime_run_web";
const BROWSER_BOOT_TIMEOUT: Duration = Duration::from_secs(60);

const EXPECTED_LINKED_FILES: [&str; 6] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
    "pkg/acacia_runtime.js",
    "pkg/acacia_runtime_bg.wasm",
];

const CACHE_INPUTS: [&str; 9] = [
    "pkg/acacia_runtime.js",
    "pkg/acacia_runtime_bg.wasm",
    "scripts/dotnet.js",
    "scripts/dotnet.boot.js",
    "scripts/dotnet.native.js",
    "scripts/dotnet.native.wasm",
    "scripts/dotnet.runtime.js",
    "scripts/acacia_web_bridge.js",
    "scripts/acacia_managed_config.js",
];

const BROWSER_INIT_SCRIPT: &str = r#"
globalThis.__acaciaErrors = [];
globalThis.__acaciaConsole = [];
globalThis.__acaciaWebGpu = {
  configured: 0,
  acquired: 0,
  submits: 0,
  canvasId: null
};

globalThis.addEventListener("error", (event) => {
  globalThis.__acaciaErrors.push(String(event.message ?? event.error ?? "window error"));
});
globalThis.addEventListener("unhandledrejection", (event) => {
  globalThis.__acaciaErrors.push(String(event.reason ?? "unhandled rejection"));
});

for (const level of ["log", "info", "warn", "error"]) {
  const original = console[level].bind(console);
  console[level] = (...args) => {
    original(...args);
    const line = args.map((arg) => (typeof arg === "string" ? arg : String(arg))).join(" ");
    globalThis.__acaciaConsole.push(`[${level}] ${line}`);
    if (level === "error") {
      globalThis.__acaciaErrors.push(line);
    }
  };
}

if (typeof GPUCanvasContext !== "undefined") {
  const origConfigure = GPUCanvasContext.prototype.configure;
  GPUCanvasContext.prototype.configure = function(config) {
    globalThis.__acaciaWebGpu.configured += 1;
    globalThis.__acaciaWebGpu.canvasId = this.canvas?.id ?? null;
    return origConfigure.call(this, config);
  };
  const origGetCurrentTexture = GPUCanvasContext.prototype.getCurrentTexture;
  GPUCanvasContext.prototype.getCurrentTexture = function() {
    globalThis.__acaciaWebGpu.acquired += 1;
    return origGetCurrentTexture.call(this);
  };
}

if (typeof GPUQueue !== "undefined") {
  const origSubmit = GPUQueue.prototype.submit;
  GPUQueue.prototype.submit = function(commandBuffers) {
    globalThis.__acaciaWebGpu.submits += 1;
    return origSubmit.call(this, commandBuffers);
  };
}

globalThis.__acaciaSamplePngPixels = async (dataUrl, points) => {
  const img = new Image();
  await new Promise((resolve, reject) => {
    img.onload = resolve;
    img.onerror = () => reject(new Error("failed to decode screenshot PNG in browser"));
    img.src = dataUrl;
  });
  const offscreen = new OffscreenCanvas(img.naturalWidth, img.naturalHeight);
  const ctx = offscreen.getContext("2d");
  ctx.drawImage(img, 0, 0);
  return {
    width: img.naturalWidth,
    height: img.naturalHeight,
    samples: points.map(([x, y]) => Array.from(ctx.getImageData(x, y, 1, 1).data))
  };
};
"#;

#[test]
#[ignore = "exports a Web game through the shipped CLI, validates bundle contracts, and renders in Chrome"]
fn web_export_matches_contract_and_renders_frame_in_browser() {
    let workspace = support::workspace_root();
    let cargo_lock = export_support::CargoLockSnapshot::capture(&workspace);
    support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));

    let (staged, project) =
        export_support::stage_sample_2d("web-cli-export", &["acacia-window", "acacia-platform-web"]);
    let sentinel_source = project.join(PUBLIC_SENTINEL_SOURCE);
    fs::create_dir_all(sentinel_source.parent().expect("sentinel parent")).expect("create web public dir");
    fs::write(&sentinel_source, PUBLIC_SENTINEL_BYTES).expect("write web public sentinel");
    seed_locked_wasm_bindgen(&project);

    let logs_dir = staged.path().join("logs");
    fs::create_dir_all(&logs_dir).expect("create web export log directory");

    let _build_logs =
        export_support::run_acacia_build(&project, &["--target", "web", "--profile", "release"], &logs_dir);
    cargo_lock.assert_unchanged();

    let web_release = project.join("builds/client/web/release");
    let linked_dir = web_release.join("linked");
    let bundle_dir = web_release.join("bundle");

    validate_bundle_inventory_and_contents(&linked_dir, &bundle_dir);
    validate_wasm_and_js_entry(&bundle_dir);
    validate_boot_files(&bundle_dir, export_support::sample_project_name());
    validate_web_asset_manifest(&bundle_dir);

    verify_rendered_frame_in_browser(&bundle_dir, &logs_dir);
    verify_canvas_lookup_failures_in_browser(&bundle_dir, &logs_dir);
    verify_boot_failure_reaches_the_page(&bundle_dir, &logs_dir);
    cargo_lock.assert_unchanged();
}

fn seed_locked_wasm_bindgen(project: &Path) {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_WASM_BINDGEN_PATH")
            .expect("ACACIA_WASM_BINDGEN_PATH must name the pinned wasm-bindgen binary"),
    );
    let output = Command::new(&source)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("run {} --version: {error}", source.display()));
    assert!(
        output.status.success(),
        "{} --version failed: {}",
        source.display(),
        output.status
    );
    let version = String::from_utf8(output.stdout)
        .expect("UTF-8 wasm-bindgen version")
        .trim()
        .strip_prefix("wasm-bindgen ")
        .expect("`wasm-bindgen <version>` output")
        .to_owned();

    let binary_name = if cfg!(windows) {
        "wasm-bindgen.exe"
    } else {
        "wasm-bindgen"
    };
    let destination = project
        .join("caches/builds/tools/wasm-bindgen")
        .join(version)
        .join("bin")
        .join(binary_name);
    fs::create_dir_all(destination.parent().expect("wasm-bindgen cache parent"))
        .expect("create wasm-bindgen cache dir");
    fs::copy(&source, &destination)
        .unwrap_or_else(|error| panic!("seed {} -> {}: {error}", source.display(), destination.display()));
}

fn validate_bundle_inventory_and_contents(linked_dir: &Path, bundle_dir: &Path) {
    let linked_files = relative_file_set(linked_dir);
    let expected_linked: BTreeSet<String> = EXPECTED_LINKED_FILES.into_iter().map(str::to_owned).collect();
    assert_eq!(linked_files, expected_linked, "unexpected linked Web inventory");

    assert!(
        !linked_files.iter().any(|path| path.starts_with("scripts/")),
        "C#-free Web export must not stage managed boot scripts"
    );

    let bundle_files = relative_file_set(bundle_dir);
    let mut expected_bundle = expected_linked;
    expected_bundle.extend([
        "asset-manifest.json".to_owned(),
        PUBLIC_SENTINEL_FILE.to_owned(),
        "index.html".to_owned(),
        "main.js".to_owned(),
    ]);
    assert_eq!(
        bundle_files, expected_bundle,
        "unexpected exported Web bundle inventory"
    );

    for relative in EXPECTED_LINKED_FILES {
        let linked_bytes = fs::read(linked_dir.join(relative)).expect("read linked Web file");
        let bundled_bytes = fs::read(bundle_dir.join(relative)).expect("read bundled Web file");
        assert_eq!(bundled_bytes, linked_bytes, "staged bytes changed for {relative}");
    }
    assert_eq!(
        fs::read(bundle_dir.join(PUBLIC_SENTINEL_FILE)).expect("read bundled sentinel"),
        PUBLIC_SENTINEL_BYTES
    );
}

fn validate_wasm_and_js_entry(bundle_dir: &Path) {
    let wasm_bytes = fs::read(bundle_dir.join("pkg/acacia_runtime_bg.wasm")).expect("read WebAssembly binary");
    let exports = parse_wasm_function_exports(&wasm_bytes).expect("parse WebAssembly exports");
    assert!(
        exports.contains(WEB_ENTRY_EXPORT),
        "WebAssembly export section missing function `{WEB_ENTRY_EXPORT}`; exports={exports:?}"
    );

    let js_source = fs::read_to_string(bundle_dir.join("pkg/acacia_runtime.js")).expect("read wasm-bindgen JS glue");
    assert!(
        exported_function_calls_wasm_member(&js_source, WEB_ENTRY_EXPORT),
        "pkg/acacia_runtime.js missing exported function `{WEB_ENTRY_EXPORT}` calling `wasm.{WEB_ENTRY_EXPORT}`"
    );
}

fn validate_boot_files(bundle_dir: &Path, project_name: &str) {
    let (cache_token, included_count) = compute_web_cache_token(bundle_dir);
    assert_eq!(
        included_count, 2,
        "C#-free Web cache token must cover runtime JS and WASM only"
    );

    let index = fs::read_to_string(bundle_dir.join("index.html")).expect("read index.html");
    assert!(index.contains(&format!("<title>{project_name}</title>")));
    assert!(index.contains("<canvas id=\"acacia-canvas\""));
    assert!(index.contains(&format!(
        r#"<script type="module" src="./main.js?v={cache_token}"></script>"#
    )));

    let main_js = fs::read_to_string(bundle_dir.join("main.js")).expect("read main.js");
    assert!(main_js.contains(&format!(
        r#"import init, {{ {WEB_ENTRY_EXPORT} }} from "./pkg/acacia_runtime.js?v={cache_token}";"#
    )));
    assert!(main_js.contains(&format!(r#"const cacheToken = "{cache_token}";"#)));
    assert!(main_js.contains("await acacia_runtime_run_web(canvasId, \"data/\", \"scripts/\");"));
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WebAssetManifest {
    schema: String,
    version: u32,
    files: Vec<WebAssetManifestEntry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WebAssetManifestEntry {
    path: String,
    byte_length: u64,
    digest: String,
}

fn validate_web_asset_manifest(bundle_dir: &Path) {
    let manifest_bytes = fs::read(bundle_dir.join("asset-manifest.json")).expect("read asset-manifest.json");
    let manifest: WebAssetManifest = serde_json::from_slice(&manifest_bytes).expect("parse asset-manifest.json");
    assert_eq!(
        serde_json::to_vec(&manifest).expect("canonicalize manifest"),
        manifest_bytes,
        "asset-manifest.json is not canonical JSON"
    );
    assert_eq!(manifest.schema, "acacia-web-asset-manifest");
    assert_eq!(manifest.version, acacia_build::build::WEB_ASSET_MANIFEST_VERSION);

    let expected_paths: Vec<String> = relative_file_set(bundle_dir)
        .into_iter()
        .filter(|path| path != "asset-manifest.json")
        .collect();
    assert_eq!(
        manifest.files.len(),
        expected_paths.len(),
        "manifest file count mismatch"
    );

    let mut previous_path: Option<&str> = None;
    for (entry, expected_path) in manifest.files.iter().zip(&expected_paths) {
        let path = entry.path.as_str();
        assert!(
            previous_path.is_none_or(|prev| prev < path),
            "manifest entries out of sorted order"
        );
        previous_path = Some(path);
        assert_eq!(path, expected_path, "manifest path mismatch");

        let bytes = fs::read(bundle_dir.join(path)).expect("read bundle entry");
        assert_eq!(entry.byte_length, bytes.len() as u64);
        let expected_digest = format!("sha256:{}", sha256_hex(&bytes));
        assert_eq!(entry.digest, expected_digest);
    }
}

fn verify_rendered_frame_in_browser(bundle_dir: &Path, logs_dir: &Path) {
    let evidence_dir = logs_dir.join("browser");
    fs::create_dir_all(&evidence_dir).expect("create browser evidence dir");

    let chrome = chrome_for_testing().expect("pinned Chrome for Testing must be available");
    let server = WebBundleServer::start(bundle_dir, WebBundleServerOptions::default()).expect("serve the web bundle");
    let mut browser = Browser::launch(
        &chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(BROWSER_INIT_SCRIPT),
            ignore_certificate_errors: false,
            evidence: Some(&evidence_dir),
        },
    );
    browser.navigate(&server.url());

    let deadline = Instant::now() + BROWSER_BOOT_TIMEOUT;
    let state = loop {
        let state = browser.evaluate(
            r#"({
                errors: globalThis.__acaciaErrors,
                console: globalThis.__acaciaConsole,
                webgpu: globalThis.__acaciaWebGpu,
                secure: globalThis.isSecureContext,
                hasErrorBanner: document.getElementById("acacia-error")?.textContent ?? null,
                canvas: (() => {
                    const c = document.getElementById("acacia-canvas");
                    return c ? { rawHandle: c.dataset.rawHandle ?? null, width: c.width, height: c.height } : null;
                })()
            })"#,
        );
        let has_error = !state["hasErrorBanner"].is_null()
            || !state["errors"].as_array().is_some_and(Vec::is_empty)
            || !browser.errors().is_empty();
        let booted = browser
            .console()
            .iter()
            .any(|line| line.contains("loaded startup node worlds/main.bin"))
            || state["console"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|line| line.contains("loaded startup node worlds/main.bin"));
        let ready = booted
            && state["canvas"]["rawHandle"].is_string()
            && state["canvas"]["width"] == 800
            && state["canvas"]["height"] == 600
            && state["webgpu"]["configured"].as_u64().unwrap_or(0) >= 1
            && state["webgpu"]["submits"].as_u64().unwrap_or(0) >= 2;
        if has_error || ready {
            break state;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Web export render; state={state}, console={:?}, errors={:?}",
            browser.console(),
            browser.errors()
        );
        thread::sleep(Duration::from_millis(100));
    };

    assert_eq!(
        browser.errors(),
        Vec::<String>::new(),
        "browser page exceptions: {state}"
    );
    assert_eq!(state["errors"], serde_json::json!([]), "browser errors: {state}");
    assert_eq!(state["hasErrorBanner"], Value::Null, "error banner shown: {state}");
    assert!(
        state["webgpu"]["submits"].as_u64().unwrap_or(0) >= 2
            && state["webgpu"]["configured"].as_u64().unwrap_or(0) >= 1,
        "WebGPU did not render frames: {state}"
    );
    assert_eq!(
        state["canvas"],
        serde_json::json!({"rawHandle": "1", "width": 800, "height": 600}),
        "canvas was not initialized at viewport dimensions: {state}"
    );
    assert_eq!(
        state["secure"],
        Value::Bool(true),
        "expected secure COOP/COEP origin: {state}"
    );

    let console_lines = state["console"]
        .as_array()
        .expect("captured console array")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    assert!(
        console_lines
            .iter()
            .any(|line| line.contains("graphics backend: wgpu on WebGPU")),
        "missing WebGPU backend initialization log: {console_lines:#?}"
    );
    assert!(
        console_lines.iter().any(|line| line.contains(&format!(
            "starting Acacia project '{}'",
            export_support::sample_project_name()
        ))),
        "missing project boot log: {console_lines:#?}"
    );

    let screenshot_path = evidence_dir.join("rendered.png");
    browser.screenshot(&screenshot_path);
    let png_bytes = fs::read(&screenshot_path).expect("read captured browser screenshot");
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n", "screenshot must be a valid PNG");

    let data_url = format!("data:image/png;base64,{}", encode_base64(&png_bytes));
    let sample_call = format!(
        "globalThis.__acaciaSamplePngPixels({}, [[400, 300], [100, 100], [700, 100], [100, 500], [700, 500]])",
        serde_json::to_string(&data_url).expect("serialize PNG data URL")
    );
    let sampled = browser.evaluate(&sample_call);
    assert_eq!(sampled["width"], serde_json::json!(800));
    assert_eq!(sampled["height"], serde_json::json!(600));

    // `samples/sample-2d-minimal` clears its Camera2D background to (0.08, 0.10, 0.14, 1.0)
    // (~rgb(20, 25, 36)), whereas unrendered HTML body background `#0b0f14` is rgb(11, 15, 20).
    let pixels = sampled["samples"].as_array().expect("sampled RGBA pixels");
    assert_eq!(pixels.len(), 5);
    for pixel in pixels {
        let rgba = pixel.as_array().expect("RGBA channel array");
        let r = rgba[0].as_i64().expect("red");
        let g = rgba[1].as_i64().expect("green");
        let b = rgba[2].as_i64().expect("blue");
        let a = rgba[3].as_i64().expect("alpha");
        assert_eq!(a, 255, "expected opaque rendered canvas pixel, got {rgba:?}");
        assert!(
            (r - 20).abs() <= 3 && (g - 25).abs() <= 3 && (b - 36).abs() <= 3,
            "canvas pixel {rgba:?} did not match sample-2d-minimal Camera2D clear rgb(20, 25, 36)"
        );
    }
}

/// Calls the exported web entry from a booted page with `canvas_id` and
/// returns the string it rejects with, or null when the entry resolved.
fn run_web_entry_error(browser: &mut Browser, canvas_id: &str) -> Value {
    let call = format!(
        r#"(async () => {{
            const token = new URL(document.querySelector('script[src^="./main.js"]').src).searchParams.get("v");
            const runtime = await import(`./pkg/acacia_runtime.js?v=${{token}}`);
            try {{
                await runtime.{WEB_ENTRY_EXPORT}({id}, "data/", "scripts/");
                return null;
            }} catch (error) {{
                return String(error);
            }}
        }})()"#,
        id = serde_json::to_string(canvas_id).expect("serialize canvas id"),
    );
    browser.evaluate(&call)
}

fn launch_browser(evidence_dir: &Path) -> Browser {
    let chrome = chrome_for_testing().expect("pinned Chrome for Testing must be available");
    Browser::launch(
        &chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(BROWSER_INIT_SCRIPT),
            ignore_certificate_errors: false,
            evidence: Some(evidence_dir),
        },
    )
}

/// The web entry must reject a blank id, an id that names no element and an id
/// that names an element that is not a canvas, each with the error the page
/// can read, before it touches the DOM further.
fn verify_canvas_lookup_failures_in_browser(bundle_dir: &Path, logs_dir: &Path) {
    let evidence_dir = logs_dir.join("browser-canvas-lookup");
    fs::create_dir_all(&evidence_dir).expect("create canvas lookup evidence dir");
    let server = WebBundleServer::start(bundle_dir, WebBundleServerOptions::default()).expect("serve the web bundle");
    let mut browser = launch_browser(&evidence_dir);
    browser.navigate(&server.url());
    browser.wait_for(
        r#"document.getElementById("acacia-canvas")?.dataset.rawHandle !== undefined"#,
        BROWSER_BOOT_TIMEOUT,
    );
    browser.evaluate(
        r#"(() => {
            const element = document.createElement("div");
            element.id = "not-a-canvas";
            document.body.append(element);
            return true;
        })()"#,
    );

    assert_eq!(
        run_web_entry_error(&mut browser, "  "),
        Value::String("canvas id is empty".to_owned())
    );
    assert_eq!(
        run_web_entry_error(&mut browser, ""),
        Value::String("canvas id is empty".to_owned())
    );
    assert_eq!(
        run_web_entry_error(&mut browser, "missing-canvas"),
        Value::String("canvas element 'missing-canvas' was not found".to_owned())
    );
    assert_eq!(
        run_web_entry_error(&mut browser, "not-a-canvas"),
        Value::String("element 'not-a-canvas' is not a canvas".to_owned())
    );
}

/// A startup world that cannot be read fails the boot after the app is built.
/// The failure must reach the page as its error banner, and no frame renders.
fn verify_boot_failure_reaches_the_page(bundle_dir: &Path, logs_dir: &Path) {
    let broken_dir = logs_dir.join("broken-bundle");
    for relative in relative_file_set(bundle_dir) {
        let destination = broken_dir.join(&relative);
        fs::create_dir_all(destination.parent().expect("bundle file parent")).expect("create broken bundle dir");
        fs::copy(bundle_dir.join(&relative), &destination).expect("copy bundle file");
    }
    fs::write(broken_dir.join("data/worlds/main.bin"), b"not-a-node-binary").expect("corrupt startup world");

    let evidence_dir = logs_dir.join("browser-boot-failure");
    fs::create_dir_all(&evidence_dir).expect("create boot failure evidence dir");
    let server =
        WebBundleServer::start(&broken_dir, WebBundleServerOptions::default()).expect("serve the broken web bundle");
    let mut browser = launch_browser(&evidence_dir);
    browser.navigate(&server.url());
    browser.wait_for(
        r#"document.getElementById("acacia-error") !== null"#,
        BROWSER_BOOT_TIMEOUT,
    );

    let state = browser.evaluate(
        r#"({
            banner: document.getElementById("acacia-error").textContent,
            console: globalThis.__acaciaConsole,
            submits: globalThis.__acaciaWebGpu.submits
        })"#,
    );
    let banner = state["banner"].as_str().expect("error banner text");
    assert!(!banner.trim().is_empty(), "boot failure banner is empty: {state}");
    assert!(
        !banner.contains("application shutdown also failed"),
        "boot failure left the app unable to shut down: {banner}"
    );
    let console_lines = state["console"].as_array().expect("captured console array");
    assert!(
        !console_lines
            .iter()
            .filter_map(Value::as_str)
            .any(|line| line.contains("loaded startup node")),
        "the corrupt startup world must not load: {state}"
    );
    assert_eq!(
        state["submits"],
        serde_json::json!(0),
        "a failed boot rendered a frame: {state}"
    );
}

fn compute_web_cache_token(bundle_dir: &Path) -> (String, usize) {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = FNV_OFFSET_BASIS;
    let mix = |hash: &mut u64, bytes: &[u8]| {
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(FNV_PRIME);
        }
    };

    let mut included = 0_usize;
    for relative in CACHE_INPUTS {
        let path = bundle_dir.join(relative);
        if !path.is_file() {
            continue;
        }
        included += 1;
        let bytes = fs::read(&path).expect("read Web cache token input");
        mix(&mut hash, relative.as_bytes());
        mix(&mut hash, &[0]);
        mix(&mut hash, &(bytes.len() as u64).to_le_bytes());
        mix(&mut hash, &bytes);
    }
    mix(&mut hash, &(included as u64).to_le_bytes());
    (format!("{hash:016x}"), included)
}

fn exported_function_calls_wasm_member(js_source: &str, name: &str) -> bool {
    let prefix = format!("export function {name}(");
    let Some(start) = js_source.find(&prefix) else {
        return false;
    };
    let Some(open_offset) = js_source[start..].find('{') else {
        return false;
    };
    let mut depth = 0_usize;
    let body_start = start + open_offset;
    for (offset, byte) in js_source[body_start..].bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let body = &js_source[body_start..=body_start + offset];
                    return body.contains(&format!("wasm.{name}("));
                }
            }
            _ => {}
        }
    }
    false
}

fn parse_wasm_function_exports(bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    let mut cursor = 0_usize;
    let take = |cursor: &mut usize, len: usize| -> Result<&[u8], String> {
        let end = cursor.checked_add(len).ok_or("WASM length overflow")?;
        if end > bytes.len() {
            return Err("truncated WASM binary".to_owned());
        }
        let slice = &bytes[*cursor..end];
        *cursor = end;
        Ok(slice)
    };
    let var_u32 = |cursor: &mut usize| -> Result<u32, String> {
        let mut value = 0_u32;
        for shift in (0..35).step_by(7) {
            let byte = take(cursor, 1)?[0];
            value |= u32::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("varuint32 overflow".to_owned())
    };

    if take(&mut cursor, 4)? != b"\0asm" || take(&mut cursor, 4)? != [1, 0, 0, 0] {
        return Err("invalid WASM header".to_owned());
    }
    let mut exports = BTreeSet::new();
    while cursor < bytes.len() {
        let section_id = take(&mut cursor, 1)?[0];
        let section_len = var_u32(&mut cursor)? as usize;
        let section_end = cursor + section_len;
        if section_end > bytes.len() {
            return Err("truncated WASM section".to_owned());
        }
        if section_id == 7 {
            let count = var_u32(&mut cursor)?;
            for _ in 0..count {
                let name_len = var_u32(&mut cursor)? as usize;
                let name = std::str::from_utf8(take(&mut cursor, name_len)?).map_err(|_| "non-UTF-8 export")?;
                let kind = take(&mut cursor, 1)?[0];
                let _index = var_u32(&mut cursor)?;
                if kind == 0 {
                    exports.insert(name.to_owned());
                }
            }
        }
        cursor = section_end;
    }
    Ok(exports)
}

fn relative_file_set(root: &Path) -> BTreeSet<String> {
    fn walk(base: &Path, dir: &Path, files: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display())) {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if entry.file_type().expect("entry type").is_dir() {
                walk(base, &path, files);
            } else {
                let relative = path
                    .strip_prefix(base)
                    .expect("relative to root")
                    .to_string_lossy()
                    .replace('\\', "/");
                files.insert(relative);
            }
        }
    }
    let mut files = BTreeSet::new();
    walk(root, root, &mut files);
    files
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        encoded.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        encoded.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    encoded
}
