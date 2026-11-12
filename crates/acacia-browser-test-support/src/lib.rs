//! Browser tests drive the pinned Chrome for Testing through this facade.
//!
//! [`Browser::launch`] starts the browser headless with a profile of its own
//! and opens one page, which every other call works on over the DevTools
//! protocol. Calls block the test thread on a private tokio runtime and panic
//! with what failed. Dropping the [`Browser`] closes the browser, kills it if
//! it does not exit, and removes its profile, so no Chrome outlives a test.

#![forbid(unsafe_code)]

// The pinned browser's location and version, so a test needs only this crate.
pub use acacia_chrome_for_testing::*;

mod serve;
pub use serve::{IsolatedServer, serve_isolated};

use std::{
    cell::RefCell,
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use chromiumoxide::{
    BrowserConfig, Handler, Page,
    cdp::{
        IntoEventKind,
        browser_protocol::{
            input::{DispatchMouseEventParams, DispatchMouseEventType, MouseButton},
            network,
            page::{CaptureScreenshotFormat, NavigateParams},
        },
        js_protocol::runtime::{
            EvaluateParams, EventConsoleApiCalled, EventExceptionThrown, ExceptionDetails,
            RemoteObject,
        },
    },
    error::CdpError,
    listeners::EventStream,
    page::ScreenshotParams,
};
use futures::{FutureExt, StreamExt};
use serde_json::Value;
use tempfile::TempDir;
use tokio::{runtime::Runtime, task::JoinHandle, time::timeout};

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

/// How chromiumoxide starts `chrome` for `launch`, with `profile` as its
/// profile.
fn config(chrome: &Path, profile: &Path, launch: &Launch<'_>) -> BrowserConfig {
    let mut config = BrowserConfig::builder()
        .chrome_executable(chrome)
        .user_data_dir(profile)
        .new_headless_mode()
        .no_sandbox()
        .launch_timeout(LAUNCH_TIMEOUT)
        .request_timeout(REQUEST_TIMEOUT)
        .surface_invalid_messages();
    if !launch.ignore_certificate_errors {
        config = config.respect_https_errors();
    }
    // Whole, unlike a test's flags below: chromiumoxide's defaults pass these
    // too, and it joins a repeated name's values into one flag, which would
    // make `--password-store=basic,basic`.
    for flag in CREDENTIAL_ISOLATION_ARGS {
        config = config.arg(flag_name(flag));
    }
    // Split, so a flag such as `--enable-features` joins chromiumoxide's own.
    for flag in HARDWARE_WEBGPU_ARGS.iter().chain(launch.args) {
        let flag = flag_name(flag);
        config = match flag.split_once('=') {
            Some((name, value)) => config.arg((name, value)),
            None => config.arg(flag),
        };
    }
    config
        .build()
        .unwrap_or_else(|error| panic!("browser configuration: {error}"))
}

/// `flag` without its `--`, as chromiumoxide takes it.
fn flag_name(flag: &str) -> &str {
    flag.strip_prefix("--")
        .unwrap_or_else(|| panic!("browser flag {flag:?} does not start with --"))
}

/// One headless pinned browser and the page a test drives.
pub struct Browser {
    chrome: chromiumoxide::Browser,
    page: Page,
    handler: JoinHandle<()>,
    product: String,
    console: RefCell<Feed<EventConsoleApiCalled>>,
    errors: RefCell<Feed<EventExceptionThrown>>,
    protocol: Arc<Mutex<Vec<String>>>,
    evidence: Option<PathBuf>,
    // Dropped after the browser has exited: the runtime, then the profile.
    runtime: Runtime,
    _profile: TempDir,
}

impl Browser {
    /// Starts `chrome`, the pinned browser, and opens a blank page.
    pub fn launch(chrome: &Path, launch: Launch<'_>) -> Self {
        let profile = tempfile::Builder::new()
            .prefix("acacia-chrome-profile-")
            .tempdir()
            .expect("create a browser profile folder");
        let config = config(chrome, profile.path(), &launch);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("start the browser runtime");
        let protocol = Arc::new(Mutex::new(Vec::new()));
        let session = runtime
            .block_on(Session::start(config, launch.init_script, &protocol))
            .unwrap_or_else(|error| panic!("launching {}: {error}", chrome.display()));
        Self {
            chrome: session.chrome,
            page: session.page,
            handler: session.handler,
            product: session.product,
            console: RefCell::new(Feed::new(session.console, console_line)),
            errors: RefCell::new(Feed::new(session.errors, |event| {
                exception_text(&event.exception_details)
            })),
            protocol,
            evidence: launch.evidence.map(Path::to_path_buf),
            runtime,
            _profile: profile,
        }
    }

    /// The browser's product string from `Browser.getVersion`.
    pub fn product(&self) -> &str {
        &self.product
    }

    /// Loads `url` and returns once its document has fired the load event:
    /// chromiumoxide holds back Page.navigate's reply until then, and fails
    /// it after 30 s.
    pub fn navigate(&mut self, url: &str) {
        let navigated = self.run("Page.navigate", self.page.execute(NavigateParams::new(url)));
        if let Some(error) = navigated.result.error_text {
            panic!("navigating to {url}: {error}");
        }
    }

    /// The value of `expression`, awaited if it is a promise. It grants the
    /// page no user activation; only [`Browser::click`] does. An exception
    /// panics with its text.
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
        for kind in [
            DispatchMouseEventType::MousePressed,
            DispatchMouseEventType::MouseReleased,
        ] {
            let event = DispatchMouseEventParams::builder()
                .r#type(kind)
                .x(x)
                .y(y)
                .button(MouseButton::Left)
                .click_count(1)
                .build()
                .expect("mouse event parameters");
            self.run("Input.dispatchMouseEvent", self.page.execute(event));
        }
    }

    /// Writes a PNG of the page's viewport to `path`.
    pub fn screenshot(&mut self, path: &Path) {
        let png = self.run("Page.captureScreenshot", self.page.screenshot(png()));
        fs::write(path, png).unwrap_or_else(|error| panic!("writing {}: {error}", path.display()));
    }

    /// Every console call the page has made, as `<type>: <arguments>`.
    pub fn console(&self) -> Vec<String> {
        self.settle();
        self.console.borrow_mut().lines()
    }

    /// Every exception the page has not caught.
    pub fn errors(&self) -> Vec<String> {
        self.settle();
        self.errors.borrow_mut().lines()
    }

    fn run<T>(&self, what: &str, future: impl Future<Output = Result<T, CdpError>>) -> T {
        self.runtime
            .block_on(future)
            .unwrap_or_else(|error| panic!("{what}: {error}"))
    }

    fn try_evaluate(&self, expression: &str) -> Result<Value, String> {
        let evaluate = EvaluateParams::builder()
            .expression(expression)
            .await_promise(true)
            .return_by_value(true)
            .build()
            .expect("Runtime.evaluate parameters");
        let evaluated = self
            .runtime
            .block_on(self.page.execute(evaluate))
            .map_err(|error| format!("Runtime.evaluate: {error}"))?
            .result;
        match evaluated.exception_details {
            Some(details) => Err(exception_text(&details)),
            None => Ok(evaluated.result.value.unwrap_or(Value::Null)),
        }
    }

    // The handler hands queued events to their streams before it reads the
    // next response, so after one round trip every event the browser sent
    // before this call can be read without waiting.
    fn settle(&self) {
        let _ = self.bounded(self.chrome.version());
    }

    // The output of `future`, or None once SHUTDOWN_TIMEOUT has passed. The
    // timer needs the runtime, so it starts inside it.
    fn bounded<F: Future>(&self, future: F) -> Option<F::Output> {
        self.runtime
            .block_on(async { timeout(SHUTDOWN_TIMEOUT, future).await.ok() })
    }

    fn write_evidence(&self, folder: &Path) {
        self.settle();
        let console = self.console.borrow_mut().lines();
        let errors = self.errors.borrow_mut().lines();
        let protocol = self
            .protocol
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut files = vec![
            ("console.log", lines(&console)),
            ("errors.log", lines(&errors)),
            ("protocol.log", lines(&protocol)),
        ];
        match self.bounded(self.page.screenshot(png())) {
            Some(Ok(png)) => files.push(("failed.png", png)),
            Some(Err(error)) => eprintln!("browser evidence: no screenshot: {error}"),
            None => eprintln!("browser evidence: no screenshot within {SHUTDOWN_TIMEOUT:?}"),
        }
        if let Err(error) = fs::create_dir_all(folder) {
            eprintln!("browser evidence: creating {}: {error}", folder.display());
            return;
        }
        for (name, contents) in files {
            let path = folder.join(name);
            if let Err(error) = fs::write(&path, contents) {
                eprintln!("browser evidence: writing {}: {error}", path.display());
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
        let chrome = &mut self.chrome;
        let handler = &mut self.handler;
        self.runtime.block_on(async {
            let _ = timeout(SHUTDOWN_TIMEOUT, chrome.close()).await;
            if !matches!(timeout(SHUTDOWN_TIMEOUT, chrome.wait()).await, Ok(Ok(_)))
                && let Some(Err(error)) = chrome.kill().await
            {
                eprintln!("killing the browser: {error}");
            }
            // The handler ends once the browser's connection closes.
            let _ = timeout(SHUTDOWN_TIMEOUT, handler).await;
        });
        self.handler.abort();
    }
}

struct Session {
    chrome: chromiumoxide::Browser,
    page: Page,
    handler: JoinHandle<()>,
    product: String,
    console: EventStream<EventConsoleApiCalled>,
    errors: EventStream<EventExceptionThrown>,
}

impl Session {
    async fn start(
        config: BrowserConfig,
        init_script: Option<&str>,
        protocol: &Arc<Mutex<Vec<String>>>,
    ) -> Result<Self, CdpError> {
        let (chrome, handler) = chromiumoxide::Browser::launch(config).await?;
        let handler = tokio::spawn(drive(handler, Arc::clone(protocol)));
        let product = chrome.version().await?.product;
        let page = chrome.new_page("about:blank").await?;
        // chromiumoxide enables the Network domain on every page, and this
        // facade reads none of its events. Some of them no longer parse: the
        // pinned browser's ClientSecurityState has localNetworkAccessRequestPolicy
        // where chromiumoxide 0.9.1 requires privateNetworkRequestPolicy.
        page.execute(network::DisableParams::default()).await?;
        if let Some(script) = init_script {
            page.evaluate_on_new_document(script).await?;
        }
        let console = page.event_listener::<EventConsoleApiCalled>().await?;
        let errors = page.event_listener::<EventExceptionThrown>().await?;
        Ok(Self {
            chrome,
            page,
            handler,
            product,
            console,
            errors,
        })
    }
}

// Polls the connection, recording every protocol error, until it closes.
async fn drive(mut handler: Handler, protocol: Arc<Mutex<Vec<String>>>) {
    while let Some(polled) = handler.next().await {
        let error = match polled {
            Ok(()) => continue,
            Err(CdpError::InvalidMessage(message, error)) => format!("{error}: {message}"),
            Err(error @ CdpError::Ws(_)) => {
                record(&protocol, error.to_string());
                break;
            }
            Err(error) => error.to_string(),
        };
        record(&protocol, error);
    }
}

fn record(protocol: &Mutex<Vec<String>>, error: String) {
    protocol
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(error);
}

struct Feed<T: IntoEventKind> {
    events: EventStream<T>,
    line: fn(&T) -> String,
    lines: Vec<String>,
}

impl<T: IntoEventKind + Unpin> Feed<T> {
    fn new(events: EventStream<T>, line: fn(&T) -> String) -> Self {
        Self {
            events,
            line,
            lines: Vec::new(),
        }
    }

    fn lines(&mut self) -> Vec<String> {
        while let Some(Some(event)) = self.events.next().now_or_never() {
            self.lines.push((self.line)(&event));
        }
        self.lines.clone()
    }
}

fn png() -> ScreenshotParams {
    ScreenshotParams::builder()
        .format(CaptureScreenshotFormat::Png)
        .build()
}

fn lines(lines: &[String]) -> Vec<u8> {
    lines
        .iter()
        .flat_map(|line| [line.as_str(), "\n"])
        .collect::<String>()
        .into_bytes()
}

fn console_line(event: &EventConsoleApiCalled) -> String {
    let arguments: Vec<String> = event.args.iter().map(remote_text).collect();
    format!("{}: {}", event.r#type.as_ref(), arguments.join(" "))
}

fn exception_text(details: &ExceptionDetails) -> String {
    match &details.exception {
        Some(exception) => format!("{} {}", details.text, remote_text(exception)),
        None => details.text.clone(),
    }
}

fn remote_text(object: &RemoteObject) -> String {
    match (&object.value, &object.description) {
        (Some(Value::String(text)), _) => text.clone(),
        (_, Some(description)) => description.clone(),
        (Some(value), None) => value.to_string(),
        (None, None) => object.r#type.as_ref().to_owned(),
    }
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
