use std::io::{BufReader, Write, stdin};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_ecs::World;
#[cfg(test)]
use acacia_editor_play::backend_contract::minimal_node;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{
    GraphRevision, InspectionIdentity, InspectionProvider, InspectionRecord, InspectionRequest, InspectionUnavailable,
    PlaySessionId,
};
#[cfg(test)]
use tempfile::TempDir;
use uuid::Uuid;

use super::runtime_api::serve;

const INSPECTION_FIXTURE_MANIFEST_SCHEMA: u32 = 0;

/// Set for the helper case, so a run that includes ignored tests skips it.
#[cfg(test)]
pub(super) const CHILD_VAR: &str = "ACACIA_INSPECTION_FIXTURE_CHILD";
#[cfg(test)]
pub(super) const HELPER: &str = "tests::inspection::fixture_play_child";
/// The helper's wire. The test harness prints to stdout, so the script moves the
/// wire off it, and stdout goes nowhere.
#[cfg(test)]
pub(super) const WIRE_FD: i32 = 9;
/// Long enough to start a process and enter a world on a loaded machine.
pub(super) const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) const DOMAIN: &str = "fixture";
pub(super) const GRAPH: Uuid = Uuid::from_u128(0x0f1c_0001);
pub(super) const REVISION: u64 = 7;
pub(super) const SOURCE_NODE: Uuid = Uuid::from_u128(0x0f1c_0002);
pub(super) const EXIT_STATUS: i32 = 7;

pub(super) const QUERY_EXIT: &[u8] = b"exit";
pub(super) const QUERY_HANG: &[u8] = b"hang";
pub(super) const QUERY_REFUSE: &[u8] = b"refuse";
/// Bytes a text format could not carry, and the byte that ends a frame.
pub(super) const PAYLOAD_HEADER: [u8; 3] = [0xff, b'\n', 0x00];

/// A small domain: the query names a node of the running world, and the record
/// says which process captured it and how many captures that process has made.
#[derive(Default)]
pub(super) struct FixtureProvider {
    captures: AtomicU32,
}

impl InspectionProvider for FixtureProvider {
    fn domain(&self) -> &str {
        DOMAIN
    }

    fn capture(
        &self,
        world: &World,
        query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        match query {
            QUERY_EXIT => std::process::exit(EXIT_STATUS),
            QUERY_HANG => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            QUERY_REFUSE => return Err(InspectionProviderError::Domain("the fixture refuses".into())),
            _ => {}
        }
        let id: Uuid = std::str::from_utf8(query)
            .map_err(|error| InspectionProviderError::InvalidQuery(Box::new(error)))?
            .parse()
            .map_err(|error: uuid::Error| InspectionProviderError::InvalidQuery(Box::new(error)))?;
        let entity = world
            .lookup_by_id(id)
            .ok_or_else(|| InspectionProviderError::MissingState(format!("no entity {id}")))?;
        let captures = self.captures.fetch_add(1, Ordering::SeqCst) + 1;
        let mut payload = PAYLOAD_HEADER.to_vec();
        payload.extend_from_slice(&captures.to_le_bytes());
        payload.extend_from_slice(&std::process::id().to_le_bytes());
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: world
                    .get_entity_id(entity)
                    .ok_or_else(|| InspectionProviderError::MissingState("an entity without id".to_owned()))?,
                graph_revision: Some(GraphRevision {
                    graph: GRAPH,
                    revision: REVISION,
                }),
                execution: Some(u64::from(captures)),
                source_node: Some(SOURCE_NODE),
            },
            payload,
        }])
    }
}

/// What a fixture payload says, once its bytes are shown to have arrived intact.
#[cfg(test)]
pub(super) struct Capture {
    pub(super) count: u32,
    pub(super) process: u32,
}

#[cfg(test)]
pub(super) fn read_payload(record: &InspectionRecord) -> Capture {
    let (header, rest) = record.payload.split_at(PAYLOAD_HEADER.len());
    assert_eq!(header, PAYLOAD_HEADER, "the payload must arrive intact");
    let (count, process) = rest.split_at(4);
    Capture {
        count: u32::from_le_bytes(count.try_into().expect("a capture count")),
        process: u32::from_le_bytes(process.try_into().expect("a process id")),
    }
}

pub(super) fn serve_child(wire: impl Write) {
    // The child serves only the fixture's own provider, so an empty registry does,
    // as the benchmark executable and as the unit-test helper alike.
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let mut backend = RuntimePlayBackend::new(&[]).with_inspection_provider(FixtureProvider::default());
    serve::run(BufReader::new(stdin()), wire, &mut backend, RuntimeRole::Client, None)
        .expect("the service loop must serve until the host is done");
}

fn ensure_empty_editor_manifest(project: &Path) {
    let target = acacia_asset::ImportTarget::editor();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project).expect("begin empty import store");
    if write.manifest(&target).is_none() {
        let _ = write.manifest_mut(&target);
        write.commit().expect("commit empty editor manifest");
    }
}

/// A process serving [`fixture_play_child`], behind the proxy the editor uses.
#[cfg(test)]
pub(super) fn fixture_child(project: &TempDir) -> IpcPlayBackend {
    ensure_empty_editor_manifest(project.path());
    let script = project.path().join("fixture-child.sh");
    let test_binary = std::env::current_exe().expect("a test binary must know its path");
    acacia_process_supervisor::write_executable(
        &script,
        format!(
            "#!/bin/sh\n{CHILD_VAR}=1 exec '{}' --exact {HELPER} --ignored --nocapture \
             {WIRE_FD}>&1 >/dev/null\n",
            test_binary.display()
        )
        .as_bytes(),
    )
    .expect("write the executable");
    IpcPlayBackend::spawn_with_timeout(&script, CHILD_TIMEOUT).expect("the fixture child must spawn")
}

pub(super) fn asking(session: PlaySessionId, query: &[u8]) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: DOMAIN.to_owned(),
        query: query.to_vec(),
    }
}

#[cfg(test)]
pub(super) fn asking_for_the_root(session: PlaySessionId) -> InspectionRequest {
    asking(session, minimal_node().id.to_string().as_bytes())
}

/// A fixture child in a session of the minimal world.
#[cfg(test)]
pub(super) fn entered(project: &TempDir) -> (IpcPlayBackend, PlaySessionId) {
    enter(fixture_child(project), project.path())
}

pub(super) fn entered_with_script(project: &Path, script: &Path) -> (IpcPlayBackend, PlaySessionId) {
    let backend =
        IpcPlayBackend::spawn_with_timeout(script, CHILD_TIMEOUT).expect("the prepared fixture child must spawn");
    enter(backend, project)
}

fn enter(mut backend: IpcPlayBackend, project: &Path) -> (IpcPlayBackend, PlaySessionId) {
    ensure_empty_editor_manifest(project);
    backend
        .enter(PlaySessionStart::new(&minimal_world(), project))
        .expect("the fixture child must enter the world");
    let session = backend
        .inspection_session()
        .expect("an entered child must report its session");
    (backend, session)
}

pub(super) fn deadline(mut backend: IpcPlayBackend, session: PlaySessionId, timed: bool) -> Duration {
    let (completed, completion) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        backend.set_deadline(Instant::now() + Duration::from_secs(2));
        let started = timed.then(Instant::now);
        let reply = backend.inspect(asking(session, QUERY_HANG));
        let elapsed = started.map_or(Duration::ZERO, |started| started.elapsed());
        assert!(
            matches!(reply, Err(InspectionUnavailable::SessionEnded { .. })),
            "the request must end with the session, got {reply:?}"
        );
        assert_eq!(backend.inspection_session(), None);
        let status = backend
            .shutdown()
            .expect("hung inspection cleanup")
            .expect("hung child was reaped");
        assert!(!status.success(), "hung child must have been terminated");
        let _ = completed.send(elapsed);
    });
    let elapsed = completion
        .recv_timeout(Duration::from_secs(120))
        .expect("inspection deadline hang watchdog expired");
    worker.join().expect("inspection workload thread");
    elapsed
}

fn launcher(destination: &Path) -> String {
    let child = destination.join("inspection-child");
    format!(
        "#!/bin/sh\nexec '{}' child\n",
        child.display().to_string().replace('\'', "'\"'\"'")
    )
}

pub(super) fn prepare(destination: &Path, executable: &Path) -> Result<(), String> {
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let child = destination.join("inspection-child");
    std::fs::copy(executable, &child).map_err(|error| error.to_string())?;
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o755)).map_err(|error| error.to_string())?;
    let script = launcher(destination);
    acacia_process_supervisor::write_executable(&destination.join("inspection-child.sh"), script.as_bytes())
        .expect("write the executable");
    let manifest = serde_json::json!({
        "schema": INSPECTION_FIXTURE_MANIFEST_SCHEMA,
        "child_sha256": acacia_asset::hash_bytes(&std::fs::read(&child).map_err(|error| error.to_string())?).to_string(),
        "script": script,
    });
    std::fs::write(
        destination.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .map_err(|error| error.to_string())
}

pub(super) fn validated_script(destination: &Path) -> std::path::PathBuf {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(destination.join("manifest.json")).expect("inspection fixture manifest"))
            .expect("decode inspection fixture manifest");
    assert_eq!(manifest["schema"], INSPECTION_FIXTURE_MANIFEST_SCHEMA);
    let driver = std::env::current_exe().expect("retained inspection driver");
    assert_eq!(
        manifest["child_sha256"],
        acacia_asset::hash_bytes(&std::fs::read(driver).expect("retained driver bytes")).to_string(),
        "inspection child must match its prepared driver"
    );
    assert_eq!(manifest["script"], launcher(destination));
    let child = destination.join("inspection-child");
    assert_eq!(
        manifest["child_sha256"],
        acacia_asset::hash_bytes(&std::fs::read(child).expect("retained inspection child")).to_string()
    );
    let script = destination.join("inspection-child.sh");
    assert_eq!(
        manifest["script"],
        std::fs::read_to_string(&script).expect("retained inspection launcher")
    );
    script
}
