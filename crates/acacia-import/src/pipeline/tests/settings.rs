fn settings_probe_schema() -> acacia_asset::ImporterSettingsSchema {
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

struct SettingsProbeImporter {
    analyzed_settings: Arc<Mutex<Option<Vec<u8>>>>,
}

impl Importer for SettingsProbeImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-settings-probe", &["settingsprobe"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        settings_probe_schema()
    }

    fn analyze(
        &self,
        request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(request.settings())?;
        *self.analyzed_settings.lock().unwrap() = Some(request.settings().canonical_bytes());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(ctx.settings())?;
        let bytes = ctx.settings().canonical_bytes();
        if self.analyzed_settings.lock().unwrap().as_deref() != Some(bytes.as_slice()) {
            return Err(AssetRegistryError::Import(
                "execution did not receive analysis settings".to_owned(),
            ));
        }
        let bytes = ctx.settings().canonical_bytes();
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "SettingsProbe",
            output_path,
            Vec::new(),
        ))
    }
}

#[test]
fn complete_importer_settings_reach_analysis_and_execution() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("asset.settingsprobe");
    fs::write(&source_path, b"source").expect("write source");

    let analyzed_settings = Arc::new(Mutex::new(None));
    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(SettingsProbeImporter {
            analyzed_settings: Arc::clone(&analyzed_settings),
        })
        .expect("register settings probe");
    let outcome = pipeline
        .import_file(&source_path)
        .expect("import with complete settings");
    let output_path = cache_dir
        .join(default_target_cache_key())
        .join(format!("{}.bin", outcome.asset_id));

    assert_eq!(
        fs::read(output_path).expect("read settings probe output"),
        settings_probe_schema().defaults().canonical_bytes()
    );
    assert_eq!(
        analyzed_settings.lock().unwrap().as_deref(),
        Some(settings_probe_schema().defaults().canonical_bytes().as_slice())
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stored_custom_settings_reach_analysis_and_execution_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("custom.settingsprobe");
    fs::write(&source_path, b"source").expect("write source");
    let custom = acacia_asset::ImporterSettings::new([
        (
            "mode",
            acacia_asset::ImporterSettingValue::String("fast".to_owned()),
        ),
        ("quality", acacia_asset::ImporterSettingValue::Integer(25)),
    ])
    .unwrap();
    settings_probe_schema().validate(&custom).unwrap();

    let analyzed_settings = Arc::new(Mutex::new(None));
    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(SettingsProbeImporter {
            analyzed_settings: Arc::clone(&analyzed_settings),
        })
        .expect("register settings probe");
    pipeline
        .configure_importer_settings(&source_path, custom.clone())
        .unwrap();

    let outcome = pipeline.import_file(&source_path).expect("import custom settings");
    let output_path = cache_dir
        .join(default_target_cache_key())
        .join(format!("{}.bin", outcome.asset_id));
    let custom_bytes = custom.canonical_bytes();

    assert_eq!(fs::read(output_path).unwrap(), custom_bytes);
    assert_eq!(
        analyzed_settings.lock().unwrap().as_deref(),
        Some(custom_bytes.as_slice())
    );
    assert_eq!(
        pipeline
            .registry()
            .lookup(outcome.asset_id)
            .unwrap()
            .importer()
            .unwrap()
            .settings(),
        &custom
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
