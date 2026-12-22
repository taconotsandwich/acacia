use super::*;
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_editor_protocol::routes::api;

const FIRST: &str = "assets/custom/first.txt";
const SECOND: &str = "assets/custom/second.txt";

/// A bare session, which imports before it answers, over two text files.
struct Project {
    host: EditorFixture,
    root: std::path::PathBuf,
    _temp: tempfile::TempDir,
}

impl Project {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("sample-project");
        let (session, _) = EditorSession::create_project(&root, None).unwrap();
        std::fs::create_dir_all(root.join("assets/custom")).unwrap();
        for source in [FIRST, SECOND] {
            std::fs::write(root.join(source), source).unwrap();
        }
        Self {
            host: EditorFixture::with_session(session),
            root,
            _temp: temp,
        }
    }

    fn import(&mut self, paths: &[&str], force: Option<bool>) -> EditorHostResponse {
        let paths = paths.iter().map(|path| (*path).into()).collect();
        let mut request = EditorHostRequest::new(api::ASSETS_EDITOR_ASSETS_IMPORT)
            .with_argument("paths", EditorHostValue::List(paths));
        if let Some(force) = force {
            request = request.with_argument("force", force.into());
        }
        self.host.dispatch(request)
    }

    /// The assets a successful import reports.
    fn imported(&mut self, paths: &[&str], force: Option<bool>) -> Vec<String> {
        let response = self.import(paths, force);
        assert!(response.is_success(), "{response:?}");
        let value = serde_json::to_value(response.value).unwrap();
        assert!(value["jobId"].is_null(), "{value}");
        serde_json::from_value(value["result"]["assetIds"].clone()).unwrap()
    }

    fn asset_at(&self, path: &str) -> Option<String> {
        let assets = self.host.session.assets();
        assets
            .iter()
            .find(|asset| asset.path == path && asset.lifecycle_state.label() == "Imported")
            .map(|asset| asset.id.clone())
    }

    fn published_digest(&self, id: AssetId) -> Sha256Digest {
        ProjectImportStore::open(&self.root)
            .unwrap()
            .manifest(&ImportTarget::default())
            .and_then(|manifest| manifest.output(id))
            .unwrap()
            .object_sha256
            .clone()
    }

    /// Publish other bytes as the output of a current import, so only running
    /// the importer again brings its own output back.
    fn replace_output(&self, id: AssetId) {
        let target = ImportTarget::default();
        let mut write = ProjectImportStore::begin_write(&self.root).unwrap();
        let mut record = write
            .manifest(&target)
            .and_then(|manifest| manifest.record_for_output(id))
            .unwrap()
            .clone();
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join("replaced.bin");
        std::fs::write(&staged, "replaced").unwrap();
        let prepared = savepoint.prepare(&[staged]).unwrap();
        record.outputs[0].object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
        write.manifest_mut(&target).upsert(record).unwrap();
        write.publish_savepoint(prepared).unwrap();
        write.commit().unwrap();
    }
}

#[test]
fn one_route_imports_one_path_and_several_in_the_order_asked() {
    let mut project = Project::new();

    let first = project.imported(&[FIRST], None);
    assert_eq!(first, [project.asset_at(FIRST).unwrap()]);
    assert_eq!(project.asset_at(SECOND), None);

    let both = project.imported(&[SECOND, FIRST], None);
    assert_eq!(both, [project.asset_at(SECOND).unwrap(), first[0].clone()]);
    let console = project.host.session.snapshot().console_entries;
    let messages: Vec<_> = console.iter().map(|entry| entry.message.as_str()).collect();
    assert!(
        messages.contains(&"Imported asset assets/custom/first.txt."),
        "{messages:?}"
    );
    assert!(messages.contains(&"Imported 2 assets."), "{messages:?}");

    let sources = [SECOND.to_string(), FIRST.to_string()];
    let published = project.host.session.imported_asset_ids(&sources).unwrap();
    assert_eq!(published.iter().map(AssetId::to_string).collect::<Vec<_>>(), both);
}

#[test]
fn only_a_forced_import_runs_the_importer_over_a_current_import() {
    let mut project = Project::new();
    let id = project.imported(&[FIRST], None)[0].parse().unwrap();
    let imported = project.published_digest(id);
    project.replace_output(id);
    let replaced = project.published_digest(id);
    assert_ne!(replaced, imported);

    for force in [None, Some(false)] {
        project.imported(&[FIRST], force);
        assert_eq!(project.published_digest(id), replaced, "a current import is reused");
    }
    assert_eq!(project.imported(&[FIRST], Some(true)), [id.to_string()]);
    assert_eq!(project.published_digest(id), imported);
}

#[test]
fn a_subasset_path_imports_the_file_it_comes_from() {
    let mut project = Project::new();
    let imported = project.imported(&["assets/custom/first.txt#mesh/Body", FIRST], Some(true));
    let first = project.asset_at(FIRST).unwrap();
    assert_eq!(imported, [first.clone(), first]);
}

#[test]
fn an_import_of_nothing_or_of_a_missing_file_imports_nothing() {
    let mut project = Project::new();

    let empty = project.import(&[], None).error.unwrap();
    assert_eq!(empty.kind, EditorHostErrorKind::InvalidArguments);
    assert!(empty.message.contains("at least one path"), "{}", empty.message);

    let missing = project
        .import(&[FIRST, "assets/custom/missing.txt"], None)
        .error
        .unwrap();
    assert!(
        missing.message.contains("assets/custom/missing.txt"),
        "{}",
        missing.message
    );
    assert_eq!(project.asset_at(FIRST), None, "one bad path fails the whole batch");
}
