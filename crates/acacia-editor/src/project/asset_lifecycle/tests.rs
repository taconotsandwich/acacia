use super::*;
use acacia_asset::{
    AssetRegistry, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_import::CopyImporter;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

struct DependencyImporter;

fn write_bound_sources(project_dir: &Path, importers: &ImporterRegistry, sources: &[&str]) {
    let mut assets = AssetRegistry::new();
    for source in sources {
        importers
            .register_imported_source(
                &mut assets,
                source,
                acacia_asset::asset_type_for_path(source),
            )
            .expect("register imported source");
    }
    std::fs::write(
        project_dir.join("assets.registry"),
        assets.to_toml().expect("serialize asset registry"),
    )
    .expect("write asset registry");
}

impl Importer for DependencyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-dependency",
            "v1",
            "acacia-core",
            ["watchmodel"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(&self, _ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        panic!("dependency index tests do not import assets")
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let asset_dir = Path::new(request.asset_root());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(vec![asset_dir.join("shared.bin")])?
            .with_claimed_sources(vec![asset_dir.join("missing.claimed")])?)
    }
}

#[test]
fn dependency_index_includes_missing_inputs_and_every_owner() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(assets_dir.join("first.watchmodel"), "first").expect("write first source");
    std::fs::write(assets_dir.join("second.watchmodel"), "second").expect("write second source");

    let mut registry = ImporterRegistry::new();
    registry
        .register(CopyImporter)
        .expect("register copy importer");
    registry
        .register(DependencyImporter)
        .expect("register dependency importer");
    write_bound_sources(
        project_dir.path(),
        &registry,
        &["assets/first.watchmodel", "assets/second.watchmodel"],
    );

    let index = import_dependency_index_for_registry(project_dir.path(), &registry)
        .expect("build dependency index");

    assert_eq!(
        index.get("assets/shared.bin"),
        Some(&vec![
            "assets/first.watchmodel".to_string(),
            "assets/second.watchmodel".to_string(),
        ])
    );
    assert_eq!(
        index.get("assets/missing.claimed"),
        Some(&vec![
            "assets/first.watchmodel".to_string(),
            "assets/second.watchmodel".to_string(),
        ])
    );
}

#[cfg(all(
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-terrain"
))]
#[test]
fn built_in_sidecars_are_indexed_before_they_exist() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    for source in ["MUSIC.WAV", "hero.png"] {
        std::fs::write(assets_dir.join(source), []).expect("write source");
    }

    let registry = ImporterRegistry::with_defaults();
    write_bound_sources(
        project_dir.path(),
        &registry,
        &["assets/MUSIC.WAV", "assets/hero.png"],
    );
    let index = import_dependency_index_for_registry(project_dir.path(), &registry)
        .expect("build dependency index");

    for (sidecar, owner) in [
        ("assets/MUSIC.WAV.audioimport", "assets/MUSIC.WAV"),
        ("assets/hero.png.spriteimport", "assets/hero.png"),
        ("assets/hero.png.terrainimport", "assets/hero.png"),
    ] {
        assert_eq!(
            index.get(sidecar),
            Some(&vec![owner.to_string()]),
            "missing analyzer owner for {sidecar}"
        );
    }
}

fn write_manifest(project_dir: &Path, enabled_packages: &[&str]) {
    let packages = enabled_packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .expect("write project manifest");
}

#[test]
fn source_reconciliation_uses_project_catalog_and_direct_authored_types() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    write_manifest(project_dir.path(), &[]);
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(
        assets_dir.join("SCENE.ACACIA"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Scene\"\nformat_version = 1\n",
    )
    .expect("write node source");
    std::fs::write(assets_dir.join("theme.CSS"), "body {}").expect("write direct authored source");
    std::fs::write(assets_dir.join("music.WAV"), []).expect("write disabled-package source");
    std::fs::write(assets_dir.join("ignored.unknown"), []).expect("write unknown source");

    load_asset_registry(project_dir.path()).expect("reconcile sources");
    let registry =
        read_asset_registry(&project_dir.path().join("assets.registry")).expect("read registry");

    assert_eq!(
        registry
            .lookup_by_path("assets/SCENE.ACACIA")
            .map(|entry| entry.type_name()),
        Some("Node")
    );
    assert_eq!(
        registry
            .lookup_by_path("assets/theme.CSS")
            .map(|entry| entry.type_name()),
        Some("CSS")
    );
    assert!(registry.lookup_by_path("assets/music.WAV").is_none());
    assert!(registry.lookup_by_path("assets/ignored.unknown").is_none());
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn project_importable_extensions_respect_enabled_packages() {
    let core_project = tempfile::tempdir().expect("create core project temp dir");
    write_manifest(core_project.path(), &[]);
    let core_extensions =
        project_importable_extensions(core_project.path()).expect("resolve core catalog");
    assert!(core_extensions.contains(&"acacia".to_string()));
    assert!(!core_extensions.contains(&"wav".to_string()));

    let audio_project = tempfile::tempdir().expect("create audio project temp dir");
    write_manifest(audio_project.path(), &["acacia-audio"]);
    let audio_extensions =
        project_importable_extensions(audio_project.path()).expect("resolve audio catalog");
    assert!(audio_extensions.contains(&"wav".to_string()));
}

struct LifecycleImporter {
    analyses: Arc<AtomicUsize>,
}

impl Importer for LifecycleImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-lifecycle",
            "v1",
            "acacia-core",
            ["lifecycletest"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path =
            PathBuf::from(ctx.output_path(ctx.asset_id())).with_extension("lifecycle");
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&ctx.source_path(), &output_path)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "LifecycleAsset",
            output_path.to_string_lossy(),
            Vec::new(),
        ))
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        self.analyses.fetch_add(1, Ordering::Relaxed);
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }
}

#[test]
fn full_lifecycle_scan_reuses_one_supplied_importer_catalog() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    write_manifest(project_dir.path(), &[]);
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    let sources = [
        assets_dir.join("first.lifecycletest"),
        assets_dir.join("second.lifecycletest"),
    ];
    for source in &sources {
        std::fs::write(source, source.to_string_lossy().as_bytes()).expect("write source");
    }

    let mut import_registry = ImporterRegistry::new();
    import_registry
        .register(LifecycleImporter {
            analyses: Arc::new(AtomicUsize::new(0)),
        })
        .expect("register lifecycle importer");
    let cache_dir = project_import_cache_dir(project_dir.path());
    let mut pipeline = import_registry.into_pipeline(&assets_dir, &cache_dir);
    for source in &sources {
        pipeline
            .import_file(source)
            .expect("import lifecycle source");
    }
    pipeline.save_state().expect("save imported state");

    let registry = read_asset_registry(&project_dir.path().join("assets.registry"))
        .expect("read imported registry");
    let analyses = Arc::new(AtomicUsize::new(0));
    let mut scan_registry = ImporterRegistry::new();
    scan_registry
        .register(LifecycleImporter {
            analyses: Arc::clone(&analyses),
        })
        .expect("register scan importer");

    let entries = asset_entries_from_registry_with_context(
        project_dir.path(),
        &registry,
        AssetLifecycleScanContext::Full(&scan_registry),
    )
    .expect("run full lifecycle scan");

    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|entry| entry.lifecycle_state == AssetLifecycleState::Imported));
    assert_eq!(analyses.load(Ordering::Relaxed), 2);
}
