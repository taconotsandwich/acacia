use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    Importer, ImporterMetadata, ImporterSettingsSchema,
};

use super::{source_metadata, PACKAGE_SUPERVISOR_PROBE};

const MAX_SLEEP_MILLIS: u64 = 5_000;

enum SupervisorCommand {
    Success,
    Sleep { milliseconds: u64 },
    Block,
    Abort,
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
        let Some(milliseconds) = command.strip_prefix("sleep:") else {
            return Err(AssetRegistryError::Import(format!(
                "unsupported supervisor probe command `{command}`"
            )));
        };
        let milliseconds = milliseconds.parse::<u64>().map_err(|error| {
            AssetRegistryError::Import(format!(
                "invalid supervisor probe sleep duration `{milliseconds}`: {error}"
            ))
        })?;
        if !(1..=MAX_SLEEP_MILLIS).contains(&milliseconds) {
            return Err(AssetRegistryError::Import(format!(
                "supervisor probe sleep duration must be between 1 and {MAX_SLEEP_MILLIS} milliseconds"
            )));
        }
        Ok(Self::Sleep { milliseconds })
    }

    fn action_variant(&self) -> String {
        match self {
            Self::Success => "success".to_owned(),
            Self::Sleep { milliseconds } => format!("sleep-{milliseconds}-milliseconds"),
            Self::Block => "block".to_owned(),
            Self::Abort => "abort".to_owned(),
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

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        self.settings_schema().validate(request.settings())?;
        match SupervisorCommand::read(request.source_path())? {
            SupervisorCommand::Success => {}
            SupervisorCommand::Sleep { milliseconds } => {
                write_entered_marker(request.source_path())?;
                std::thread::sleep(Duration::from_millis(milliseconds));
            }
            SupervisorCommand::Block => {
                write_entered_marker(request.source_path())?;
                loop {
                    std::thread::park();
                }
            }
            SupervisorCommand::Abort => {
                append_attempt_marker(request.source_path())?;
                std::process::abort();
            }
        }

        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, std::process::id().to_string())?;
        Ok(ImportResult::single(
            request.asset_id(),
            "SupervisorProbe",
            output_path,
            Vec::new(),
        ))
    }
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
