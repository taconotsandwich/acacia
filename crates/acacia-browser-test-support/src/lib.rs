//! Headless pinned-browser tests using the DevTools commands they exercise.
#![forbid(unsafe_code)]
pub use acacia_chrome_for_testing::{
    CREDENTIAL_ISOLATION_ARGS, HARDWARE_WEBGPU_ARGS, Missing, PATH_ENV, chrome_for_testing, locate, version,
};
mod chrome;
mod connection;
use base64::Engine;
use chrome::Chrome;
use connection::{Connection, exception_text};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How [`Browser::launch`] starts the browser.
#[derive(Clone, Copy, Debug, Default)]
pub struct Launch<'a> {
    /// Extra command-line flags, each `--name` or `--name=value`.
    pub args: &'a [&'a str],
    /// A script every document of the page runs before its own scripts.
    pub init_script: Option<&'a str>,
    /// Accept invalid certificates, such as a test server's self-signed one.
    pub ignore_certificate_errors: bool,
    /// Where a panicking test leaves `console.log`, `errors.log`,
    /// `protocol.log` and `failed.png`.
    pub evidence: Option<&'a Path>,
}

/// One headless pinned browser and the page a test drives.
pub struct Browser {
    connection: RefCell<Connection>,
    chrome: Chrome,
    product: String,
    evidence: Option<PathBuf>,
    _profile: TempDir,
}
impl Browser {
    pub fn launch(chrome: &Path, launch: Launch<'_>) -> Self {
        let profile = tempfile::Builder::new()
            .prefix("acacia-chrome-profile-")
            .tempdir()
            .expect("create browser profile");
        let mut chrome = Chrome::start(chrome, profile.path(), &launch);
        let (port, path) = chrome
            .endpoint(profile.path(), LAUNCH_TIMEOUT)
            .expect("browser endpoint");
        let mut connection = Connection::open(port, &path, LAUNCH_TIMEOUT).expect("connect to browser");
        let version = connection
            .command("Browser.getVersion", json!({}), REQUEST_TIMEOUT)
            .expect("browser version");
        let target = connection
            .command("Target.createTarget", json!({"url":"about:blank"}), REQUEST_TIMEOUT)
            .expect("create browser page");
        let attached = connection
            .command(
                "Target.attachToTarget",
                json!({"targetId":target["targetId"], "flatten":true}),
                REQUEST_TIMEOUT,
            )
            .expect("attach browser page");
        connection.session = Some(attached["sessionId"].as_str().expect("CDP session id").to_owned());
        for method in ["Page.enable", "Runtime.enable"] {
            connection
                .command(method, json!({}), REQUEST_TIMEOUT)
                .expect("enable browser events");
        }
        connection
            .command(
                "Emulation.setDeviceMetricsOverride",
                json!({"width":800,"height":600,"deviceScaleFactor":1,"mobile":false}),
                REQUEST_TIMEOUT,
            )
            .expect("browser viewport");
        connection
            .command(
                "Page.setLifecycleEventsEnabled",
                json!({"enabled":true}),
                REQUEST_TIMEOUT,
            )
            .expect("enable load events");
        if let Some(script) = launch.init_script {
            connection
                .command(
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({"source":script}),
                    REQUEST_TIMEOUT,
                )
                .expect("browser init script");
        }
        Self {
            connection: RefCell::new(connection),
            chrome,
            product: version["product"].as_str().expect("browser product").to_owned(),
            evidence: launch.evidence.map(Path::to_path_buf),
            _profile: profile,
        }
    }
    pub fn product(&self) -> &str {
        &self.product
    }
    /// Returns after the main document's load event, including subresources.
    pub fn navigate(&mut self, url: &str) {
        let mut connection = self.connection.borrow_mut();
        let result = connection
            .command("Page.navigate", json!({"url":url}), LAUNCH_TIMEOUT)
            .unwrap_or_else(|error| panic!("navigating to {url}: {error}"));
        if let Some(error) = result
            .get("errorText")
            .and_then(Value::as_str)
            .filter(|error| !error.is_empty())
        {
            panic!("navigating to {url}: {error}");
        }
        if let Some(loader) = result["loaderId"].as_str() {
            connection
                .wait_loaded(loader, LAUNCH_TIMEOUT)
                .unwrap_or_else(|error| panic!("loading {url}: {error}"));
        }
    }
    pub fn evaluate(&mut self, expression: &str) -> Value {
        self.try_evaluate(expression)
            .unwrap_or_else(|error| panic!("evaluating {expression}: {error}"))
    }
    /// Polls `expression` until it is truthy. A poll that throws counts as not
    /// yet; the last failure is in the timeout panic.
    pub fn wait_for(&mut self, expression: &str, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            let last = match self.try_evaluate(expression) {
                Ok(value) if truthy(&value) => return,
                Ok(value) => value.to_string(),
                Err(error) => error,
            };
            if Instant::now() >= deadline {
                panic!("timed out after {timeout:?} waiting for {expression}; last: {last}");
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    /// Clicks the centre of the first element `selector` matches with real
    /// mouse input, which gives the page a user activation.
    pub fn click(&mut self, selector: &str) {
        let selector_text = Value::from(selector).to_string();
        let centre = self.evaluate(&format!(
            "(() => {{\n\
             const element = document.querySelector({selector_text});\n\
             if (element === null) throw new Error('nothing matches ' + {selector_text});\n\
             element.scrollIntoView({{ block: 'center', inline: 'center' }});\n\
             const rect = element.getBoundingClientRect();\n\
             return [rect.left + rect.width / 2, rect.top + rect.height / 2];\n\
             }})()"
        ));
        let coordinate = |index: usize| {
            centre[index]
                .as_f64()
                .unwrap_or_else(|| panic!("centre of {selector}: {centre}"))
        };
        let (x, y) = (coordinate(0), coordinate(1));
        for kind in ["mousePressed", "mouseReleased"] {
            self.run(
                "Input.dispatchMouseEvent",
                json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1}),
            );
        }
    }

    /// Sends a raw Chrome DevTools Protocol command on the attached page
    /// session (such as `Emulation.setSensorOverrideEnabled` or
    /// `Input.dispatchMouseEvent`) and returns its JSON result.
    pub fn send_cdp(&mut self, method: &str, params: Value) -> Value {
        self.run(method, params)
    }

    pub fn screenshot(&mut self, path: &Path) {
        let png = self.capture(REQUEST_TIMEOUT).expect("browser screenshot");
        fs::write(path, png).unwrap_or_else(|error| panic!("writing {}: {error}", path.display()));
    }
    pub fn console(&self) -> Vec<String> {
        self.settle();
        self.connection.borrow().console.clone()
    }
    pub fn errors(&self) -> Vec<String> {
        self.settle();
        self.connection.borrow().errors.clone()
    }
    fn run(&self, method: &str, params: Value) -> Value {
        self.connection
            .borrow_mut()
            .command(method, params, REQUEST_TIMEOUT)
            .unwrap_or_else(|error| panic!("{method}: {error}"))
    }
    fn try_evaluate(&self, expression: &str) -> Result<Value, String> {
        let evaluated = self.connection.borrow_mut().command(
            "Runtime.evaluate",
            json!({"expression":expression,"awaitPromise":true,"returnByValue":true,"userGesture":false}),
            REQUEST_TIMEOUT,
        )?;
        match evaluated.get("exceptionDetails") {
            Some(details) => Err(exception_text(details)),
            None => Ok(evaluated["result"].get("value").cloned().unwrap_or(Value::Null)),
        }
    }
    fn settle(&self) {
        let _ = self
            .connection
            .borrow_mut()
            .command("Browser.getVersion", json!({}), SHUTDOWN_TIMEOUT);
    }
    fn capture(&self, timeout: Duration) -> Result<Vec<u8>, String> {
        let result =
            self.connection
                .borrow_mut()
                .command("Page.captureScreenshot", json!({"format":"png"}), timeout)?;
        base64::engine::general_purpose::STANDARD
            .decode(result["data"].as_str().ok_or("screenshot has no data")?)
            .map_err(|error| error.to_string())
    }
    fn write_evidence(&self, folder: &Path) {
        self.settle();
        let connection = self.connection.borrow();
        let mut files = vec![
            ("console.log", lines(&connection.console)),
            ("errors.log", lines(&connection.errors)),
            ("protocol.log", lines(&connection.protocol)),
        ];
        drop(connection);
        match self.capture(SHUTDOWN_TIMEOUT) {
            Ok(png) => files.push(("failed.png", png)),
            Err(error) => eprintln!("browser evidence: no screenshot: {error}"),
        }
        if let Err(error) = fs::create_dir_all(folder) {
            eprintln!("browser evidence: {}: {error}", folder.display());
            return;
        }
        for (name, bytes) in files {
            let path = folder.join(name);
            if let Err(error) = fs::write(&path, bytes) {
                eprintln!("browser evidence: {}: {error}", path.display());
            }
        }
        eprintln!("browser evidence in {}", folder.display());
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        if thread::panicking()
            && let Some(folder) = &self.evidence
        {
            self.write_evidence(folder);
        }
        let _ = self
            .connection
            .get_mut()
            .command("Browser.close", json!({}), SHUTDOWN_TIMEOUT);
        self.chrome.wait(SHUTDOWN_TIMEOUT);
    }
}
fn lines(lines: &[String]) -> Vec<u8> {
    lines
        .iter()
        .map(|line| format!("{line}\n"))
        .collect::<String>()
        .into_bytes()
}
// JavaScript truthiness of a value returned by value; NaN arrives as null.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;
