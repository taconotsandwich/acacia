use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use acacia_test::TestLog;
use acacia_web_bundle_server::HeadlessBrowser;

mod server;
use server::BrowserServer;

pub(crate) struct BrowserLease {
    browser: HeadlessBrowser,
    server: BrowserServer,
}

impl BrowserLease {
    pub(crate) fn launch(
        root: &Path,
        canceled: &AtomicBool,
        deadline: Instant,
    ) -> Result<(Self, std::net::TcpStream), String> {
        if canceled.load(Ordering::Acquire) {
            return Err("browser startup canceled".into());
        }
        if Instant::now() >= deadline {
            return Err("browser startup deadline expired".into());
        }
        let executable = HeadlessBrowser::locate().map_err(error)?;
        let (server, stream, url) = BrowserServer::start(root)?;
        let browser = HeadlessBrowser::open(&executable, &url).map_err(error)?;
        Ok((Self { browser, server }, stream))
    }

    /// What the page has written to its console since the last call.
    pub(crate) fn take_console(&self) -> Vec<TestLog> {
        self.server.take_console()
    }

    pub(crate) fn close(&mut self) -> Result<(), String> {
        let browser = self.browser.close().map_err(error);
        both_ends(browser, self.server.close())
    }
}

/// How a lease ended, from how its browser and its session did: what failed
/// of each, the browser's first.
fn both_ends(browser: Result<(), String>, session: Result<(), String>) -> Result<(), String> {
    match (browser, session) {
        (Err(browser), Err(session)) => Err(format!("{browser}; {session}")),
        (browser, session) => browser.and(session),
    }
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "tests/browser.rs"]
mod tests;
