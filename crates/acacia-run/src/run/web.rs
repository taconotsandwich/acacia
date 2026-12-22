use std::path::Path;
use std::process::Command;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

use acacia_build::{BuildProfile, TargetPlatform};
use acacia_web_bundle_server::{WebBundleRoutes, WebBundleServer, WebBundleServerOptions};

use super::web_relay::WebInspectRelay;
use crate::error::RunError;
use crate::run::{CANCELLATION_POLL, RunInspectConfig, build_client, keep_running};

pub(super) fn run_web(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
    port: Option<u16>,
    open_browser: bool,
    inspect: Option<RunInspectConfig>,
    cancellation: &Arc<AtomicBool>,
) -> Result<(), RunError> {
    let bundle_dir = build_client(project_dir, profile, TargetPlatform::Web, cancellation)?.bundle_entry();
    if !bundle_dir.join("index.html").is_file() {
        return Err(RunError::WebBundleNotFound { dir: bundle_dir });
    }
    let bundle_dir = bundle_dir.canonicalize()?;

    let relay = inspect.map(WebInspectRelay::bind).transpose()?;
    let result = start_server(&bundle_dir, port, relay.as_ref()).and_then(|server| {
        let port = server.address().port();
        let query = relay.as_ref().map_or_else(String::new, |r| r.player_query_suffix());
        let url = format!("{}{query}", server.url());

        eprintln!("serving Web bundle: {}", bundle_dir.display());
        if let Some(relay) = &relay {
            eprintln!("{}", relay.endpoint_announcement());
            eprintln!("Web inspect relay WebSocket: ws://127.0.0.1:{port}/__acacia/inspect/client");
        }
        eprintln!("Web player URL: {url}");
        if open_browser {
            launch_default_browser(&url)?;
        }
        serve(server, smoke, cancellation)
    });
    if let Some(relay) = relay {
        relay.shutdown();
    }
    result
}

fn start_server(
    root: &Path,
    port: Option<u16>,
    relay: Option<&Arc<WebInspectRelay>>,
) -> Result<WebBundleServer, RunError> {
    let options = WebBundleServerOptions {
        port: port.unwrap_or(0),
        routes: relay.map(|relay| Arc::clone(relay) as Arc<dyn WebBundleRoutes>),
        ..Default::default()
    };
    Ok(WebBundleServer::start(root, options)?)
}

/// Leaves `server` running until the smoke duration is over or the run is
/// cancelled, then stops it.
fn serve(mut server: WebBundleServer, smoke: Option<Duration>, cancellation: &AtomicBool) -> Result<(), RunError> {
    let ended = match smoke {
        Some(duration) => keep_running(duration, cancellation)
            .inspect(|()| eprintln!("Web smoke server completed after {}s", duration.as_secs())),
        None => loop {
            if let Err(error) = keep_running(CANCELLATION_POLL, cancellation) {
                break Err(error);
            }
        },
    };
    server.stop();
    ended
}

fn launch_default_browser(url: &str) -> Result<(), RunError> {
    let launch = browser_launch_command(std::env::consts::OS, url)?;
    let mut command = Command::new(launch.program);
    command.args(&launch.args);

    let status = command.status().map_err(|source| RunError::BrowserSpawn { source })?;
    if status.success() {
        Ok(())
    } else {
        Err(RunError::BrowserNonZeroExit { status })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct BrowserLaunchCommand {
    program: &'static str,
    args: Vec<String>,
}

fn browser_launch_command(os: &str, url: &str) -> Result<BrowserLaunchCommand, RunError> {
    let launch = match os {
        "macos" => BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        },
        // `cmd /C start` would end the address at its first `&`, which starts
        // the next command there.
        "windows" => BrowserLaunchCommand {
            program: "rundll32",
            args: vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        },
        "linux" | "freebsd" | "openbsd" | "netbsd" | "dragonfly" => BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        },
        other => {
            return Err(RunError::UnsupportedBrowserHostOs { os: other.to_string() });
        }
    };
    Ok(launch)
}

#[cfg(test)]
#[path = "../tests/run/web/mod.rs"]
mod tests;
