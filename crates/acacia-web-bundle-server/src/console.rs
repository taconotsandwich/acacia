//! What the pages of a server write to their consoles.

use std::{
    collections::BTreeMap,
    mem,
    sync::{Mutex, MutexGuard, PoisonError},
};

use serde::Deserialize;

use crate::{files::percent_decode, response::WebBundleResponse, routes::WebBundleRoutes};

const SCRIPT_PATH: &str = "/__acacia/console.js";
/// What the path a page posts its lines to starts with; its name follows,
/// percent-encoded.
const LINES_PATH: &str = "/__acacia/console/";

/// A function of the name of the query parameter that names a page. It wraps
/// the page's console and posts every line to [`LINES_PATH`], and with them
/// the text of `#acacia-error`, where a game that fails shows why. A page can
/// wait for `globalThis.__acaciaFlushConsole()`, which ends once what it wrote
/// so far was posted. A worker's console is not seen, and lines still waiting
/// when the page stops running are lost.
const SCRIPT: &str = include_str!("console.js");

/// How much text of one page waits to be taken.
const MAX_WAITING_BYTES: usize = 16 * 1024 * 1024;

/// Keeps what the pages of a server write to their consoles until its owner
/// takes it. It answers `/__acacia/console.js` and the paths under
/// `/__acacia/console/`.
///
/// A server has it once its owner sets it as the routes, or passes requests
/// on to it from routes of its own, and adds [`SCRIPT_TAG`](Self::SCRIPT_TAG)
/// to the index.
///
/// Each page tells its name with its lines, which it reads from the query of
/// its address when it loads. That keeps the lines of several pages apart, but
/// it is no proof: whatever reaches the server can post lines under any name.
pub struct PageConsole {
    script: String,
    pages: BTreeMap<String, Mutex<WaitingLines>>,
}

impl PageConsole {
    /// The HTML that loads the script, for
    /// [`WebBundleServerOptions::index_suffix`](crate::WebBundleServerOptions::index_suffix).
    /// The script runs while the page parses, ahead of its module scripts, so
    /// a runtime that keeps its own reference to a console method keeps the
    /// one that is read here.
    pub const SCRIPT_TAG: &str = "<script src=\"/__acacia/console.js\"></script>";

    /// Takes the lines of `pages`, the names the query parameter `parameter`
    /// has in their addresses. A page without that parameter has the empty
    /// name.
    pub fn new(parameter: &str, pages: impl IntoIterator<Item = String>) -> Self {
        Self {
            script: format!("{}({});\n", SCRIPT.trim_end(), serde_json::Value::from(parameter)),
            pages: pages.into_iter().map(|page| (page, Mutex::default())).collect(),
        }
    }

    /// What `page` has written since the last call, nothing for a page this
    /// was not made for.
    pub fn take(&self, page: &str) -> PageConsoleOutput {
        self.pages
            .get(page)
            .map(|waiting| mem::take(&mut *lock(waiting)).output)
            .unwrap_or_default()
    }

    /// Keeps the lines a page posts under its encoded name.
    fn keep(&self, page: &str, body: &[u8]) -> WebBundleResponse {
        let waiting = percent_decode(page).and_then(|page| self.pages.get(&page));
        let Some(waiting) = waiting else {
            return response(400, "text/plain", "unknown page");
        };
        match serde_json::from_slice(body) {
            Ok(lines) => {
                lock(waiting).keep(lines);
                response(204, "text/plain", "")
            }
            Err(_) => response(400, "text/plain", "invalid console lines"),
        }
    }
}

impl WebBundleRoutes for PageConsole {
    fn answer(&self, method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        match method {
            "GET" if path == SCRIPT_PATH => Some(response(200, "text/javascript", self.script.as_str())),
            "POST" => path.strip_prefix(LINES_PATH).map(|page| self.keep(page, body)),
            _ => None,
        }
    }
}

/// What [`PageConsole::take`] gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageConsoleOutput {
    /// The lines in the order the page wrote them.
    pub lines: Vec<PageConsoleLine>,
    /// Whether the page wrote more after `lines` that is lost: 16 MiB of text
    /// already waited to be taken.
    pub truncated: bool,
}

/// What one call of a console method wrote. Its message can hold line breaks.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PageConsoleLine {
    pub level: PageConsoleLevel,
    pub message: String,
}

/// How serious a line is, by the console method that wrote it, or that the
/// page showed it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PageConsoleLevel {
    /// `console.debug`, `console.info` or `console.log`.
    Info,
    /// `console.warn`.
    Warning,
    /// `console.error`.
    Error,
    /// No console line but the error the page shows, as its game failed.
    Failure,
}

/// What one page wrote and nothing has taken yet.
#[derive(Default)]
struct WaitingLines {
    output: PageConsoleOutput,
    bytes: usize,
}

impl WaitingLines {
    /// Adds `lines` up to [`MAX_WAITING_BYTES`] of text. The first line there
    /// is no room for ends the output, so that a gap can only be at its end.
    fn keep(&mut self, lines: Vec<PageConsoleLine>) {
        for line in lines {
            if self.output.truncated {
                return;
            }
            self.bytes += line.message.len();
            if self.bytes > MAX_WAITING_BYTES {
                self.output.truncated = true;
            } else {
                self.output.lines.push(line);
            }
        }
    }
}

fn response(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> WebBundleResponse {
    WebBundleResponse {
        status,
        content_type,
        body: body.into(),
    }
}

/// A request that panicked while it held `waiting` has failed only itself.
fn lock(waiting: &Mutex<WaitingLines>) -> MutexGuard<'_, WaitingLines> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}
