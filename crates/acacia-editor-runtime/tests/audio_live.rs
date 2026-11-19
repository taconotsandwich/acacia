//! The service through a real Play session and a real socket, spoken to as the
//! editor's client speaks to it. The game only answers while it runs, so each
//! exchange steps the backend.
//!
//! This has its own process because Play opens the process's single audio
//! output and a later session takes it over, which the crate's other tests
//! would notice. Here the sessions take turns among themselves.

#![cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-audio"
))]

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioCommandCaptureLog, AudioLiveCommand, AudioLiveEdit, AudioLiveErrorCode, AudioLiveOutcome,
    AudioLiveRequest, AudioLiveResponse,
};
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;
use serde::Deserialize;

const WORLD: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioLive"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Root"
dimension = "3d"
order = 0
"#;

fn output_turn() -> MutexGuard<'static, ()> {
    static OUTPUT: Mutex<()> = Mutex::new(());
    OUTPUT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_manifest(project: &Path, packages: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .unwrap();
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Published {
    address: SocketAddr,
    token: String,
}

fn endpoint_path(project: &Path) -> std::path::PathBuf {
    project.join("caches").join("audio_live.json")
}

fn published(project: &Path) -> Published {
    serde_json::from_slice(&std::fs::read(endpoint_path(project)).unwrap()).unwrap()
}

fn audio_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), "\"acacia-audio\"");
    project
}

fn play(project: &Path) -> RuntimePlayBackend {
    let mut backend = RuntimePlayBackend::new();
    let world: NodeFile = toml::from_str(WORLD).unwrap();
    backend.enter(&world, project).unwrap();
    backend
}

struct Peer {
    stream: TcpStream,
    token: String,
    next: u64,
}

impl Peer {
    fn connect(address: SocketAddr, token: &str) -> Self {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_nonblocking(true).unwrap();
        Self {
            stream,
            token: token.to_owned(),
            next: 0,
        }
    }

    /// Send one request and run the game until the answer is in.
    fn ask(
        &mut self,
        backend: &mut RuntimePlayBackend,
        command: AudioLiveCommand,
    ) -> AudioLiveResponse {
        self.next += 1;
        let body = serde_json::to_vec(&AudioLiveRequest {
            id: self.next,
            token: self.token.clone(),
            command,
        })
        .unwrap();
        self.stream
            .write_all(&(body.len() as u32).to_le_bytes())
            .unwrap();
        self.stream.write_all(&body).unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut bytes = Vec::new();
        let mut chunk = [0; 16 * 1024];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(0) => panic!("The service closed the connection"),
                Ok(read) => bytes.extend_from_slice(&chunk[..read]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "The service never answered");
                    backend.step(1).unwrap();
                }
                Err(error) => panic!("{error}"),
            }
            if let Some(length) = bytes
                .first_chunk::<4>()
                .map(|header| u32::from_le_bytes(*header) as usize)
                && bytes.len() >= 4 + length
            {
                let response: AudioLiveResponse =
                    serde_json::from_slice(&bytes[4..4 + length]).unwrap();
                assert_eq!(response.id, self.next);
                return response;
            }
        }
    }

    fn inspect(&mut self, backend: &mut RuntimePlayBackend) -> u64 {
        let response = self.ask(backend, AudioLiveCommand::Inspect);
        assert!(
            matches!(response.outcome, AudioLiveOutcome::Snapshot { .. }),
            "{:?}",
            response.outcome
        );
        assert_ne!(response.runtime, 0);
        response.runtime
    }

    /// The peer has closed: the read ends rather than waiting.
    fn assert_closed(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut chunk = [0; 1024];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(0) => return,
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "The connection stayed open");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return,
            }
        }
    }
}

fn master_volume(runtime: u64) -> AudioLiveCommand {
    AudioLiveCommand::Edit {
        runtime,
        edit: AudioLiveEdit::MasterVolume { volume: 0.5 },
    }
}

#[test]
fn play_serves_the_game_audio_and_stop_closes_it() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());

    let endpoint = published(project.path());
    assert!(endpoint.address.ip().is_loopback());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(endpoint_path(project.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let leftovers: Vec<_> = std::fs::read_dir(project.path().join("caches"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, ["audio_live.json"]);

    let mut peer = Peer::connect(endpoint.address, &endpoint.token);
    let runtime = peer.inspect(&mut backend);
    let answer = peer.ask(&mut backend, master_volume(runtime));
    assert!(
        matches!(answer.outcome, AudioLiveOutcome::Applied { .. }),
        "{:?}",
        answer.outcome
    );

    backend.exit().unwrap();
    assert!(
        !endpoint_path(project.path()).exists(),
        "Stop takes the endpoint away"
    );
    peer.assert_closed();
    assert!(
        TcpStream::connect(endpoint.address).is_err(),
        "Stop closes the listener"
    );
}

#[test]
fn each_play_is_a_new_service_that_refuses_the_last_one_identity() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let first = published(project.path());
    let first_runtime = Peer::connect(first.address, &first.token).inspect(&mut backend);
    backend.exit().unwrap();

    let mut backend = play(project.path());
    let second = published(project.path());
    assert_ne!(second.token, first.token);

    let mut stale_token = Peer::connect(second.address, &first.token);
    let refused = stale_token.ask(&mut backend, AudioLiveCommand::Inspect);
    assert!(
        matches!(
            refused.outcome,
            AudioLiveOutcome::Error {
                code: AudioLiveErrorCode::Unauthorized,
                ..
            }
        ),
        "{:?}",
        refused.outcome
    );

    let mut peer = Peer::connect(second.address, &second.token);
    let runtime = peer.inspect(&mut backend);
    assert_ne!(runtime, first_runtime);
    let stale = peer.ask(&mut backend, master_volume(first_runtime));
    assert_eq!(stale.runtime, runtime);
    assert!(
        matches!(
            stale.outcome,
            AudioLiveOutcome::Error {
                code: AudioLiveErrorCode::StaleRuntime,
                ..
            }
        ),
        "{:?}",
        stale.outcome
    );
    backend.exit().unwrap();
    assert!(!endpoint_path(project.path()).exists());
}

#[test]
fn a_project_without_the_audio_package_serves_nothing() {
    let _turn = output_turn();
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), "");
    let mut backend = play(project.path());
    assert!(!endpoint_path(project.path()).exists());
    backend.exit().unwrap();
}

#[test]
fn a_service_that_cannot_publish_leaves_play_running() {
    let _turn = output_turn();
    let project = audio_project();
    // A directory in the way refuses the rename, and leaves the imports Play opens
    // beside it alone.
    let in_the_way = endpoint_path(project.path());
    std::fs::create_dir_all(&in_the_way).unwrap();
    let mut backend = play(project.path());
    backend.step(1).unwrap();
    assert!(in_the_way.is_dir());
    backend.exit().unwrap();
}

#[test]
fn a_stale_endpoint_from_a_crash_is_written_over() {
    let _turn = output_turn();
    let project = audio_project();
    std::fs::create_dir_all(project.path().join("caches")).unwrap();
    std::fs::write(
        endpoint_path(project.path()),
        br#"{"address":"127.0.0.1:1","token":"from a session that crashed"}"#,
    )
    .unwrap();
    let mut backend = play(project.path());
    let endpoint = published(project.path());
    assert_ne!(endpoint.token, "from a session that crashed");
    Peer::connect(endpoint.address, &endpoint.token).inspect(&mut backend);
    backend.exit().unwrap();
}

fn capture_edit(operation: &str) -> AudioLiveEdit {
    serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": {"operation": operation},
    }))
    .unwrap()
}

fn captures_in(project: &Path) -> Vec<std::path::PathBuf> {
    let mut logs: Vec<_> = std::fs::read_dir(project.join("caches").join("audio_captures"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    logs.sort();
    logs
}

#[test]
fn play_keeps_a_log_of_each_capture_and_closes_a_running_one_on_stop() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let endpoint = published(project.path());
    let mut peer = Peer::connect(endpoint.address, &endpoint.token);
    let runtime = peer.inspect(&mut backend);
    let mut edit = |backend: &mut RuntimePlayBackend, operation: &str| {
        peer.ask(
            backend,
            AudioLiveCommand::Edit {
                runtime,
                edit: capture_edit(operation),
            },
        )
        .outcome
    };

    let refused = edit(&mut backend, "stop_capture");
    assert!(
        matches!(&refused, AudioLiveOutcome::Error { message, .. } if message.contains("no capture is running")),
        "{refused:?}"
    );
    let started = edit(&mut backend, "start_capture");
    assert!(
        matches!(started, AudioLiveOutcome::Applied { .. }),
        "{started:?}"
    );
    let again = edit(&mut backend, "start_capture");
    assert!(
        matches!(&again, AudioLiveOutcome::Error { message, .. } if message.contains("already running")),
        "{again:?}"
    );
    backend.step(1).unwrap();
    let stopped = edit(&mut backend, "stop_capture");
    assert!(
        matches!(stopped, AudioLiveOutcome::Applied { .. }),
        "{stopped:?}"
    );

    let started = edit(&mut backend, "start_capture");
    assert!(
        matches!(started, AudioLiveOutcome::Applied { .. }),
        "{started:?}"
    );
    backend.step(1).unwrap();
    backend.exit().unwrap();

    let logs = captures_in(project.path());
    assert_eq!(logs.len(), 2, "{logs:?}");
    for path in &logs {
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("play-") && name.ends_with(".json"),
            "{name}"
        );
        let log: AudioCommandCaptureLog =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert!(!log.status.recording, "{name}");
    }
}
