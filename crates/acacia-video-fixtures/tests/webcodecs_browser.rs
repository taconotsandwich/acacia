//! What a real browser answers about the guaranteed profile.
//!
//! Every other backend in this workspace is judged by decoding the committed
//! fixtures and comparing samples. WebCodecs cannot be, and the reason is
//! measured rather than assumed: `re_rav1d` does not build for
//! `wasm32-unknown-unknown` at all, so there is no software decoder in the
//! browser to fall back to, and both halves of the WebCodecs API that would
//! replace it -- `isConfigSupported` and the decode output callback -- are
//! asynchronous, while `DecodeBackend::probe` and `VideoDecoder::next_frame`
//! are synchronous pull calls. Bridging those needs an async decode contract
//! in the core crate, for a target the media contract does not ship.
//!
//! What is left is still worth having and is what this file does: ask a real
//! browser, over a real secure context, whether it decodes the profile the
//! contract guarantees, and hold its answer to the one invariant an answer can
//! violate. A host with no browser automation prints a named not-run row
//! rather than passing quietly.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The AV1 profile the media contract guarantees: Main, level 3.0, 8-bit.
const AV1_CODEC: &str = "av01.0.04M.08";
/// The audio codec the media contract guarantees.
const OPUS_CODEC: &str = "opus";
/// Coded size of the smallest committed fixture, so the question asked of the
/// browser is one the engine actually asks of a decoder.
const CODED_SIZE: u32 = 256;
/// The two acceleration preferences that name a specific decoder.
const SPECIFIC_ACCELERATIONS: [&str; 2] = ["prefer-hardware", "prefer-software"];
/// The preference that is the union of the other two.
///
/// A browser refusing the union and then accepting a member of it is the only
/// claim it can make incoherently, and therefore the only one worth asserting.
const ANY_ACCELERATION: &str = "no-preference";

const BROWSER_TOOL: &str = "agent-browser";

#[test]
fn the_browser_states_whether_it_decodes_the_guaranteed_profile_and_the_statement_is_coherent() {
    let Some(tool) = browser_tool() else {
        println!(
            "backend webcodecs: not run, {BROWSER_TOOL} is not on PATH, so no browser answered"
        );
        return;
    };
    let page = ProbePage::serve();
    let report = {
        let _browser = BrowserSession::open(&tool, &page.url());
        evaluate(&tool, &probe_script())
    };

    let report: serde_json::Value =
        serde_json::from_str(&report).expect("the probe returns one JSON object");
    assert_eq!(
        report["secure"], true,
        "WebCodecs is gated on a secure context, so an insecure page would measure the harness \
         rather than the browser: {report}"
    );

    if report["hasVideoDecoder"] != true {
        println!("backend webcodecs: this browser exposes no VideoDecoder, so it decodes nothing");
        return;
    }

    let specific = SPECIFIC_ACCELERATIONS.map(|acceleration| answer(&report, acceleration));
    let any = answer(&report, ANY_ACCELERATION);
    println!("webcodecs {OPUS_CODEC}: {}", report["audio"]);

    if !any {
        assert!(
            specific.iter().all(|supported| !supported),
            "the browser refused the profile with no acceleration preference and then accepted it \
             with one, which is not an answer the engine can act on: {report}"
        );
        println!(
            "backend webcodecs: this browser decodes no configuration of the guaranteed profile, \
             which is the refusal the contract names"
        );
    }
}

/// One acceleration preference's answer, printed as it is read.
///
/// A configuration the browser threw on is a harness fault rather than a
/// refusal: `isConfigSupported` rejects only a config it cannot parse, and the
/// engine only ever asks about the profile the contract guarantees.
fn answer(report: &serde_json::Value, acceleration: &str) -> bool {
    let raw = &report["video"][acceleration];
    let supported = raw.as_bool().unwrap_or_else(|| {
        panic!("isConfigSupported for {acceleration} answered {raw} rather than a boolean")
    });
    println!("webcodecs {AV1_CODEC} {CODED_SIZE}x{CODED_SIZE} {acceleration}: {supported}");
    supported
}

/// The page the probe runs in.
///
/// Served over loopback HTTP rather than opened from a file, because
/// `file://` is not a secure context and WebCodecs is not defined in one, so a
/// file-backed page would measure the absence of the harness.
struct ProbePage {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ProbePage {
    fn serve() -> Self {
        let listener =
            TcpListener::bind(("127.0.0.1", 0)).expect("bind the probe page to loopback");
        let port = listener.local_addr().expect("read the bound port").port();
        listener
            .set_nonblocking(true)
            .expect("poll the probe listener rather than block the test on shutdown");
        let stop = Arc::new(AtomicBool::new(false));
        let thread = thread::spawn({
            let stop = Arc::clone(&stop);
            move || serve_until(&listener, &stop)
        });
        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

impl Drop for ProbePage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve_until(listener: &TcpListener, stop: &AtomicBool) {
    const BODY: &str = "<!doctype html><meta charset=\"utf-8\"><title>webcodecs probe</title>";
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => respond(stream, BODY),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return,
        }
    }
}

fn respond(mut stream: TcpStream, body: &str) {
    let mut request = [0u8; 1024];
    let _ = stream.read(&mut request);
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// The browser, closed however the test leaves.
///
/// `agent-browser` keeps one browser alive between invocations, so a failing
/// assertion that skipped the close would leave it running.
struct BrowserSession<'a> {
    tool: &'a Path,
}

impl<'a> BrowserSession<'a> {
    fn open(tool: &'a Path, url: &str) -> Self {
        run(tool, &["open", url]);
        Self { tool }
    }
}

impl Drop for BrowserSession<'_> {
    fn drop(&mut self) {
        let _ = Command::new(self.tool).arg("close").output();
    }
}

fn evaluate(tool: &Path, script: &str) -> String {
    let raw = run(tool, &["eval", script]);
    // `eval` prints the value the way JavaScript would show it, so a string
    // result arrives quoted and escaped. The probe returns one JSON string, so
    // the outer layer is peeled here rather than in the page.
    serde_json::from_str::<String>(raw.trim()).unwrap_or_else(|error| {
        panic!("the probe returned {raw:?}, which is not a JSON string: {error}")
    })
}

fn run(tool: &Path, args: &[&str]) -> String {
    let output = Command::new(tool)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run {} {:?}: {error}", tool.display(), args));
    assert!(
        output.status.success(),
        "{} {:?} failed: {}",
        tool.display(),
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn browser_tool() -> Option<PathBuf> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|directory| directory.join(BROWSER_TOOL))
        .find(|candidate| candidate.is_file())
}

/// Asked in the page, because `isConfigSupported` is a promise and the tool
/// evaluates one expression.
///
/// Built from the constants above so the profile the browser is asked about
/// and the profile this file reports on cannot drift apart.
fn probe_script() -> String {
    let accelerations = SPECIFIC_ACCELERATIONS
        .iter()
        .chain([&ANY_ACCELERATION])
        .map(|acceleration| format!("\"{acceleration}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"(async () => {{
  const out = {{
    secure: window.isSecureContext,
    hasVideoDecoder: typeof VideoDecoder !== "undefined",
    hasAudioDecoder: typeof AudioDecoder !== "undefined",
    video: {{}},
    audio: null,
  }};
  if (out.hasVideoDecoder) {{
    for (const accel of [{accelerations}]) {{
      try {{
        const answer = await VideoDecoder.isConfigSupported({{
          codec: "{AV1_CODEC}",
          codedWidth: {CODED_SIZE},
          codedHeight: {CODED_SIZE},
          hardwareAcceleration: accel,
        }});
        out.video[accel] = answer.supported;
      }} catch (error) {{
        out.video[accel] = "threw " + error.name;
      }}
    }}
  }}
  if (out.hasAudioDecoder) {{
    try {{
      const answer = await AudioDecoder.isConfigSupported({{
        codec: "{OPUS_CODEC}",
        sampleRate: 48000,
        numberOfChannels: 2,
      }});
      out.audio = answer.supported;
    }} catch (error) {{
      out.audio = "threw " + error.name;
    }}
  }}
  return JSON.stringify(out);
}})()"#
    )
}
