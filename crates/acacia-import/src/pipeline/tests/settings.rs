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

struct SettingsProbeImporter;

impl Importer for SettingsProbeImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-settings-probe", &["settingsprobe"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        settings_probe_schema()
    }

    fn analyze(
        &self,
        _source: &Path,
        _asset_dir: &Path,
        settings: &acacia_asset::ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(settings)?;
        if settings != &schema.defaults() {
            return Err(AssetRegistryError::Import(
                "analysis did not receive complete importer defaults".to_owned(),
            ));
        }
        Ok(ImportAnalysis::default())
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let schema = self.settings_schema();
        schema.validate(&ctx.settings)?;
        if ctx.settings != schema.defaults() {
            return Err(AssetRegistryError::Import(
                "execution did not receive analysis settings".to_owned(),
            ));
        }
        let bytes = ctx.settings.canonical_bytes();
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "SettingsProbe",
            output_path,
            acacia_asset::hash_bytes(&bytes),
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(SettingsProbeImporter)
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

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
