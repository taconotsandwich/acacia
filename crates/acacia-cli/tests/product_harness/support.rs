use std::{
    fs,
    net::{TcpListener, UdpSocket},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

pub(super) struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    pub(super) fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    pub(super) fn assert_unchanged(&self) {
        let current = fs::read(&self.path).unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert_eq!(current, self.bytes, "test modified {}", self.path.display());
    }
}

#[allow(dead_code, reason = "only some targets poll generic deadline conditions")]
pub(super) fn wait_until(timeout: Duration, interval: Duration, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {timeout:?} waiting for condition"
        );
        thread::sleep(interval);
    }
}

#[allow(dead_code, reason = "only build and editor tests resolve import workers")]
pub(super) fn resolve_import_worker(cli_executable: &Path) -> PathBuf {
    for var in ["ACACIA_IMPORT_FIXTURE_WORKER_PATH", "ACACIA_IMPORT_WORKER_PATH"] {
        if let Some(path) = std::env::var_os(var)
            && !path.is_empty()
        {
            return PathBuf::from(path);
        }
    }
    let sibling = cli_executable.with_file_name(format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(
        sibling.is_file(),
        "missing import worker binary (set ACACIA_IMPORT_FIXTURE_WORKER_PATH or stage {})",
        sibling.display()
    );
    sibling
}

#[allow(dead_code, reason = "only build and editor tests stage import workers beside CLI")]
pub(super) fn stage_import_worker_beside(cli_executable: &Path) -> PathBuf {
    let source = resolve_import_worker(cli_executable);
    stage_import_worker_into(&source, cli_executable.parent().expect("executable has parent"))
}

/// A worker hashes its own executable as it starts, so the file another test's
/// worker runs from is left in place when it is already the one to stage.
#[allow(dead_code, reason = "only editor bundle tests stage import workers into custom dirs")]
pub(super) fn stage_import_worker_into(source: &Path, destination_dir: &Path) -> PathBuf {
    static STAGING: Mutex<()> = Mutex::new(());
    let _staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    let destination = destination_dir.join(format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX));
    if let Ok(staged) = fs::read(&destination)
        && fs::read(source).is_ok_and(|wanted| wanted == staged)
    {
        return destination;
    }
    fs::create_dir_all(destination_dir).unwrap_or_else(|error| panic!("create {}: {error}", destination_dir.display()));
    let staging = destination_dir.join(format!(".acacia-import-worker-{}.tmp", std::process::id()));
    if let Err(error) = fs::copy(source, &staging) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
    if let Err(error) = fs::rename(&staging, &destination) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
    destination
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Transport {
    Quic,
    WebSocket,
}

impl Transport {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Quic => "quic",
            Self::WebSocket => "websocket",
        }
    }
}

pub(super) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical workspace root")
}

pub(super) fn fixture_root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

pub(super) fn staging_directory(name: &str) -> tempfile::TempDir {
    let root = workspace_root().join("target/acacia-dev").join(name);
    fs::create_dir_all(&root).expect("product staging root");
    tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(root)
        .expect("product staging directory")
}

// Build output a local in-place `acacia build` leaves inside the fixture tree.
// It is gitignored, so neither `git status` nor the verifier's source-stability
// guard reports it, yet staging it hands the staged build a foreign
// configuration: an `obj/` from another output path makes MSBuild emit a second
// `TargetFrameworkAttribute` and the C# compile fails before any process is
// spawned. The fixture tracks no directory under these names.
const UNSTAGED_BUILD_OUTPUT: [&str; 4] = ["bin", "obj", "build", ".acacia-cache"];

pub(super) fn copy_dir_recursive(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap_or_else(|error| panic!("create {}: {error}", destination.display()));
    for entry in fs::read_dir(source).unwrap_or_else(|error| panic!("read {}: {error}", source.display())) {
        let entry = entry.expect("read fixture entry");
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if entry.file_type().expect("read fixture entry type").is_dir() {
            if UNSTAGED_BUILD_OUTPUT
                .iter()
                .any(|excluded| entry.file_name() == *excluded)
            {
                continue;
            }
            copy_dir_recursive(&source_path, &destination_path);
        } else {
            fs::copy(&source_path, &destination_path).unwrap_or_else(|error| {
                panic!(
                    "copy {} to {}: {error}",
                    source_path.display(),
                    destination_path.display()
                )
            });
        }
    }
}

pub(super) fn free_service_ports(transport: Transport) -> (u16, u16) {
    for _ in 0..32 {
        let http = TcpListener::bind(("127.0.0.1", 0)).expect("reserve ephemeral HTTP port");
        let http_port = http.local_addr().expect("read HTTP port").port();
        let network_port = match transport {
            Transport::Quic => UdpSocket::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral QUIC port")
                .local_addr()
                .expect("read QUIC port")
                .port(),
            Transport::WebSocket => TcpListener::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral WebSocket port")
                .local_addr()
                .expect("read WebSocket port")
                .port(),
        };
        if network_port != http_port {
            return (http_port, network_port);
        }
    }
    panic!("failed to reserve distinct HTTP and network ports");
}

pub(super) fn free_network_port_except(transport: Transport, excluded: u16) -> u16 {
    for _ in 0..32 {
        let port = match transport {
            Transport::Quic => UdpSocket::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral QUIC port")
                .local_addr()
                .expect("read QUIC port")
                .port(),
            Transport::WebSocket => TcpListener::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral WebSocket port")
                .local_addr()
                .expect("read WebSocket port")
                .port(),
        };
        if port != excluded {
            return port;
        }
    }
    panic!("failed to reserve a network port distinct from {excluded}");
}
