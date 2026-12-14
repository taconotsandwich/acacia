use std::cell::RefCell;
use std::fs;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use flate2::{Compression, GzBuilder};

use crate::scenario::ScenarioScope;

mod tar;

use tar::{TarEntry, fixture_tar};

pub(super) const SDK_VERSION: &str = "10.0.403";
const DISTRIBUTION_PATH: &str = "/dotnet-sdk.tar.gz";
const COMPLETE_MARKER: &str = ".acacia-dotnet-sdk-complete";

#[derive(Debug)]
pub(super) struct ManagedSdkFixture {
    workspace_root: PathBuf,
    cache_root: PathBuf,
    distribution: Option<LoopbackDistribution>,
}

impl ManagedSdkFixture {
    pub(super) fn new(scope: &ScenarioScope) -> Result<Self, String> {
        let (workspace_root, _) = scope
            .workspace_paths()
            .ok_or_else(|| "managed SDK fixture requires an installed workspace".to_owned())?;
        let workspace_root = workspace_root.to_path_buf();
        let cache_root = workspace_root.join(".sdk-cache");
        fs::create_dir(&cache_root).map_err(|error| format!("create managed SDK cache: {error}"))?;
        Ok(Self {
            workspace_root,
            cache_root,
            distribution: None,
        })
    }

    pub(super) fn require_empty_cache(&self) -> Result<(), String> {
        let entries = fs::read_dir(&self.cache_root)
            .map_err(|error| format!("read managed SDK cache: {error}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("enumerate managed SDK cache: {error}"))?;
        if entries.is_empty() {
            Ok(())
        } else {
            Err("scenario-owned managed SDK cache was not empty".to_owned())
        }
    }

    pub(super) fn start_distribution(&mut self, scope: &mut ScenarioScope) -> Result<(), String> {
        if self.distribution.is_some() {
            return Err("managed SDK distribution was configured more than once".to_owned());
        }
        let archive = archive_bytes(&self.workspace_root)?;
        let distribution = LoopbackDistribution::start(archive)?;
        let close = distribution.close_handle();
        scope
            .cleanup_resources_mut()
            .register("managed-sdk-loopback-distribution", move || close.stop())?;
        self.distribution = Some(distribution);
        Ok(())
    }

    pub(super) fn reject_distribution_requests(&self) -> Result<(), String> {
        let distribution = self
            .distribution
            .as_ref()
            .ok_or_else(|| "managed SDK distribution was not configured".to_owned())?;
        distribution.reject_requests.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub(super) fn csharp_package(&self) -> PathBuf {
        self.workspace_root.join("packages/managed-csharp-package")
    }

    pub(super) fn rust_project(&self) -> PathBuf {
        self.workspace_root.join("projects/rust-only")
    }

    pub(super) fn request_count(&self) -> Result<u64, String> {
        self.distribution
            .as_ref()
            .map(LoopbackDistribution::request_count)
            .transpose()
            .map(|count| count.unwrap_or(0))
    }

    pub(super) fn has_distribution(&self) -> bool {
        self.distribution.is_some()
    }

    pub(super) fn published_installations(&self) -> Result<u64, String> {
        count_named_entries(&self.cache_root, COMPLETE_MARKER)
    }
}

#[derive(Debug)]
struct DistributionState {
    stop: Option<mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<Result<(), String>>>,
}

#[derive(Clone, Debug)]
struct DistributionClose {
    state: Rc<RefCell<DistributionState>>,
}

impl DistributionClose {
    fn stop(&self) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "managed SDK loopback distribution is already borrowed".to_owned())?;
        let Some(stop) = state.stop.take() else {
            return Ok(());
        };
        let _ = stop.send(());
        let worker = state
            .worker
            .take()
            .ok_or_else(|| "managed SDK loopback distribution lost its worker handle".to_owned())?;
        worker
            .join()
            .map_err(|_| "managed SDK loopback distribution worker panicked".to_owned())?
    }
}

#[derive(Debug)]
struct LoopbackDistribution {
    requests: Arc<AtomicU64>,
    reject_requests: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    close: DistributionClose,
}

impl LoopbackDistribution {
    fn start(body: Vec<u8>) -> Result<Self, String> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("bind managed SDK loopback distribution: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("configure managed SDK loopback listener: {error}"))?;
        let requests = Arc::new(AtomicU64::new(0));
        let reject_requests = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));
        let (stop_tx, stop_rx) = mpsc::channel();
        let worker_requests = Arc::clone(&requests);
        let worker_reject_requests = Arc::clone(&reject_requests);
        let worker_failure = Arc::clone(&failure);
        let worker = thread::spawn(move || {
            distribution_worker(
                listener,
                body,
                stop_rx,
                worker_requests,
                worker_reject_requests,
                worker_failure,
            )
        });
        Ok(Self {
            requests,
            reject_requests,
            failure,
            close: DistributionClose {
                state: Rc::new(RefCell::new(DistributionState {
                    stop: Some(stop_tx),
                    worker: Some(worker),
                })),
            },
        })
    }

    fn close_handle(&self) -> DistributionClose {
        self.close.clone()
    }

    fn stop(&self) -> Result<(), String> {
        self.close.stop()
    }

    fn request_count(&self) -> Result<u64, String> {
        if let Some(failure) = self
            .failure
            .lock()
            .map_err(|_| "managed SDK distribution failure lock was poisoned".to_owned())?
            .clone()
        {
            return Err(failure);
        }
        Ok(self.requests.load(Ordering::SeqCst))
    }
}

impl Drop for LoopbackDistribution {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn distribution_worker(
    listener: TcpListener,
    body: Vec<u8>,
    stop: mpsc::Receiver<()>,
    requests: Arc<AtomicU64>,
    reject_requests: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
) -> Result<(), String> {
    loop {
        if stop.try_recv().is_ok() {
            return Ok(());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Err(error) = serve_archive(stream, &body, &requests, &reject_requests) {
                    if let Ok(mut slot) = failure.lock() {
                        *slot = Some(error.clone());
                    }
                    return Err(error);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(2));
            }
            Err(error) => return Err(format!("accept managed SDK loopback request: {error}")),
        }
    }
}

fn serve_archive(
    mut stream: TcpStream,
    body: &[u8],
    requests: &AtomicU64,
    reject_requests: &AtomicBool,
) -> Result<(), String> {
    // BSD-derived hosts hand the accepted socket the listener's non-blocking
    // flag, which would make the read below report that it would block instead
    // of honouring the timeout, and one such answer ends the worker for good.
    stream
        .set_nonblocking(false)
        .map_err(|error| format!("configure managed SDK request socket: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| format!("set managed SDK request read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| format!("set managed SDK response write timeout: {error}"))?;
    let mut request = [0_u8; 8192];
    let mut length = 0;
    while length < request.len() && !request[..length].windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        let count = stream
            .read(&mut request[length..])
            .map_err(|error| format!("read managed SDK loopback request: {error}"))?;
        if count == 0 {
            break;
        }
        length += count;
    }
    let request =
        std::str::from_utf8(&request[..length]).map_err(|_| "managed SDK loopback request was not UTF-8".to_owned())?;
    let expected = format!("GET {DISTRIBUTION_PATH} HTTP/");
    if !request.starts_with(&expected) {
        return Err(format!(
            "managed SDK loopback received unexpected request line {:?}",
            request.lines().next()
        ));
    }
    requests.fetch_add(1, Ordering::SeqCst);
    let (status, body) = if reject_requests.load(Ordering::SeqCst) {
        ("503 Service Unavailable", &[][..])
    } else {
        ("200 OK", body)
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
        .map_err(|error| format!("write managed SDK loopback response: {error}"))
}

fn archive_bytes(root: &Path) -> Result<Vec<u8>, String> {
    let script = root.join("dotnet-10.0.403.sh");
    let contents =
        fs::read(&script).map_err(|error| format!("read managed SDK fixture script {}: {error}", script.display()))?;
    let entries = vec![
        TarEntry::executable("dotnet", contents),
        TarEntry::file(format!("sdk/{SDK_VERSION}/dotnet.dll"), Vec::new()),
        TarEntry::file(hostfxr_anchor()?, Vec::new()),
    ];
    let tar = fixture_tar(&entries)?;
    let mut encoder = GzBuilder::new().mtime(0).write(Vec::new(), Compression::default());
    encoder
        .write_all(&tar)
        .map_err(|error| format!("compress managed SDK fixture archive: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("finish managed SDK fixture archive: {error}"))
}

fn hostfxr_anchor() -> Result<String, String> {
    let library = match std::env::consts::OS {
        "linux" => "libhostfxr.so",
        "macos" => "libhostfxr.dylib",
        os => {
            return Err(format!(
                "managed SDK acceptance has no reviewed hostfxr library for {os}"
            ));
        }
    };
    Ok(format!("host/fxr/{SDK_VERSION}/{library}"))
}

fn count_named_entries(root: &Path, expected: &str) -> Result<u64, String> {
    count_tree(root, &|path| {
        path.file_name().and_then(std::ffi::OsStr::to_str) == Some(expected)
    })
}

fn count_tree(root: &Path, predicate: &impl Fn(&Path) -> bool) -> Result<u64, String> {
    let mut count = 0;
    for entry in fs::read_dir(root).map_err(|error| format!("read fixture tree {}: {error}", root.display()))? {
        let path = entry
            .map_err(|error| format!("enumerate fixture tree: {error}"))?
            .path();
        count += u64::from(predicate(&path));
        if path.is_dir() {
            count += count_tree(&path, predicate)?;
        }
    }
    Ok(count)
}
