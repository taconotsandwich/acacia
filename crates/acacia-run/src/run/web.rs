use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_build::{BuildProfile, TargetPlatform};
use acacia_project::play_plan::InstanceTarget;
use acacia_web_bundle_server::{WebBundleRoutes, WebBundleServer, WebBundleServerOptions};

use super::browser::{PageOpener, open_page};
use super::web_relay::WebInspectRelay;
use crate::error::RunError;
use crate::run::{CANCELLATION_POLL, RunFolder, RunInspectConfig, build_client, keep_running};

pub(super) fn run_web(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
    port: Option<u16>,
    open_browser: bool,
    inspect: Option<RunInspectConfig>,
    cancellation: &Arc<AtomicBool>,
) -> Result<(), RunError> {
    if let Some(inspect) = &inspect {
        WebInspectRelay::check_listen_addr(inspect.listen_addr)?;
    }
    let folder = RunFolder::new(project_dir);
    let run_bundle = folder.bundle_dir(RuntimeRole::Client, InstanceTarget::Web)?;
    let bundle_dir = build_bundle(project_dir, profile, Some(run_bundle), cancellation)?;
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
        let opener = open_browser.then(|| open_page(&url)).transpose()?;
        serve(server, opener, smoke, cancellation)
    });
    if let Some(relay) = relay {
        relay.shutdown();
    }
    result
}

/// Build the Web client, until the run is cancelled, with its bundle in
/// `bundle_dir` in place of the product's own, and find the bundle.
pub(super) fn build_bundle(
    project_dir: &Path,
    profile: BuildProfile,
    bundle_dir: Option<PathBuf>,
    cancellation: &Arc<AtomicBool>,
) -> Result<PathBuf, RunError> {
    let bundle_dir = build_client(project_dir, profile, TargetPlatform::Web, bundle_dir, cancellation)?.bundle_entry();
    if !bundle_dir.join("index.html").is_file() {
        return Err(RunError::WebBundleNotFound { dir: bundle_dir });
    }
    Ok(bundle_dir.canonicalize()?)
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

/// Leaves `server` running until the smoke duration is over, the run is
/// cancelled or `opener` could not open the page, then stops it.
fn serve(
    mut server: WebBundleServer,
    opener: Option<PageOpener>,
    smoke: Option<Duration>,
    cancellation: &AtomicBool,
) -> Result<(), RunError> {
    let ended = keep_serving(opener, smoke, cancellation);
    server.stop();
    ended
}

fn keep_serving(
    mut opener: Option<PageOpener>,
    smoke: Option<Duration>,
    cancellation: &AtomicBool,
) -> Result<(), RunError> {
    let smoke_end = smoke.map(|smoke| Instant::now() + smoke);
    loop {
        if let Some(opener) = &mut opener {
            opener.check()?;
        }
        let left = smoke_end.map_or(CANCELLATION_POLL, |end| end.saturating_duration_since(Instant::now()));
        if left.is_zero() {
            break;
        }
        keep_running(left.min(CANCELLATION_POLL), cancellation)?;
    }
    if let Some(smoke) = smoke {
        eprintln!("Web smoke server completed after {}s", smoke.as_secs());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/run/web/mod.rs"]
mod tests;
