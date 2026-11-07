use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, Importer, ImporterMetadata, ImporterSettingsSchema,
};

use super::{PACKAGE_SUPERVISOR_PROBE, source_metadata};

const MAX_SLEEP_MILLIS: u64 = 5_000;

enum SupervisorCommand {
    Success,
    Sleep { milliseconds: u64 },
    Barrier { peer: String, delay_millis: u64 },
    CancelWhenRequested,
    Block,
    Abort,
    AbortAfter { milliseconds: u64 },
}

impl SupervisorCommand {
    fn read(source_path: &str) -> Result<Self, AssetRegistryError> {
        let source = fs::read_to_string(source_path)?;
        let command = source.trim_end_matches(['\r', '\n']);
        if command == "success" {
            return Ok(Self::Success);
        }
        if command == "abort" {
            return Ok(Self::Abort);
        }
        if command == "block" {
            return Ok(Self::Block);
        }
        if command == "cancel" {
            return Ok(Self::CancelWhenRequested);
        }
        if let Some(milliseconds) = command.strip_prefix("abort-after:") {
            return Ok(Self::AbortAfter {
                milliseconds: parse_milliseconds(milliseconds)?,
            });
        }
        if let Some(barrier) = command.strip_prefix("barrier:") {
            let (peer, delay_millis) = barrier.rsplit_once(':').ok_or_else(|| {
                AssetRegistryError::Import(
                    "supervisor barrier command must name a peer and delay".to_string(),
                )
            })?;
            if Path::new(peer).file_name().and_then(|name| name.to_str()) != Some(peer) {
                return Err(AssetRegistryError::Import(format!(
                    "supervisor barrier peer must be one file name: {peer}"
                )));
            }
            let delay_millis = delay_millis.parse::<u64>().map_err(|error| {
                AssetRegistryError::Import(format!(
                    "invalid supervisor barrier delay `{delay_millis}`: {error}"
                ))
            })?;
            if delay_millis > MAX_SLEEP_MILLIS {
                return Err(AssetRegistryError::Import(format!(
                    "supervisor barrier delay must not exceed {MAX_SLEEP_MILLIS} milliseconds"
                )));
            }
            return Ok(Self::Barrier {
                peer: peer.to_string(),
                delay_millis,
            });
        }
        let Some(milliseconds) = command.strip_prefix("sleep:") else {
            return Err(AssetRegistryError::Import(format!(
                "unsupported supervisor probe command `{command}`"
            )));
        };
        Ok(Self::Sleep {
            milliseconds: parse_milliseconds(milliseconds)?,
        })
    }

    fn action_variant(&self) -> String {
        match self {
            Self::Success => "success".to_owned(),
            Self::Sleep { milliseconds } => format!("sleep-{milliseconds}-milliseconds"),
            Self::Barrier { peer, delay_millis } => {
                format!("barrier-{peer}-delay-{delay_millis}-milliseconds")
            }
            Self::CancelWhenRequested => "cancel-when-requested".to_owned(),
            Self::Block => "block".to_owned(),
            Self::Abort => "abort".to_owned(),
            Self::AbortAfter { milliseconds } => {
                format!("abort-after-{milliseconds}-milliseconds")
            }
        }
    }
}

pub(super) struct SupervisorProbeImporter;

impl Importer for SupervisorProbeImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-supervisor-probe",
            PACKAGE_SUPERVISOR_PROBE,
            &["supervisor"],
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        self.settings_schema().validate(request.settings())?;
        let command = SupervisorCommand::read(request.source_path())?;
        Ok(ImportAnalysis::new(command.action_variant())?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.settings_schema().validate(request.settings())?;
        match SupervisorCommand::read(request.source_path())? {
            SupervisorCommand::Success => {}
            SupervisorCommand::Sleep { milliseconds } => {
                write_entered_marker(request.source_path())?;
                std::thread::sleep(Duration::from_millis(milliseconds));
            }
            SupervisorCommand::Barrier { peer, delay_millis } => {
                wait_at_barrier(request.source_path(), &peer)?;
                std::thread::sleep(Duration::from_millis(delay_millis));
            }
            SupervisorCommand::CancelWhenRequested => {
                write_entered_marker(request.source_path())?;
                while !progress.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                write_cancelled_marker(request.source_path())?;
                return Err(AssetRegistryError::Import(
                    "supervisor probe observed cancellation".to_string(),
                ));
            }
            SupervisorCommand::Block => {
                write_entered_marker(request.source_path())?;
                loop {
                    std::thread::park();
                }
            }
            SupervisorCommand::Abort => {
                append_attempt_marker(request.source_path())?;
                abort_without_core_dump();
            }
            SupervisorCommand::AbortAfter { milliseconds } => {
                write_entered_marker(request.source_path())?;
                std::thread::sleep(Duration::from_millis(milliseconds));
                append_attempt_marker(request.source_path())?;
                abort_without_core_dump();
            }
        }

        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, std::process::id().to_string())?;
        write_completed_marker(request.source_path())?;
        Ok(ImportResult::single(
            request.asset_id(),
            "SupervisorProbe",
            output_path,
            Vec::new(),
        ))
    }
}

fn write_completed_marker(source_path: &str) -> Result<(), AssetRegistryError> {
    let marker_path = Path::new(source_path).with_extension("completed");
    fs::write(marker_path, std::process::id().to_string())?;
    Ok(())
}

fn write_cancelled_marker(source_path: &str) -> Result<(), AssetRegistryError> {
    let marker_path = Path::new(source_path).with_extension("cancelled");
    fs::write(marker_path, std::process::id().to_string())?;
    Ok(())
}

fn parse_milliseconds(milliseconds: &str) -> Result<u64, AssetRegistryError> {
    let parsed = milliseconds.parse::<u64>().map_err(|error| {
        AssetRegistryError::Import(format!(
            "invalid supervisor probe duration `{milliseconds}`: {error}"
        ))
    })?;
    if !(1..=MAX_SLEEP_MILLIS).contains(&parsed) {
        return Err(AssetRegistryError::Import(format!(
            "supervisor probe duration must be between 1 and {MAX_SLEEP_MILLIS} milliseconds"
        )));
    }
    Ok(parsed)
}

fn wait_at_barrier(source_path: &str, peer: &str) -> Result<(), AssetRegistryError> {
    write_entered_marker(source_path)?;
    let peer_marker = Path::new(source_path)
        .with_file_name(peer)
        .with_extension("entered");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !peer_marker.try_exists()? {
        if Instant::now() >= deadline {
            return Err(AssetRegistryError::Import(format!(
                "supervisor barrier peer did not enter: {}",
                peer_marker.display()
            )));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn write_entered_marker(source_path: &str) -> Result<(), AssetRegistryError> {
    let marker_path = Path::new(source_path).with_extension("entered");
    let temporary_path = marker_path.with_extension(format!("entered-{}.tmp", std::process::id()));
    let mut marker = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporary_path)?;
    marker.write_all(std::process::id().to_string().as_bytes())?;
    marker.sync_all()?;
    fs::rename(temporary_path, marker_path)?;
    Ok(())
}

fn append_attempt_marker(source_path: &str) -> Result<(), AssetRegistryError> {
    let marker_path = Path::new(source_path).with_extension("attempts");
    let mut marker = OpenOptions::new()
        .create(true)
        .append(true)
        .open(marker_path)?;
    marker.write_all(b"attempt\n")?;
    marker.sync_all()?;
    Ok(())
}

/// Crash as an aborting importer does, but leave no core dump. Where Linux
/// pipes dumps to a collector such as systemd-coredump, the process stays
/// alive until its core is written, and under load that outlasts the
/// supervisor's request timeout.
fn abort_without_core_dump() -> ! {
    // SAFETY: PR_SET_DUMPABLE reads no memory and changes only this process.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
    std::process::abort()
}
