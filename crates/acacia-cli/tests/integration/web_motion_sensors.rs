use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{Browser, Launch, chrome_for_testing};
use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};
use serde_json::{Value, json};

use super::{export_support, support};

const BROWSER_BOOT_TIMEOUT: Duration = Duration::from_secs(30);

const MOTION_PROBE_CS: &str = r#"using System;
using System.Globalization;
using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Input;

public partial class MotionProbe : AcaciaScript, IUpdate
{
    private uint _frames;
    private string _lastSummary = "";
    private bool _loggedReading;

    public void Update()
    {
        _frames++;
        if (_frames == 2)
        {
            Input.MotionSensorsEnabled = true;
        }
        if (Keyboard.Current.StartedThisFrame(Key.KeyD))
        {
            Input.MotionSensorsEnabled = false;
        }
        bool enabled = Input.MotionSensorsEnabled;
        MotionSensorPermission perm = Input.MotionSensorPermission;
        bool hasGyro = false;
        bool hasAccel = false;
        bool hasAtt = false;
        Vector3 gyro = Vector3.Zero;
        Vector3 accel = Vector3.Zero;
        Quaternion att = Quaternion.Identity;
        foreach (var device in Input.Devices)
        {
            if (GyroscopeDevice.TryOf(device, out var g))
            {
                hasGyro = true;
                gyro = g.AngularVelocity;
            }
            if (AccelerometerDevice.TryOf(device, out var a))
            {
                hasAccel = true;
                accel = a.Acceleration;
            }
            if (AttitudeSensorDevice.TryOf(device, out var o))
            {
                hasAtt = true;
                att = o.Attitude;
            }
        }
        bool hasReading = hasAccel && accel.Length() > 1.0f;
        string summary = string.Format(
            CultureInfo.InvariantCulture,
            "enabled={0} perm={1} gyro={2} accel={3} att={4}",
            enabled ? "true" : "false",
            perm,
            hasGyro ? "true" : "false",
            hasAccel ? "true" : "false",
            hasAtt ? "true" : "false"
        );
        if (summary != _lastSummary || (hasReading && !_loggedReading) || _frames == 10 || _frames == 60)
        {
            _lastSummary = summary;
            if (hasReading)
            {
                _loggedReading = true;
            }
            Console.WriteLine(string.Format(
                CultureInfo.InvariantCulture,
                "web_motion_probe frame={0} {1} "
                + "accel_val={2:F2},{3:F2},{4:F2} "
                + "gyro_val={5:F2},{6:F2},{7:F2} "
                + "att_val={8:F2},{9:F2},{10:F2},{11:F2}",
                _frames,
                summary,
                accel.X,
                accel.Y,
                accel.Z,
                gyro.X,
                gyro.Y,
                gyro.Z,
                att.X,
                att.Y,
                att.Z,
                att.W
            ));
        }
    }
}
"#;

const BROWSER_CAPTURE_SCRIPT: &str = r#"
globalThis.__acaciaErrors = [];
globalThis.__acaciaConsole = [];
globalThis.__acaciaMotionListeners = { devicemotion: 0, deviceorientation: 0 };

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

{
  const origAdd = EventTarget.prototype.addEventListener;
  const origRemove = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function(type, listener, options) {
    if (this === window && (type === "devicemotion" || type === "deviceorientation")) {
      globalThis.__acaciaMotionListeners[type] += 1;
    }
    return origAdd.call(this, type, listener, options);
  };
  EventTarget.prototype.removeEventListener = function(type, listener, options) {
    if (this === window && (type === "devicemotion" || type === "deviceorientation")) {
      globalThis.__acaciaMotionListeners[type] = Math.max(0, globalThis.__acaciaMotionListeners[type] - 1);
    }
    return origRemove.call(this, type, listener, options);
  };
}
"#;

const DISABLE_PROMPT_API_SCRIPT: &str = r#"
for (const name of ["DeviceMotionEvent", "DeviceOrientationEvent"]) {
  const ctor = globalThis[name];
  if (ctor && typeof ctor.requestPermission === "function") {
    try {
      delete ctor.requestPermission;
    } catch (_) {}
    if (typeof ctor.requestPermission === "function") {
      Object.defineProperty(ctor, "requestPermission", { value: undefined, configurable: true });
    }
  }
}
"#;

const GRANT_PROMPT_MOCK_SCRIPT: &str = r#"
globalThis.__acaciaGrantCalls = 0;
if (typeof DeviceMotionEvent !== "undefined") {
  Object.defineProperty(DeviceMotionEvent, "requestPermission", {
    value: () => {
      globalThis.__acaciaGrantCalls += 1;
      return Promise.resolve("granted");
    },
    configurable: true,
    writable: true,
  });
}
"#;

const PROMPT_MOCK_SCRIPT: &str = r#"
globalThis.__acaciaPromptCalls = 0;
if (typeof DeviceMotionEvent !== "undefined") {
  Object.defineProperty(DeviceMotionEvent, "requestPermission", {
    value: () => {
      globalThis.__acaciaPromptCalls += 1;
      if (globalThis.__acaciaPromptCalls === 1) {
        return Promise.reject(new Error("user gesture required on pointerdown"));
      }
      return Promise.resolve("granted");
    },
    configurable: true,
    writable: true,
  });
}
"#;

#[test]
#[ignore = "exports a Web game with motion sensors and verifies attach, detach, no-sensor Denied, and pointerup prompt"]
fn web_motion_sensors_attach_detach_and_prompt_in_browser() {
    let workspace = support::workspace_root();
    let cargo_lock = export_support::CargoLockSnapshot::capture(&workspace);
    support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));

    let (staged, project) = export_support::stage_managed_csharp_project(
        "web-motion-sensors",
        "web-motion-sensors",
        "WebMotionSensors",
        "MotionProbe",
        &[
            "acacia-script-cs",
            "acacia-rendering2d",
            "acacia-window",
            "acacia-input",
            "acacia-platform-web",
        ],
        MOTION_PROBE_CS,
    );
    export_support::seed_locked_wasm_bindgen(&project);

    let logs_dir = staged.path().join("logs");
    fs::create_dir_all(&logs_dir).expect("create web motion logs dir");
    let _build_logs = export_support::run_acacia_build(&project, &["--target", "web", "--profile", "dev"], &logs_dir);
    cargo_lock.assert_unchanged();

    let bundle_dir = project.join("builds/client/web/dev/bundle");
    let server = WebBundleServer::start(&bundle_dir, WebBundleServerOptions::default()).expect("serve web bundle");
    let chrome = chrome_for_testing().expect("pinned Chrome for Testing must be available");

    verify_desktop_no_sensors_denied(&chrome, &server.url(), &logs_dir.join("desktop-no-sensors"));
    verify_prompt_desktop_no_sensors_denied(&chrome, &server.url(), &logs_dir.join("prompt-desktop-no-sensors"));
    verify_emulated_sensors_attach_and_detach(&chrome, &server.url(), &logs_dir.join("emulated-sensors"));
    verify_prompt_retries_on_pointerup_and_detaches(&chrome, &server.url(), &logs_dir.join("prompt-pointerup"));
    cargo_lock.assert_unchanged();
}

fn read_console(browser: &mut Browser) -> Vec<String> {
    browser
        .evaluate("globalThis.__acaciaConsole ?? []")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn wait_for_console(browser: &mut Browser, predicate: impl Fn(&[String]) -> bool, description: &str) -> Vec<String> {
    let deadline = Instant::now() + BROWSER_BOOT_TIMEOUT;
    loop {
        let lines = read_console(browser);
        if predicate(&lines) {
            return lines;
        }
        let errors = browser.evaluate("globalThis.__acaciaErrors ?? []");
        assert!(
            errors.as_array().is_none_or(Vec::is_empty) && browser.errors().is_empty(),
            "browser errors while waiting for {description}: page={errors}, cdp={:?}, console={lines:#?}",
            browser.errors()
        );
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}; console={lines:#?}, listeners={}, diag={}",
            browser.evaluate("globalThis.__acaciaMotionListeners"),
            browser.evaluate(
                "({secure: window.isSecureContext, dm: typeof window.DeviceMotionEvent, \
                 req: typeof window.DeviceMotionEvent?.requestPermission})"
            )
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn enable_cdp_sensors(browser: &mut Browser) {
    for sensor_type in [
        "accelerometer",
        "gyroscope",
        "relative-orientation",
        "absolute-orientation",
    ] {
        browser.send_cdp(
            "Emulation.setSensorOverrideEnabled",
            json!({ "enabled": true, "type": sensor_type }),
        );
    }
    push_cdp_sensor_readings(browser);
}

fn push_cdp_sensor_readings(browser: &mut Browser) {
    browser.send_cdp(
        "Emulation.setSensorOverrideReadings",
        json!({
            "type": "accelerometer",
            "reading": { "xyz": { "x": 0.0, "y": 0.0, "z": 9.81 } }
        }),
    );
    browser.send_cdp(
        "Emulation.setSensorOverrideReadings",
        json!({
            "type": "gyroscope",
            "reading": { "xyz": { "x": 0.25, "y": -0.5, "z": 1.0 } }
        }),
    );
    for orientation_type in ["relative-orientation", "absolute-orientation"] {
        browser.send_cdp(
            "Emulation.setSensorOverrideReadings",
            json!({
                "type": orientation_type,
                "reading": {
                    "quaternion": {
                        "x": 0.0,
                        "y": 0.0,
                        "z": std::f64::consts::FRAC_1_SQRT_2,
                        "w": std::f64::consts::FRAC_1_SQRT_2,
                    }
                }
            }),
        );
    }
}

fn parse_accel_val(line: &str) -> Option<[f32; 3]> {
    let token = line.split("accel_val=").nth(1)?.split_whitespace().next()?;
    let mut parts = token.split(',').filter_map(|p| p.parse::<f32>().ok());
    Some([parts.next()?, parts.next()?, parts.next()?])
}

fn press_key_d(browser: &mut Browser) {
    browser.evaluate("document.getElementById('acacia-canvas')?.focus()");
    for kind in ["keyDown", "keyUp"] {
        browser.send_cdp(
            "Input.dispatchKeyEvent",
            json!({
                "type": kind,
                "code": "KeyD",
                "key": "d",
                "windowsVirtualKeyCode": 68
            }),
        );
    }
}

fn canvas_center(browser: &mut Browser) -> (f64, f64) {
    let center = browser.evaluate(
        "(() => { const r = document.getElementById('acacia-canvas').getBoundingClientRect(); \
         return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()",
    );
    (
        center["x"].as_f64().unwrap_or(100.0),
        center["y"].as_f64().unwrap_or(100.0),
    )
}

fn verify_desktop_no_sensors_denied(chrome: &Path, url: &str, evidence: &Path) {
    fs::create_dir_all(evidence).expect("create evidence dir");
    let init = format!("{BROWSER_CAPTURE_SCRIPT}\n{DISABLE_PROMPT_API_SCRIPT}");
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(&init),
            ignore_certificate_errors: false,
            evidence: Some(evidence),
        },
    );
    browser.navigate(url);

    let lines = wait_for_console(
        &mut browser,
        |lines| {
            lines
                .iter()
                .any(|l| l.contains("web_motion_probe") && l.contains("enabled=true perm=Denied"))
        },
        "non-prompt desktop no-sensor probe to resolve Denied",
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("web_motion_probe frame=1 enabled=false")),
        "sensors must start disabled on frame 1: {lines:#?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("gyro=true") || l.contains("accel=true") || l.contains("att=true")),
        "desktop browser without sensors must never register sensor devices: {lines:#?}"
    );
    let warn_count = lines
        .iter()
        .filter(|l| l.contains("Motion sensors are unavailable on this browser"))
        .count();
    assert_eq!(warn_count, 1, "expected exactly one unavailability warning: {lines:#?}");
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 }),
        "probe listeners must detach once Denied"
    );
}

fn verify_prompt_desktop_no_sensors_denied(chrome: &Path, url: &str, evidence: &Path) {
    fs::create_dir_all(evidence).expect("create evidence dir");
    let init = format!("{BROWSER_CAPTURE_SCRIPT}\n{GRANT_PROMPT_MOCK_SCRIPT}");
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(&init),
            ignore_certificate_errors: false,
            evidence: Some(evidence),
        },
    );
    browser.navigate(url);

    wait_for_console(
        &mut browser,
        |lines| {
            lines
                .iter()
                .any(|l| l.contains("web_motion_probe") && l.contains("enabled=true perm=Pending"))
        },
        "prompt-capable desktop without sensors to wait in Pending",
    );
    let (cx, cy) = canvas_center(&mut browser);
    for kind in ["mousePressed", "mouseReleased"] {
        browser.send_cdp(
            "Input.dispatchMouseEvent",
            json!({ "type": kind, "x": cx, "y": cy, "button": "left", "clickCount": 1 }),
        );
    }
    browser.wait_for("globalThis.__acaciaGrantCalls === 1", Duration::from_secs(5));

    let lines = wait_for_console(
        &mut browser,
        |lines| {
            lines
                .iter()
                .any(|l| l.contains("web_motion_probe") && l.contains("enabled=true perm=Denied"))
        },
        "prompt-granted desktop without sensors to probe and resolve Denied",
    );
    let warn_count = lines
        .iter()
        .filter(|l| l.contains("Motion sensors are unavailable on this browser"))
        .count();
    assert_eq!(warn_count, 1, "expected exactly one unavailability warning: {lines:#?}");
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 }),
        "probe listeners must detach once Denied"
    );
}

fn verify_emulated_sensors_attach_and_detach(chrome: &Path, url: &str, evidence: &Path) {
    fs::create_dir_all(evidence).expect("create evidence dir");
    let init = format!("{BROWSER_CAPTURE_SCRIPT}\n{DISABLE_PROMPT_API_SCRIPT}");
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(&init),
            ignore_certificate_errors: false,
            evidence: Some(evidence),
        },
    );
    enable_cdp_sensors(&mut browser);
    browser.navigate(url);
    wait_for_console(
        &mut browser,
        |lines| {
            lines
                .iter()
                .any(|l| l.contains("web_motion_probe") && l.contains("enabled=true"))
        },
        "non-prompt emulated sensor page to enable motion sensors",
    );
    push_cdp_sensor_readings(&mut browser);

    let lines = wait_for_console(
        &mut browser,
        |lines| {
            lines.iter().any(|l| {
                l.contains("web_motion_probe")
                    && l.contains("perm=Granted")
                    && parse_accel_val(l)
                        .is_some_and(|[x, y, z]| x.abs() < 0.2 && y.abs() < 0.2 && (z - 9.81).abs() < 0.2)
            })
        },
        "emulated sensors to attach and deliver accel reading (+9.81 upward)",
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("web_motion_probe frame=1 enabled=false")),
        "sensors must start disabled: {lines:#?}"
    );
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 1, "deviceorientation": 1 }),
        "expected both browser sensor listeners attached while enabled"
    );

    press_key_d(&mut browser);
    wait_for_console(
        &mut browser,
        |lines| {
            lines.iter().any(|l| {
                l.contains("web_motion_probe")
                    && !l.contains("frame=1 ")
                    && l.contains("enabled=false")
                    && l.contains("gyro=false accel=false att=false")
            })
        },
        "disabling sensors to disconnect all sensor devices",
    );
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 }),
        "disabling sensors must remove all browser listeners"
    );
}

fn verify_prompt_retries_on_pointerup_and_detaches(chrome: &Path, url: &str, evidence: &Path) {
    fs::create_dir_all(evidence).expect("create evidence dir");
    let init = format!("{BROWSER_CAPTURE_SCRIPT}\n{PROMPT_MOCK_SCRIPT}");
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(&init),
            ignore_certificate_errors: false,
            evidence: Some(evidence),
        },
    );
    enable_cdp_sensors(&mut browser);
    browser.navigate(url);

    // Enabling outside a user gesture leaves permission Pending with 0 listeners.
    wait_for_console(
        &mut browser,
        |lines| {
            lines
                .iter()
                .any(|l| l.contains("web_motion_probe") && l.contains("enabled=true perm=Pending"))
        },
        "prompt-required browser to wait in Pending outside user gesture",
    );
    assert_eq!(browser.evaluate("globalThis.__acaciaPromptCalls"), json!(0));
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 })
    );

    let (cx, cy) = canvas_center(&mut browser);

    // pointerdown triggers attempt #1 which rejects (as touch pointerdown does on iOS Safari).
    browser.send_cdp(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": cx, "y": cy, "button": "left", "clickCount": 1 }),
    );
    browser.wait_for("globalThis.__acaciaPromptCalls === 1", Duration::from_secs(5));
    thread::sleep(Duration::from_millis(150));
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 }),
        "rejected pointerdown must not attach listeners"
    );

    // pointerup (PointerDispatch::Release) triggers attempt #2 which grants and attaches listeners.
    browser.send_cdp(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": cx, "y": cy, "button": "left", "clickCount": 1 }),
    );
    browser.wait_for("globalThis.__acaciaPromptCalls === 2", Duration::from_secs(5));
    push_cdp_sensor_readings(&mut browser);
    wait_for_console(
        &mut browser,
        |lines| {
            lines.iter().any(|l| {
                l.contains("web_motion_probe")
                    && l.contains("perm=Granted")
                    && parse_accel_val(l)
                        .is_some_and(|[x, y, z]| x.abs() < 0.2 && y.abs() < 0.2 && (z - 9.81).abs() < 0.2)
            })
        },
        "pointerup prompt grant to attach listeners and deliver readings",
    );
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 1, "deviceorientation": 1 })
    );

    press_key_d(&mut browser);
    wait_for_console(
        &mut browser,
        |lines| {
            lines.iter().any(|l| {
                l.contains("web_motion_probe")
                    && !l.contains("frame=1 ")
                    && l.contains("enabled=false")
                    && l.contains("gyro=false accel=false att=false")
            })
        },
        "disabling after prompt grant to detach listeners",
    );
    assert_eq!(
        browser.evaluate("globalThis.__acaciaMotionListeners"),
        json!({ "devicemotion": 0, "deviceorientation": 0 })
    );
}
