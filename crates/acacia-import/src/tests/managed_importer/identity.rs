//! Managed importer action identity and cache-key rules: rebuilding editor code
//! at the same `Version` leaves recorded imports current without touching the
//! shared cache, while raising `Version`, reimporting manually, or fixing a
//! failed import runs the new code and keeps distinct cache entries.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportManifest, ImportOutput, ImportRecord, ImportResult, ImporterImplementation,
    Sha256Digest,
};

use crate::action_cache::{ActionCacheError, ActionCacheTransport, CachedImport};
use crate::pipeline::ImportOptions;

use super::{ImporterFixture, Project, read_output, write};

#[derive(Clone)]
struct CachedEntry {
    record: ImportRecord,
    objects: BTreeMap<Sha256Digest, Vec<u8>>,
}

#[derive(Default)]
struct SharedCacheState {
    entries: BTreeMap<Sha256Digest, CachedEntry>,
    fetches: usize,
    stores: usize,
}

#[derive(Default)]
struct SharedActionCache {
    state: Mutex<SharedCacheState>,
}

impl SharedActionCache {
    fn counts(&self) -> (usize, usize) {
        let state = self.state.lock().expect("shared cache lock");
        (state.fetches, state.stores)
    }

    fn keys(&self) -> Vec<Sha256Digest> {
        let state = self.state.lock().expect("shared cache lock");
        state.entries.keys().cloned().collect()
    }
}

impl ActionCacheTransport for SharedActionCache {
    fn fetch(
        &self,
        action: &ImportActionIdentity,
        _manifest: &ImportManifest,
        output_dir: &Path,
    ) -> Result<Option<CachedImport>, ActionCacheError> {
        let entry = {
            let mut state = self.state.lock().expect("shared cache lock");
            state.fetches += 1;
            state.entries.get(&action.sha256()).cloned()
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        fs::create_dir_all(output_dir).map_err(|source| ActionCacheError::IO {
            operation: "create cache output directory",
            source,
        })?;
        let mut outputs = Vec::with_capacity(entry.record.outputs.len());
        for output in &entry.record.outputs {
            let bytes = entry
                .objects
                .get(&output.object_sha256)
                .ok_or_else(|| ActionCacheError::InvalidRecord("stored cache object is missing".to_string()))?;
            let path = output_dir.join(format!("{}.cache", output.asset_id));
            fs::write(&path, bytes).map_err(|source| ActionCacheError::IO {
                operation: "write cache output",
                source,
            })?;
            outputs.push(ImportOutput {
                asset_id: output.asset_id,
                subasset: output.subasset.clone(),
                type_name: output.type_name.clone(),
                output_path: path.to_string_lossy().into_owned(),
                dependencies: output.dependencies.clone(),
                references: output.references.clone(),
            });
        }
        Ok(Some(CachedImport {
            record: entry.record,
            result: ImportResult { outputs },
        }))
    }

    fn store(&self, record: &ImportRecord, output_paths: &[PathBuf]) -> Result<(), ActionCacheError> {
        let mut objects = BTreeMap::new();
        for (output, path) in record.outputs.iter().zip(output_paths) {
            let bytes = fs::read(path).map_err(|source| ActionCacheError::IO {
                operation: "read output for cache store",
                source,
            })?;
            objects.insert(output.object_sha256.clone(), bytes);
        }
        let mut state = self.state.lock().expect("shared cache lock");
        state.stores += 1;
        let key = record.action.sha256();
        if let Some(existing) = state.entries.get(&key)
            && existing.record != *record
        {
            return Err(ActionCacheError::ImmutableContentMismatch { resource: "action" });
        }
        state.entries.entry(key).or_insert(CachedEntry {
            record: record.clone(),
            objects,
        });
        Ok(())
    }
}

fn tagged_csv_source(tag: &str) -> String {
    format!(
        r#"using Acacia.Editor.Assets;
namespace Fixture.Import;

[AssetImporter("acme.csv-table", Version = FixtureVersion.Value, Extensions = new[] {{ ".csv" }})]
public sealed class CsvTableImporter : AssetImporter
{{
    protected override void Import(AssetImportContext context)
    {{
        context.SetMain("{tag}:" + File.ReadAllText(context.SourcePath).Trim());
    }}
}}
"#
    )
}

fn dual_importer_source(csv_version: u32, note_version: u32) -> String {
    format!(
        r#"using Acacia.Editor.Assets;
namespace Fixture.Import;

[AssetImporter("acme.csv-table", Version = "{csv_version}", Extensions = new[] {{ ".csv" }})]
public sealed class CsvTableImporter : AssetImporter
{{
    protected override void Import(AssetImportContext context) =>
        context.SetMain("csv-v{csv_version}");
}}

[AssetImporter("acme.notes", Version = "{note_version}", Extensions = new[] {{ ".note" }})]
public sealed class NotesImporter : AssetImporter
{{
    protected override void Import(AssetImportContext context) =>
        context.SetMain("note-v{note_version}");
}}
"#
    )
}

fn maybe_failing_source(fail: bool) -> String {
    let body = if fail {
        r#"throw new InvalidOperationException("broken importer v1");"#
    } else {
        r#"context.SetMain("recovered-v1");"#
    };
    format!(
        r#"using Acacia.Editor.Assets;
namespace Fixture.Import;

[AssetImporter("acme.csv-table", Version = FixtureVersion.Value, Extensions = new[] {{ ".csv" }})]
public sealed class CsvTableImporter : AssetImporter
{{
    protected override void Import(AssetImportContext context)
    {{
        {body}
    }}
}}
"#
    )
}

#[test]
fn rebuilt_same_version_keeps_existing_import_and_manual_reimport_adds_cache_entry() {
    let first = ImporterFixture::build_source(1, &tagged_csv_source("build-a"));
    let second = ImporterFixture::build_source(1, &tagged_csv_source("build-b"));
    assert_ne!(first.sha256, second.sha256, "rebuilt assemblies must differ");

    for use_cache in [false, true] {
        let project = Project::new();
        let cache = use_cache.then(|| Arc::new(SharedActionCache::default()));
        let transport = cache
            .as_ref()
            .map(|cache| Arc::clone(cache) as Arc<dyn ActionCacheTransport>);

        let mut pipeline = project.pipeline_with_cache(&first, transport.clone());
        let initial = pipeline.import_file(&project.source).expect("initial import");
        assert!(initial.executed);
        assert!(read_output(&pipeline, initial.asset_id).starts_with("build-a:"));
        let first_action = pipeline
            .manifest()
            .get(&project.source_key())
            .expect("initial record")
            .action
            .clone();
        assert_eq!(
            first_action.importer().implementation(),
            &ImporterImplementation::Managed {
                assembly_sha256: first.sha256.clone()
            }
        );
        pipeline.save_state().expect("save first build");
        pipeline.shutdown().expect("stop first worker");
        drop(pipeline);

        let counts_after_first = cache.as_ref().map(|cache| cache.counts());

        // Rebuild at the same Version: nothing is stale, nothing imports, the
        // manifest keeps the original assembly digest, and the shared cache is
        // neither fetched from nor written to.
        let mut pipeline = project.pipeline_with_cache(&second, transport.clone());
        pipeline.load_state().expect("load first state");
        assert!(
            pipeline.stale_assets().expect("stale check").is_empty(),
            "use_cache={use_cache}: rebuild at same Version must not be stale"
        );
        let skipped = pipeline.import_file(&project.source).expect("skip current import");
        assert!(!skipped.executed, "use_cache={use_cache}: must not re-run importer");
        assert!(read_output(&pipeline, initial.asset_id).starts_with("build-a:"));
        let kept_record = pipeline
            .manifest()
            .get(&project.source_key())
            .expect("record preserved");
        assert_eq!(
            kept_record.action, first_action,
            "use_cache={use_cache}: record must keep original assembly digest"
        );
        if let Some(cache) = &cache {
            assert_eq!(
                Some(cache.counts()),
                counts_after_first,
                "current managed import with changed digest must not touch shared cache"
            );
        }

        // Manual reimport runs the new code, keeps its output, and adds a new
        // entry to the shared cache beside the old one.
        let forced = pipeline
            .import_file_with_options(&project.source, ImportOptions { force: true })
            .expect("forced manual reimport");
        assert!(forced.executed, "use_cache={use_cache}: manual reimport must run");
        assert!(read_output(&pipeline, initial.asset_id).starts_with("build-b:"));
        let updated_action = pipeline
            .manifest()
            .get(&project.source_key())
            .expect("updated record")
            .action
            .clone();
        assert_eq!(
            updated_action.importer().implementation(),
            &ImporterImplementation::Managed {
                assembly_sha256: second.sha256.clone()
            }
        );
        assert_ne!(updated_action.sha256(), first_action.sha256());
        pipeline.save_state().expect("save forced reimport");

        if let Some(cache) = &cache {
            let keys = cache.keys();
            assert_eq!(keys.len(), 2, "shared cache must keep old and new action entries");
            assert!(keys.contains(&first_action.sha256()));
            assert!(keys.contains(&updated_action.sha256()));
        }

        // Subsequent normal import keeps the new result without re-running.
        let after_force = pipeline.import_file(&project.source).expect("post-force check");
        assert!(!after_force.executed);
        assert!(read_output(&pipeline, initial.asset_id).starts_with("build-b:"));
        pipeline.shutdown().expect("stop second worker");
    }
}

#[test]
fn raising_version_reimports_only_that_importers_assets() {
    let first = ImporterFixture::build_source(1, &dual_importer_source(1, 1));
    let second = ImporterFixture::build_source(2, &dual_importer_source(2, 1));

    for use_cache in [false, true] {
        let project = Project::new();
        let note = project.root.join("assets/readme.note");
        write(&note, "hello");
        let note_key = AssetKey::project("assets/readme.note").expect("note key");
        let cache = use_cache.then(|| Arc::new(SharedActionCache::default()));
        let transport = cache
            .as_ref()
            .map(|cache| Arc::clone(cache) as Arc<dyn ActionCacheTransport>);

        let mut pipeline = project.pipeline_with_cache(&first, transport.clone());
        let initial = pipeline.import_all().expect("initial dual import");
        assert_eq!(initial.len(), 2);
        let csv_id = initial
            .iter()
            .find(|outcome| outcome.importer_id == "acme.csv-table")
            .expect("csv outcome")
            .asset_id;
        let note_id = initial
            .iter()
            .find(|outcome| outcome.importer_id == "acme.notes")
            .expect("note outcome")
            .asset_id;
        let original_note_action = pipeline.manifest().get(&note_key).expect("note record").action.clone();
        pipeline.save_state().expect("save dual import");
        pipeline.shutdown().expect("stop first dual worker");
        drop(pipeline);

        let mut pipeline = project.pipeline_with_cache(&second, transport);
        pipeline.load_state().expect("load dual state");
        assert_eq!(
            pipeline.stale_assets().expect("stale dual check"),
            vec![csv_id],
            "use_cache={use_cache}: only the bumped importer's asset should be stale"
        );
        let outcomes = pipeline.import_all().expect("reimport after version bump");
        let csv_outcome = outcomes
            .iter()
            .find(|outcome| outcome.asset_id == csv_id)
            .expect("csv outcome");
        let note_outcome = outcomes
            .iter()
            .find(|outcome| outcome.asset_id == note_id)
            .expect("note outcome");
        assert!(csv_outcome.executed, "use_cache={use_cache}: bumped importer must run");
        assert!(
            !note_outcome.executed,
            "use_cache={use_cache}: unchanged importer must skip"
        );
        assert_eq!(read_output(&pipeline, csv_id), "csv-v2");
        assert_eq!(read_output(&pipeline, note_id), "note-v1");
        assert_eq!(
            pipeline.manifest().get(&note_key).expect("note record").action,
            original_note_action
        );
        pipeline.shutdown().expect("stop second dual worker");
    }
}

#[test]
fn failed_managed_import_retries_after_code_rebuild_at_same_version() {
    let broken = ImporterFixture::build_source(1, &maybe_failing_source(true));
    let fixed = ImporterFixture::build_source(1, &maybe_failing_source(false));

    for use_cache in [false, true] {
        let project = Project::new();
        let cache = use_cache.then(|| Arc::new(SharedActionCache::default()));
        let transport = cache
            .as_ref()
            .map(|cache| Arc::clone(cache) as Arc<dyn ActionCacheTransport>);

        let mut pipeline = project.pipeline_with_cache(&broken, transport.clone());
        let failure = pipeline
            .import_file(&project.source)
            .expect_err("broken importer must fail");
        assert!(failure.message().contains("broken importer v1"), "{failure}");
        assert!(pipeline.manifest().get(&project.source_key()).is_none());
        pipeline.shutdown().expect("stop broken worker");
        drop(pipeline);

        let mut pipeline = project.pipeline_with_cache(&fixed, transport);
        let outcome = pipeline
            .import_file(&project.source)
            .expect("fixed importer at same Version must run and succeed");
        assert!(outcome.executed, "use_cache={use_cache}: fixed importer must run");
        assert_eq!(read_output(&pipeline, outcome.asset_id), "recovered-v1");
        pipeline.shutdown().expect("stop fixed worker");
    }
}
