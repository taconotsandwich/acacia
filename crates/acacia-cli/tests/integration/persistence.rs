use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{
    cli_support::{CargoLockSnapshot, acacia_bin, decode_hex, sha256_hex, wait_until},
    export_support::wait_showing_stages,
    process::ProcessGuard,
    support,
};

const SAVE_MAGIC: &[u8; 4] = b"ACSV";
const REVIEWED_FORMAT: u32 = 0;
const REVIEWED_DATA_VERSION: u32 = 0;
const BUILD_TIMEOUT: Duration = Duration::from_secs(900);
const STEP_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
struct LivePersistenceState {
    level: String,
    score: i64,
    health: i64,
    inventory: Vec<String>,
}

impl LivePersistenceState {
    fn reviewed() -> Self {
        Self {
            level: "forest-temple".to_owned(),
            score: 4_200,
            health: 87,
            inventory: vec![
                "bronze-key".to_owned(),
                "healing-herb".to_owned(),
                "moon-shard".to_owned(),
            ],
        }
    }

    fn sentinel() -> Self {
        Self {
            level: "sentinel-level".to_owned(),
            score: -11,
            health: 1,
            inventory: vec!["sentinel-item".to_owned()],
        }
    }

    fn fields(&self) -> Table {
        Table::from([
            ("health".to_owned(), Value::Integer(self.health)),
            (
                "inventory".to_owned(),
                Value::Array(self.inventory.iter().cloned().map(Value::String).collect()),
            ),
            ("level".to_owned(), Value::String(self.level.clone())),
            ("score".to_owned(), Value::Integer(self.score)),
        ])
    }
}

#[derive(Clone, Debug, Deserialize)]
struct ReportedSlot {
    name: String,
    data_version: i32,
    timestamp_unix_seconds: i64,
    metadata: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
struct ProbeStateReport {
    phase: String,
    seq: u64,
    outcome: Option<String>,
    live_state: LivePersistenceState,
    slots: Option<Vec<ReportedSlot>>,
}

struct PreparedServer {
    _stage: tempfile::TempDir,
    executable: PathBuf,
}

fn prepared_server() -> &'static PreparedServer {
    static PREPARED: OnceLock<PreparedServer> = OnceLock::new();
    PREPARED.get_or_init(|| {
        support::stage_import_worker_beside(Path::new(acacia_bin()));

        let workspace = support::workspace_root();
        let lock = CargoLockSnapshot::capture(&workspace);
        let stage = support::staging_directory("persistence-state-server");
        let project = stage.path().join("persistence-state");
        support::copy_dir_recursive(&support::fixture_root("persistence_state"), &project);

        let script_manifest_path = project.join("assets/scripts/rust/Cargo.toml");
        let facade_path = workspace.join("crates/acacia");
        let original = fs::read_to_string(&script_manifest_path)
            .unwrap_or_else(|error| panic!("read {}: {error}", script_manifest_path.display()));
        let rewritten = original.replace(
            "../../../../../../../crates/acacia",
            &facade_path.to_string_lossy().replace('\\', "/"),
        );
        fs::write(&script_manifest_path, rewritten)
            .unwrap_or_else(|error| panic!("write {}: {error}", script_manifest_path.display()));

        let log_dir = stage.path().join("build-logs");
        fs::create_dir_all(&log_dir).expect("create build logs directory");
        let mut command = Command::new(acacia_bin());
        command
            .env_remove("CARGO_BUILD_TARGET")
            .args(["build", "--project"])
            .arg(&project)
            .args(["--profile", "dev", "--role", "server"]);
        let mut build = ProcessGuard::spawn_command(
            command,
            Path::new(acacia_bin()),
            &project,
            &log_dir,
            "acacia-build-server",
            &[],
        );
        let status = wait_showing_stages(&mut build, BUILD_TIMEOUT)
            .unwrap_or_else(|| panic!("acacia build --role server timed out\n{}", build.logs()));
        assert!(
            status.success(),
            "acacia build --role server failed ({status})\n{}",
            build.logs()
        );
        lock.assert_unchanged();

        let executable = locate_server_executable(&project);
        PreparedServer {
            _stage: stage,
            executable,
        }
    })
}

fn locate_server_executable(project: &Path) -> PathBuf {
    let builds_dir = project.join("builds/server");
    let binary_name = format!("persistence-stateServer{}", std::env::consts::EXE_SUFFIX);
    for entry in fs::read_dir(&builds_dir).unwrap_or_else(|error| panic!("read {}: {error}", builds_dir.display())) {
        let entry = entry.expect("builds entry");
        let candidate = entry.path().join("dev/linked").join(&binary_name);
        if candidate.is_file() {
            return candidate;
        }
    }
    panic!(
        "built server executable {binary_name} not found under {}",
        builds_dir.display()
    );
}

struct RunningGame {
    _run_root: tempfile::TempDir,
    data_home: PathBuf,
    control_dir: PathBuf,
    process: ProcessGuard,
    next_seq: u64,
}

impl RunningGame {
    fn start(mode: &str, pre_seeded_slot_0: Option<&[u8]>) -> Self {
        let server = prepared_server();
        let run_root = tempfile::tempdir().expect("create persistence test run tempdir");
        let data_home = run_root.path().join("xdg-data");
        let control_dir = run_root.path().join("control");
        let log_dir = run_root.path().join("logs");
        fs::create_dir_all(&data_home).expect("create xdg-data");
        fs::create_dir_all(&control_dir).expect("create control dir");
        fs::create_dir_all(&log_dir).expect("create logs dir");
        fs::write(control_dir.join("mode.txt"), mode).expect("write mode.txt");

        if let Some(bytes) = pre_seeded_slot_0 {
            let slot_path = data_home.join("persistence-state/saves/slot_0.bin");
            fs::create_dir_all(slot_path.parent().expect("slot parent")).expect("create saves directory");
            fs::write(&slot_path, bytes).expect("seed slot_0.bin");
        }

        let working_dir = server.executable.parent().expect("server executable parent dir");
        let mut command = Command::new(&server.executable);
        command.env_remove("ACACIA_HOME");
        command.env("XDG_DATA_HOME", &data_home);
        command.env("ACACIA_PERSISTENCE_CONTROL_DIR", &control_dir);
        let process = ProcessGuard::spawn_command(
            command,
            &server.executable,
            working_dir,
            &log_dir,
            "persistence-server",
            &[],
        );

        let mut game = Self {
            _run_root: run_root,
            data_home,
            control_dir,
            process,
            next_seq: 1,
        };
        let ready = game.wait_for_seq(0);
        assert_eq!(ready.phase, "ready");
        game
    }

    fn slot_0_path(&self) -> PathBuf {
        self.data_home.join("persistence-state/saves/slot_0.bin")
    }

    fn current_state(&self) -> ProbeStateReport {
        let raw = fs::read_to_string(self.control_dir.join("state.json")).expect("read state.json");
        serde_json::from_str(&raw).expect("parse state.json")
    }

    fn send_command(&mut self, op: &str, metadata: Option<BTreeMap<&str, &str>>) -> ProbeStateReport {
        let seq = self.next_seq;
        self.next_seq += 1;
        let payload = json!({
            "seq": seq,
            "op": op,
            "slot": "slot_0",
            "metadata": metadata,
        });
        let tmp = self.control_dir.join("command.tmp");
        fs::write(&tmp, serde_json::to_vec(&payload).expect("encode command")).expect("write command.tmp");
        fs::rename(&tmp, self.control_dir.join("command.json")).expect("publish command.json");
        self.wait_for_seq(seq)
    }

    fn wait_for_seq(&mut self, target_seq: u64) -> ProbeStateReport {
        let state_path = self.control_dir.join("state.json");
        wait_until(
            STEP_TIMEOUT,
            &format!("SaveProbe seq {target_seq}\n{}", self.process.logs()),
            || {
                if let Some(status) = self.process.wait_timeout(Duration::from_millis(1)) {
                    panic!(
                        "running persistence server exited prematurely ({status}) waiting for seq {target_seq}\n{}",
                        self.process.logs()
                    );
                }
                let Ok(raw) = fs::read_to_string(&state_path) else {
                    return None;
                };
                let report: ProbeStateReport = serde_json::from_str(&raw).ok()?;
                (report.seq >= target_seq).then_some(report)
            },
        )
    }

    fn finish(mut self) -> String {
        let logs = self.process.logs();
        let status = self.process.terminate(SHUTDOWN_TIMEOUT);
        assert!(
            status.success(),
            "server exited non-zero on shutdown ({status})\n{logs}"
        );
        logs
    }
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn saving_publishes_expected_semantic_state_without_mutating_live_state() {
    let mut game = RunningGame::start("semantic", None);
    let initial = game.current_state();
    assert_eq!(initial.live_state, LivePersistenceState::reviewed());

    let earliest_timestamp = current_unix_seconds();
    let mut metadata = BTreeMap::new();
    metadata.insert("character", "Aria");
    metadata.insert("checkpoint", "forest-gate");
    let after_save = game.send_command("save", Some(metadata));
    let latest_timestamp = current_unix_seconds();

    assert_eq!(after_save.outcome.as_deref(), Some("saved"));
    assert_eq!(
        after_save.live_state,
        LivePersistenceState::reviewed(),
        "saving must not mutate live game state"
    );

    let slot_bytes = fs::read(game.slot_0_path()).expect("read published saves/slot_0.bin");
    let inspected = inspect_reviewed_save(&slot_bytes).expect("inspect published ACSV save");
    assert_eq!(inspected.format, REVIEWED_FORMAT);
    assert_eq!(inspected.data_version, REVIEWED_DATA_VERSION);
    assert_eq!(inspected.thumbnail, None);
    assert!(
        inspected.timestamp_unix_seconds >= earliest_timestamp && inspected.timestamp_unix_seconds <= latest_timestamp,
        "timestamp {} outside expected window [{earliest_timestamp}, {latest_timestamp}]",
        inspected.timestamp_unix_seconds
    );
    let expected_metadata = BTreeMap::from([
        ("character".to_owned(), "Aria".to_owned()),
        ("checkpoint".to_owned(), "forest-gate".to_owned()),
    ]);
    assert_eq!(inspected.metadata, expected_metadata);
    assert_eq!(inspected.fields, LivePersistenceState::reviewed().fields());

    let slots = after_save.slots.expect("slots reported on save");
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].name, "slot_0");
    assert_eq!(slots[0].data_version, 0);
    assert_eq!(slots[0].timestamp_unix_seconds, inspected.timestamp_unix_seconds);
    assert_eq!(slots[0].metadata, expected_metadata);

    let logs = game.finish();
    assert!(
        logs.contains("SAVE_PROBE_STATE"),
        "missing stdout state output:\n{logs}"
    );
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn loading_independently_authored_save_replaces_live_sentinel_values() {
    let approved = read_approved_save_fixture();
    inspect_reviewed_save(&approved).expect("approved-save fixture must satisfy reviewed ACSV container");

    let mut game = RunningGame::start("sentinel", Some(&approved));
    let initial = game.current_state();
    assert_eq!(initial.live_state, LivePersistenceState::sentinel());

    let after_load = game.send_command("load", None);
    assert_eq!(after_load.outcome.as_deref(), Some("loaded"));
    assert_eq!(after_load.live_state, LivePersistenceState::reviewed());

    let logs = game.finish();
    assert!(
        logs.contains("forest-temple"),
        "missing loaded state in stdout:\n{logs}"
    );
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn corrupt_save_data_leaves_live_state_and_slot_bytes_unchanged() {
    let mut corrupt = read_approved_save_fixture();
    assert!(corrupt.pop().is_some(), "approved-save fixture cannot be empty");
    assert!(matches!(
        inspect_reviewed_save(&corrupt),
        Err(ReviewedSaveError::Malformed(_))
    ));
    let original_digest = sha256_hex(&corrupt);

    let mut game = RunningGame::start("sentinel", Some(&corrupt));
    let initial = game.current_state();
    assert_eq!(initial.live_state, LivePersistenceState::sentinel());

    let after_load = game.send_command("load", None);
    let outcome = after_load.outcome.as_deref().expect("load error outcome");
    assert!(
        outcome.starts_with("error: ") && outcome.contains("invalid persistence data"),
        "expected invalid persistence data diagnostic, got: {outcome}"
    );
    assert_eq!(after_load.live_state, LivePersistenceState::sentinel());

    let after_snapshot = game.send_command("snapshot", None);
    assert_eq!(after_snapshot.outcome.as_deref(), Some("snapshot"));
    assert_eq!(after_snapshot.live_state, LivePersistenceState::sentinel());

    let slot_after = fs::read(game.slot_0_path()).expect("read slot_0.bin after corrupt load");
    assert_eq!(slot_after, corrupt, "corrupt load mutated slot bytes on disk");
    assert_eq!(sha256_hex(&slot_after), original_digest);

    let _ = game.finish();
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn a_save_from_a_newer_data_version_rolls_back_atomically() {
    let newer_version = REVIEWED_DATA_VERSION + 1;
    let unsupported = with_data_version(&read_approved_save_fixture(), newer_version);
    assert_eq!(
        inspect_reviewed_save(&unsupported),
        Err(ReviewedSaveError::UnsupportedDataVersion {
            expected: REVIEWED_DATA_VERSION,
            actual: newer_version,
        })
    );
    let original_digest = sha256_hex(&unsupported);

    let mut game = RunningGame::start("sentinel", Some(&unsupported));
    let initial = game.current_state();
    assert_eq!(initial.live_state, LivePersistenceState::sentinel());

    let after_load = game.send_command("load", None);
    let outcome = after_load.outcome.as_deref().expect("newer data version error outcome");
    assert!(
        outcome.starts_with("error: ")
            && outcome.contains(&format!(
                "version {newer_version} is newer than {REVIEWED_DATA_VERSION}"
            )),
        "expected a diagnostic naming {newer_version} as newer than {REVIEWED_DATA_VERSION}, got: {outcome}"
    );
    assert_eq!(after_load.live_state, LivePersistenceState::sentinel());

    let after_snapshot = game.send_command("snapshot", None);
    assert_eq!(after_snapshot.outcome.as_deref(), Some("snapshot"));
    assert_eq!(after_snapshot.live_state, LivePersistenceState::sentinel());

    let slot_after = fs::read(game.slot_0_path()).expect("read slot_0.bin after newer data version load");
    assert_eq!(
        slot_after, unsupported,
        "newer data version load mutated slot bytes on disk"
    );
    assert_eq!(sha256_hex(&slot_after), original_digest);

    let _ = game.finish();
}

/// `save` written at `data_version`, as a newer build of the game writes it:
/// the version in the header and in the tree's `$version` key.
fn with_data_version(save: &[u8], data_version: u32) -> Vec<u8> {
    let inspected = inspect_save(save).expect("a well-formed save");
    let mut fields = inspected.fields;
    fields.insert("$version".to_owned(), Value::Integer(i64::from(data_version)));
    let payload = encode_table(&fields).expect("encode the payload");
    let mut out = Vec::new();
    out.extend_from_slice(SAVE_MAGIC);
    out.extend_from_slice(&inspected.format.to_le_bytes());
    out.extend_from_slice(&data_version.to_le_bytes());
    out.extend_from_slice(&inspected.timestamp_unix_seconds.to_le_bytes());
    out.extend_from_slice(&(inspected.metadata.len() as u32).to_le_bytes());
    for (key, value) in &inspected.metadata {
        out.extend_from_slice(&(key.len() as u32).to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    assert_eq!(inspected.thumbnail, None, "the approved save has no thumbnail");
    out.push(0);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn read_approved_save_fixture() -> Vec<u8> {
    let path = support::fixture_root("persistence_state").join("artifacts/approved-save.hex");
    let encoded = fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    decode_hex(&encoded)
}

fn current_unix_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock at or after unix epoch")
            .as_secs(),
    )
    .expect("unix timestamp fits i64")
}

#[derive(Clone, Debug, PartialEq)]
struct InspectedSave {
    format: u32,
    data_version: u32,
    timestamp_unix_seconds: i64,
    metadata: BTreeMap<String, String>,
    thumbnail: Option<(u32, u32, Vec<u8>)>,
    fields: Table,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum InspectionError {
    UnexpectedEnd {
        offset: usize,
        requested: usize,
        remaining: usize,
    },
    WrongMagic([u8; 4]),
    InvalidUtf8 {
        context: &'static str,
    },
    InvalidPayload(String),
    DuplicateMetadata(String),
    InvalidThumbnailFlag(u8),
    TrailingBytes {
        context: &'static str,
        count: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ReviewedSaveError {
    Malformed(InspectionError),
    UnsupportedFormat { expected: u32, actual: u32 },
    UnsupportedDataVersion { expected: u32, actual: u32 },
}

fn inspect_save(bytes: &[u8]) -> Result<InspectedSave, InspectionError> {
    let mut cursor = Cursor::new(bytes);
    let magic = cursor.array::<4>()?;
    if &magic != SAVE_MAGIC {
        return Err(InspectionError::WrongMagic(magic));
    }
    let format = cursor.u32()?;
    let data_version = cursor.u32()?;
    let timestamp_unix_seconds = cursor.i64()?;
    let metadata_count = cursor.u32()?;
    let mut metadata = BTreeMap::new();
    for _ in 0..metadata_count {
        let key = cursor.length_prefixed_string("metadata key")?;
        let value = cursor.length_prefixed_string("metadata value")?;
        if metadata.insert(key.clone(), value).is_some() {
            return Err(InspectionError::DuplicateMetadata(key));
        }
    }
    let thumbnail = match cursor.array::<1>()?[0] {
        0 => None,
        1 => {
            let width = cursor.u32()?;
            let height = cursor.u32()?;
            let pixels = cursor.bytes(width as usize * height as usize * 4)?.to_vec();
            Some((width, height, pixels))
        }
        flag => return Err(InspectionError::InvalidThumbnailFlag(flag)),
    };
    let payload_length = cursor.u32()? as usize;
    let fields = decode_table(cursor.bytes(payload_length)?)
        .map_err(|error| InspectionError::InvalidPayload(error.to_string()))?;
    cursor.finish("save container")?;
    Ok(InspectedSave {
        format,
        data_version,
        timestamp_unix_seconds,
        metadata,
        thumbnail,
        fields,
    })
}

fn inspect_reviewed_save(bytes: &[u8]) -> Result<InspectedSave, ReviewedSaveError> {
    let inspected = inspect_save(bytes).map_err(ReviewedSaveError::Malformed)?;
    if inspected.format != REVIEWED_FORMAT {
        return Err(ReviewedSaveError::UnsupportedFormat {
            expected: REVIEWED_FORMAT,
            actual: inspected.format,
        });
    }
    if inspected.data_version != REVIEWED_DATA_VERSION {
        return Err(ReviewedSaveError::UnsupportedDataVersion {
            expected: REVIEWED_DATA_VERSION,
            actual: inspected.data_version,
        });
    }
    Ok(inspected)
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn bytes(&mut self, length: usize) -> Result<&'a [u8], InspectionError> {
        let remaining = self.bytes.len().saturating_sub(self.offset);
        if remaining < length {
            return Err(InspectionError::UnexpectedEnd {
                offset: self.offset,
                requested: length,
                remaining,
            });
        }
        let start = self.offset;
        self.offset += length;
        Ok(&self.bytes[start..self.offset])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], InspectionError> {
        Ok(self.bytes(N)?.try_into().expect("slice length matches array"))
    }

    fn u32(&mut self) -> Result<u32, InspectionError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64, InspectionError> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn length_prefixed_string(&mut self, context: &'static str) -> Result<String, InspectionError> {
        let length = self.u32()? as usize;
        std::str::from_utf8(self.bytes(length)?)
            .map(str::to_owned)
            .map_err(|_| InspectionError::InvalidUtf8 { context })
    }

    fn finish(self, context: &'static str) -> Result<(), InspectionError> {
        let remaining = self.bytes.len().saturating_sub(self.offset);
        if remaining == 0 {
            Ok(())
        } else {
            Err(InspectionError::TrailingBytes {
                context,
                count: remaining,
            })
        }
    }
}
