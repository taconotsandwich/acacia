use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};

use super::{
    source_metadata, PACKAGE_CROSS_TARGET_OUTPUT, PACKAGE_HANDOVER_FIRST, PACKAGE_HANDOVER_SECOND,
    PACKAGE_MUTATING_INPUT, PACKAGE_SETTINGS_PROBE, PACKAGE_SKIP_RACE,
};

pub(super) struct MutatingInputImporter;

impl Importer for MutatingInputImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("mutating-input", PACKAGE_MUTATING_INPUT, &["race"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let input = Path::new(request.source_path()).with_extension("race.input");
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![input])?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let input = Path::new(request.source_path()).with_extension("race.input");
        let bytes = fs::read(&input)?;
        fs::write(&input, b"changed during execute")?;
        let output_path = request.output_path(request.asset_id());
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "BinaryAsset",
            output_path,
            Vec::new(),
        ))
    }
}

pub(super) struct SkipRaceImporter {
    analyses: AtomicUsize,
}

impl SkipRaceImporter {
    pub(super) fn new() -> Self {
        Self {
            analyses: AtomicUsize::new(0),
        }
    }
}

impl Importer for SkipRaceImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("skip-race", PACKAGE_SKIP_RACE, &["skiprace"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar = Path::new(request.source_path()).with_extension("skiprace.input");
        if self.analyses.fetch_add(1, Ordering::SeqCst) == 3 {
            fs::write(&sidecar, b"changed before skip")?;
        }
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![sidecar])?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        fs::write(&output_path, fs::read(request.source_path())?)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "BinaryAsset",
            output_path,
            Vec::new(),
        ))
    }
}

pub(super) struct CrossTargetOutputImporter;

impl Importer for CrossTargetOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-cross-target-output",
            PACKAGE_CROSS_TARGET_OUTPUT,
            &["crosstarget"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let project_root = Path::new(request.asset_root()).parent().ok_or_else(|| {
            AssetRegistryError::Import("test asset root has no project parent".to_string())
        })?;
        let output_path = project_root.join("outside-savepoint.bin");
        fs::write(&output_path, b"outside savepoint")?;
        Ok(ImportResult::single(
            request.asset_id(),
            "BinaryAsset",
            output_path.to_string_lossy().to_string(),
            Vec::new(),
        ))
    }
}

pub(super) struct HandoverImporter {
    package: &'static str,
    action_variant: &'static str,
    payload: &'static [u8],
}

impl HandoverImporter {
    pub(super) fn first() -> Self {
        Self {
            package: PACKAGE_HANDOVER_FIRST,
            action_variant: "first-identity",
            payload: b"first importer",
        }
    }

    pub(super) fn second() -> Self {
        Self {
            package: PACKAGE_HANDOVER_SECOND,
            action_variant: "second-identity",
            payload: b"second importer",
        }
    }
}

impl Importer for HandoverImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "handover",
            "same-algorithm",
            self.package,
            ["handover"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.action_variant)?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, self.payload)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "BinaryAsset",
            output_path,
            Vec::new(),
        ))
    }
}

pub(crate) fn settings_probe_schema() -> acacia_asset::ImporterSettingsSchema {
    acacia_asset::ImporterSettingsSchema::new([
        (
            "mode",
            acacia_asset::ImporterSettingField::new(
                acacia_asset::ImporterSettingType::Choice {
                    values: vec!["fast".to_owned(), "quality".to_owned()],
                },
                acacia_asset::ImporterSettingValue::String("quality".to_owned()),
            )
            .expect("valid mode field"),
        ),
        (
            "quality",
            acacia_asset::ImporterSettingField::new(
                acacia_asset::ImporterSettingType::Integer {
                    minimum: Some(0),
                    maximum: Some(100),
                },
                acacia_asset::ImporterSettingValue::Integer(75),
            )
            .expect("valid quality field"),
        ),
    ])
    .expect("valid settings probe schema")
}

pub(super) struct SettingsProbeImporter {
    analyzed_settings: Mutex<Option<Vec<u8>>>,
}

impl SettingsProbeImporter {
    pub(super) fn new() -> Self {
        Self {
            analyzed_settings: Mutex::new(None),
        }
    }
}

impl Importer for SettingsProbeImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-settings-probe",
            PACKAGE_SETTINGS_PROBE,
            &["settingsprobe"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        settings_probe_schema()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(request.settings())?;
        *self.analyzed_settings.lock().expect("settings probe lock") =
            Some(request.settings().canonical_bytes());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(request.settings())?;
        let settings = request.settings().canonical_bytes();
        if self
            .analyzed_settings
            .lock()
            .expect("settings probe lock")
            .as_deref()
            != Some(settings.as_slice())
        {
            return Err(AssetRegistryError::Import(
                "execution did not receive analysis settings".to_owned(),
            ));
        }
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, settings)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "SettingsProbe",
            output_path,
            Vec::new(),
        ))
    }
}
