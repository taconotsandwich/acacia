use std::cell::RefCell;
use std::fs;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use flate2::{Compression, GzBuilder};
use sha2::{Digest as _, Sha512};

use crate::scenario::{set_controlled_command_path, ScenarioScope};

pub(super) const SDK_VERSION: &str = "10.0.400";
const DISTRIBUTION_PATH: &str = "/dotnet-sdk.tar.gz";
const COMPLETE_MARKER: &str = ".acacia-dotnet-sdk-complete";
const ESCAPE_FILE: &str = "managed-sdk-escape";
const SPEC_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_SDK_SPEC";
const CACHE_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_SDK_CACHE";
const DOTNET_LOG_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_LOG";
const POISON_LOG_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_POISON_LOG";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ArchiveMutation {
    Valid,
    Sha512Mismatch,
    ParentTraversal,
    ReportedVersionMismatch,
}

impl ArchiveMutation {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "a mismatched SHA-512" => Ok(Self::Sha512Mismatch),
            "a parent traversal entry" => Ok(Self::ParentTraversal),
            "reported version 10.0.301" => Ok(Self::ReportedVersionMismatch),
            _ => Err(format!("unknown reviewed managed SDK mutation `{value}`")),
        }
    }
}

#[derive(Debug)]
pub(super) struct ManagedSdkFixture {
    workspace_root: PathBuf,
    cache_root: PathBuf,
    spec_path: PathBuf,
    dotnet_log: PathBuf,
    poison_log: PathBuf,
    poison_bin: PathBuf,
    distribution: Option<LoopbackDistribution>,
}

impl ManagedSdkFixture {
    pub(super) fn new(scope: &ScenarioScope) -> Result<Self, String> {
        let (workspace_root, _) = scope
            .workspace_paths()
            .ok_or_else(|| "managed SDK fixture requires an installed workspace".to_owned())?;
        let workspace_root = workspace_root.to_path_buf();
        let cache_root = workspace_root.join(".sdk-cache");
        fs::create_dir(&cache_root)
            .map_err(|error| format!("create managed SDK cache: {error}"))?;
        let poison_bin = workspace_root.join(".poison-bin");
        fs::create_dir(&poison_bin)
            .map_err(|error| format!("create managed SDK poison PATH: {error}"))?;
        let poison = poison_bin.join(format!("dotnet{}", std::env::consts::EXE_SUFFIX));
        fs::copy(workspace_root.join("poison-dotnet.sh"), &poison)
            .map_err(|error| format!("materialize poison dotnet: {error}"))?;
        make_executable(&poison)?;
        let dotnet_log = workspace_root.join(".dotnet-invocations.tsv");
        let poison_log = workspace_root.join(".poison-invocations.txt");
        fs::write(&dotnet_log, b"")
            .map_err(|error| format!("initialize managed SDK invocation log: {error}"))?;
        fs::write(&poison_log, b"")
            .map_err(|error| format!("initialize poison invocation log: {error}"))?;
        Ok(Self {
            spec_path: workspace_root.join(".sdk-spec.toml"),
            workspace_root,
            cache_root,
            dotnet_log,
            poison_log,
            poison_bin,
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

    pub(super) fn start_distribution(
        &mut self,
        scope: &mut ScenarioScope,
        mutation: ArchiveMutation,
    ) -> Result<(), String> {
        if self.distribution.is_some() {
            return Err("managed SDK distribution was configured more than once".to_owned());
        }
        let archive = archive_bytes(&self.workspace_root, mutation)?;
        let actual_sha512 = hex_digest(Sha512::digest(&archive));
        let advertised_sha512 = if mutation == ArchiveMutation::Sha512Mismatch {
            "0".repeat(128)
        } else {
            actual_sha512
        };
        let distribution = LoopbackDistribution::start(archive)?;
        let spec = format!(
            "schema = 1\nsdk_version = \"{SDK_VERSION}\"\n\n[[archives]]\nhost = \"{}\"\nformat = \"tar-gz\"\nurl = \"{}\"\nsha512 = \"{advertised_sha512}\"\n",
            reviewed_host()?,
            distribution.url(),
        );
        fs::write(&self.spec_path, spec)
            .map_err(|error| format!("write managed SDK acceptance spec: {error}"))?;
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

    pub(super) fn configure_command(
        &self,
        command: &mut std::process::Command,
        poison_path: bool,
    ) -> Result<(), String> {
        command
            .env(SPEC_ENV, &self.spec_path)
            .env(CACHE_ENV, &self.cache_root)
            .env(DOTNET_LOG_ENV, &self.dotnet_log)
            .env(POISON_LOG_ENV, &self.poison_log);
        if poison_path {
            set_controlled_command_path(command, std::slice::from_ref(&self.poison_bin))?;
        }
        Ok(())
    }

    pub(super) fn csharp_package(&self) -> PathBuf {
        self.workspace_root.join("packages/managed-csharp-package")
    }

    pub(super) fn managed_project(&self) -> PathBuf {
        self.workspace_root.join("managed-project")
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

    pub(super) fn canonical_cache_root(&self) -> Result<PathBuf, String> {
        self.cache_root
            .canonicalize()
            .map_err(|error| format!("canonicalize managed SDK cache: {error}"))
    }

    pub(super) fn is_published_root(&self, root: &Path, cache_root: &Path) -> bool {
        root.starts_with(cache_root) && root.join(COMPLETE_MARKER).is_file()
    }

    pub(super) fn partial_staging_artifacts(&self) -> Result<u64, String> {
        count_matching_entries(&self.cache_root, |name| {
            (name.starts_with(".acacia-dotnet-sdk-install-")
                || name.starts_with(".acacia-dotnet-sdk-archive-"))
                && name.ends_with(".tmp")
        })
    }

    pub(super) fn escape_entries(&self) -> Result<u64, String> {
        count_named_entries(&self.workspace_root, ESCAPE_FILE)
    }

    pub(super) fn poison_invocations(&self) -> Result<u64, String> {
        count_nonempty_lines(&self.poison_log)
    }

    pub(super) fn poison_executable(&self) -> PathBuf {
        self.poison_bin
            .join(format!("dotnet{}", std::env::consts::EXE_SUFFIX))
    }

    pub(super) fn dotnet_invocations(&self) -> Result<Vec<DotnetInvocation>, String> {
        let text = fs::read_to_string(&self.dotnet_log)
            .map_err(|error| format!("read managed host invocation log: {error}"))?;
        text.lines()
            .filter(|line| !line.is_empty())
            .map(DotnetInvocation::parse)
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct DotnetInvocation {
    pub(super) executable: PathBuf,
    pub(super) dotnet_root: PathBuf,
    pub(super) arguments: String,
}

impl DotnetInvocation {
    fn parse(line: &str) -> Result<Self, String> {
        let mut fields = line.splitn(3, '\t');
        let executable = fields.next().unwrap_or_default();
        let dotnet_root = fields.next().unwrap_or_default();
        let arguments = fields.next().unwrap_or_default();
        if executable.is_empty() || dotnet_root.is_empty() {
            return Err(format!("invalid managed host invocation record `{line}`"));
        }
        Ok(Self {
            executable: PathBuf::from(executable),
            dotnet_root: PathBuf::from(dotnet_root),
            arguments: arguments.to_owned(),
        })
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
    address: std::net::SocketAddr,
    requests: Arc<AtomicU64>,
    reject_requests: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    close: DistributionClose,
}

impl LoopbackDistribution {
    fn start(body: Vec<u8>) -> Result<Self, String> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("bind managed SDK loopback distribution: {error}"))?;
        let address = listener
            .local_addr()
            .map_err(|error| format!("read managed SDK loopback address: {error}"))?;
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
            address,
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

    fn url(&self) -> String {
        format!("http://{}{}", self.address, DISTRIBUTION_PATH)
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
    while length < request.len()
        && !request[..length]
            .windows(4)
            .any(|bytes| bytes == b"\r\n\r\n")
    {
        let count = stream
            .read(&mut request[length..])
            .map_err(|error| format!("read managed SDK loopback request: {error}"))?;
        if count == 0 {
            break;
        }
        length += count;
    }
    let request = std::str::from_utf8(&request[..length])
        .map_err(|_| "managed SDK loopback request was not UTF-8".to_owned())?;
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
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
        .map_err(|error| format!("write managed SDK loopback response: {error}"))
}

fn archive_bytes(root: &Path, mutation: ArchiveMutation) -> Result<Vec<u8>, String> {
    let script = match mutation {
        ArchiveMutation::ReportedVersionMismatch => root.join("dotnet-10.0.301.sh"),
        ArchiveMutation::Valid
        | ArchiveMutation::Sha512Mismatch
        | ArchiveMutation::ParentTraversal => root.join("dotnet-10.0.400.sh"),
    };
    let contents = fs::read(&script).map_err(|error| {
        format!(
            "read managed SDK fixture script {}: {error}",
            script.display()
        )
    })?;
    let entries = if mutation == ArchiveMutation::ParentTraversal {
        vec![TarEntry::executable(
            "../../../../../managed-sdk-escape",
            contents,
        )]
    } else {
        vec![
            TarEntry::executable("dotnet", contents),
            TarEntry::file(format!("sdk/{SDK_VERSION}/dotnet.dll"), Vec::new()),
            TarEntry::file(hostfxr_anchor()?, Vec::new()),
        ]
    };
    let tar = fixture_tar(&entries)?;
    let mut encoder = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::default());
    encoder
        .write_all(&tar)
        .map_err(|error| format!("compress managed SDK fixture archive: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("finish managed SDK fixture archive: {error}"))
}

struct TarEntry {
    path: String,
    contents: Vec<u8>,
    mode: u64,
}

impl TarEntry {
    fn executable(path: impl Into<String>, contents: Vec<u8>) -> Self {
        Self {
            path: path.into(),
            contents,
            mode: 0o755,
        }
    }

    fn file(path: impl Into<String>, contents: Vec<u8>) -> Self {
        Self {
            path: path.into(),
            contents,
            mode: 0o644,
        }
    }
}

fn fixture_tar(entries: &[TarEntry]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    for entry in entries {
        append_tar_entry(&mut tar, entry)?;
    }
    tar.resize(tar.len() + 1024, 0);
    Ok(tar)
}

fn append_tar_entry(tar: &mut Vec<u8>, entry: &TarEntry) -> Result<(), String> {
    let path = &entry.path;
    if path.len() > 100 {
        return Err("managed SDK fixture tar path exceeds 100 bytes".to_owned());
    }
    let mut header = [0_u8; 512];
    header[..path.len()].copy_from_slice(path.as_bytes());
    write_octal(&mut header[100..108], entry.mode)?;
    write_octal(&mut header[108..116], 0)?;
    write_octal(&mut header[116..124], 0)?;
    write_octal(&mut header[124..136], entry.contents.len() as u64)?;
    write_octal(&mut header[136..148], 0)?;
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let checksum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let encoded = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(encoded.as_bytes());
    tar.extend_from_slice(&header);
    tar.extend_from_slice(&entry.contents);
    let padded = entry.contents.len().div_ceil(512) * 512;
    tar.resize(tar.len() + padded - entry.contents.len(), 0);
    Ok(())
}

fn write_octal(field: &mut [u8], value: u64) -> Result<(), String> {
    let width = field.len().saturating_sub(1);
    let encoded = format!("{value:0width$o}\0");
    if encoded.len() != field.len() {
        return Err(format!(
            "tar value {value} does not fit {} bytes",
            field.len()
        ));
    }
    field.copy_from_slice(encoded.as_bytes());
    Ok(())
}

fn reviewed_host() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("linux-x64"),
        ("linux", "aarch64") => Ok("linux-arm64"),
        ("macos", "x86_64") => Ok("osx-x64"),
        ("macos", "aarch64") => Ok("osx-arm64"),
        (os, arch) => Err(format!(
            "managed SDK acceptance has no reviewed Unix host for {os}/{arch}"
        )),
    }
}

fn hostfxr_anchor() -> Result<String, String> {
    let library = match std::env::consts::OS {
        "linux" => "libhostfxr.so",
        "macos" => "libhostfxr.dylib",
        os => {
            return Err(format!(
                "managed SDK acceptance has no reviewed hostfxr library for {os}"
            ))
        }
    };
    Ok(format!("host/fxr/{SDK_VERSION}/{library}"))
}

fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = path
            .metadata()
            .map_err(|error| format!("inspect fixture executable permissions: {error}"))?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions)
            .map_err(|error| format!("set fixture executable permissions: {error}"))?;
    }
    Ok(())
}

fn count_nonempty_lines(path: &Path) -> Result<u64, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("read fixture log {}: {error}", path.display()))?;
    Ok(text.lines().filter(|line| !line.is_empty()).count() as u64)
}

fn count_named_entries(root: &Path, expected: &str) -> Result<u64, String> {
    count_tree(root, &|path| {
        path.file_name().and_then(std::ffi::OsStr::to_str) == Some(expected)
    })
}

fn count_matching_entries(root: &Path, predicate: impl Fn(&str) -> bool) -> Result<u64, String> {
    count_tree(root, &|path| {
        path.file_name()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(&predicate)
    })
}

fn count_tree(root: &Path, predicate: &impl Fn(&Path) -> bool) -> Result<u64, String> {
    let mut count = 0;
    for entry in fs::read_dir(root)
        .map_err(|error| format!("read fixture tree {}: {error}", root.display()))?
    {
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

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    let mut encoded = String::with_capacity(bytes.as_ref().len() * 2);
    for byte in bytes.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}
