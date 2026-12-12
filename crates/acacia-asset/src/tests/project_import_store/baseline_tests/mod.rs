use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use super::tests::{add_output, target};
use super::*;
use crate::{ImportRole, Sha256Digest};

const LIVE_ROOT: &str = "caches/imports";
const BASELINE_ROOT: &str = "imports";

/// A project whose only import tree is the tracked baseline, as a fresh clone
/// has it: one asset with a published output, then the live store the commit
/// produced rewritten as the baseline a checkout ships. Objects and staging are
/// deliberately left behind because neither is ever tracked.
struct BaselineProject {
    project: tempfile::TempDir,
    target: ImportTarget,
    asset_id: AssetId,
    generation: Sha256Digest,
}

impl BaselineProject {
    fn create() -> Self {
        let fixture = Self::publish_first_import();
        std::fs::remove_dir_all(fixture.live()).expect("remove live store");
        std::fs::remove_dir(fixture.path().join("caches")).expect("remove machine-local root");
        fixture
    }

    /// The same publish with the machine-local tree left standing and only the
    /// live HEAD gone: a first commit interrupted before the pointer landed, or
    /// a HEAD someone removed. The baseline is what the project is at, and the
    /// objects its records name are already on this machine.
    fn create_with_live_objects() -> Self {
        let fixture = Self::publish_first_import();
        std::fs::remove_file(fixture.live().join("assets.registry")).expect("remove live HEAD");
        fixture
    }

    /// One import committed to the live store, then copied out as the baseline a
    /// checkout ships: HEAD and generations only, since neither objects nor
    /// staging are ever tracked.
    fn publish_first_import() -> Self {
        let project = tempfile::tempdir().expect("project");
        let target = target("linux");
        let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
        let asset_id = write
            .registry_mut()
            .register_authored_source("assets/data/item.bin", "TestAsset")
            .expect("register source");
        add_output(&mut write, &target, "assets/data/item.bin", asset_id, b"payload");
        let generation = write
            .commit()
            .expect("commit generation")
            .generation_sha256()
            .expect("generation")
            .to_owned();

        let live = project.path().join(LIVE_ROOT);
        let baseline = project.path().join(BASELINE_ROOT);
        std::fs::create_dir(&baseline).expect("baseline root");
        std::fs::copy(live.join("assets.registry"), baseline.join("assets.registry")).expect("baseline HEAD");
        copy_tree(&live.join("generations"), &baseline.join("generations"));

        Self {
            project,
            target,
            asset_id,
            generation,
        }
    }

    fn path(&self) -> &Path {
        self.project.path()
    }

    fn baseline(&self) -> PathBuf {
        self.path().join(BASELINE_ROOT)
    }

    fn live(&self) -> PathBuf {
        self.path().join(LIVE_ROOT)
    }

    /// Republish the baseline's output and add a second asset, which is what the
    /// import pipeline does on a fresh clone: every record is stale because the
    /// baseline never carried the objects backing it.
    fn import_second_asset(&self) -> (AssetId, Sha256Digest) {
        let mut write = ProjectImportStore::begin_write(self.path()).expect("begin write");
        add_output(
            &mut write,
            &self.target,
            "assets/data/item.bin",
            self.asset_id,
            b"payload",
        );
        let second_id = write
            .registry_mut()
            .register_authored_source("assets/data/next.bin", "TestAsset")
            .expect("register second source");
        add_output(&mut write, &self.target, "assets/data/next.bin", second_id, b"next");
        let generation = write
            .commit()
            .expect("commit live generation")
            .generation_sha256()
            .expect("live generation")
            .to_owned();
        (second_id, generation)
    }

    /// One more import on top of the live store, which is what a second publish
    /// has to replace rather than pile on top of the first.
    fn import_further_asset(&self, source_path: &str, bytes: &[u8]) -> Sha256Digest {
        let mut write = ProjectImportStore::begin_write(self.path()).expect("begin write");
        let asset_id = write
            .registry_mut()
            .register_authored_source(source_path, "TestAsset")
            .expect("register further source");
        add_output(&mut write, &self.target, source_path, asset_id, bytes);
        write
            .commit()
            .expect("commit further generation")
            .generation_sha256()
            .expect("further generation")
            .to_owned()
    }
}

#[test]
fn a_baseline_only_tree_opens_and_resolves_its_entries() {
    let fixture = BaselineProject::create();
    assert!(!fixture.path().join("caches").exists());

    let store = ProjectImportStore::open(fixture.path()).expect("open baseline-only tree");

    assert_eq!(store.generation_sha256(), Some(&fixture.generation));
    assert_eq!(store.root(), canonical(&fixture.baseline()));
    assert_eq!(
        store.head_path(),
        canonical(&fixture.baseline()).join("assets.registry")
    );
    assert_eq!(
        store
            .registry()
            .lookup_by_path("assets/data/item.bin")
            .expect("baseline registry entry")
            .id(),
        fixture.asset_id
    );
    assert!(
        store
            .manifest(&fixture.target)
            .expect("baseline manifest")
            .output(fixture.asset_id)
            .is_some()
    );
}

/// The baseline carries the records; only the machine-local tree ever carries
/// the objects they name. Addressing objects through the tree the generation
/// was read from sent this open looking for them under tracked `imports/`,
/// which by design never receives one.
#[test]
fn a_baseline_generation_resolves_its_objects_from_the_machine_local_store() {
    let fixture = BaselineProject::create_with_live_objects();

    let store = ProjectImportStore::open(fixture.path()).expect("open");

    assert!(store.is_baseline());
    assert_eq!(store.root(), canonical(&fixture.baseline()));
    let output = store
        .output_path(&fixture.target, fixture.asset_id)
        .expect("resolve output")
        .expect("output for the baseline asset");
    assert!(
        output.starts_with(canonical(&fixture.live())),
        "object resolved to {} instead of the machine-local store",
        output.display()
    );
    assert_eq!(
        store.read_output(&fixture.target, fixture.asset_id).expect("read"),
        Some(b"payload".to_vec())
    );
}

#[test]
fn a_store_read_from_the_live_tree_is_not_a_baseline_one() {
    let fixture = BaselineProject::create();
    fixture.import_second_asset();

    let store = ProjectImportStore::open(fixture.path()).expect("open");

    assert!(!store.is_baseline());
}

#[test]
fn an_import_against_a_baseline_only_tree_writes_nothing_into_the_baseline() {
    let fixture = BaselineProject::create();
    let before = tree_snapshot(&fixture.baseline());

    let (second_id, live_generation) = fixture.import_second_asset();

    assert_ne!(live_generation, fixture.generation);
    assert_eq!(tree_snapshot(&fixture.baseline()), before);
    assert!(fixture.live().join("assets.registry").is_file());
    assert!(
        fixture
            .live()
            .join("generations")
            .join(live_generation.as_str())
            .is_dir()
    );
    assert!(fixture.live().join("objects/sha256").is_dir());

    let reopened = ProjectImportStore::open(fixture.path()).expect("reopen");
    assert_eq!(
        reopened.read_output(&fixture.target, second_id).expect("read"),
        Some(b"next".to_vec())
    );
}

/// Objects are machine-local while manifests are not, so a project imported for
/// a client and an editor target carries editor records whose objects a machine
/// that only ever imported the client has never built. Insisting on
/// materialising every manifest a commit carried left that project impossible to
/// re-import at all once the object store was cleaned.
#[test]
fn a_commit_does_not_require_objects_for_a_target_it_did_not_import() {
    let fixture = BaselineProject::create();
    let client = fixture.target.clone();
    let editor = ImportTarget::standard("linux", ImportRole::Editor).expect("editor target");
    fixture.import_second_asset();
    let mut editor_import = ProjectImportStore::begin_write(fixture.path()).expect("begin write");
    let editor_object = add_output(
        &mut editor_import,
        &editor,
        "assets/data/item.bin",
        fixture.asset_id,
        b"editor payload",
    );
    editor_import.commit().expect("commit the editor import");
    let cleaned = layout::object_path(&fixture.live(), &editor_object);
    std::fs::remove_file(&cleaned).expect("clean the editor object");

    let mut client_import = ProjectImportStore::begin_write(fixture.path()).expect("begin write");
    let client_id = client_import
        .registry_mut()
        .register_authored_source("assets/data/client.bin", "TestAsset")
        .expect("register client source");
    add_output(
        &mut client_import,
        &client,
        "assets/data/client.bin",
        client_id,
        b"client",
    );
    let committed = client_import
        .commit()
        .expect("commit a client import while the editor objects are absent");

    assert!(!cleaned.exists());
    assert!(committed.manifest(&client).is_some());
    assert!(
        committed
            .manifest(&editor)
            .expect("the inherited editor manifest")
            .output(fixture.asset_id)
            .is_some()
    );
    assert_eq!(
        committed.read_output(&client, client_id).expect("read"),
        Some(b"client".to_vec())
    );
}

#[test]
fn a_live_head_takes_precedence_over_the_baseline() {
    let fixture = BaselineProject::create();
    let baseline_head =
        std::fs::read(fixture.baseline().join("assets.registry")).expect("baseline HEAD before the import");
    let (_, live_generation) = fixture.import_second_asset();

    let store = ProjectImportStore::open(fixture.path()).expect("open");

    assert_eq!(store.generation_sha256(), Some(&live_generation));
    assert_eq!(store.root(), canonical(&fixture.live()));
    assert_eq!(
        std::fs::read(fixture.baseline().join("assets.registry")).expect("baseline HEAD"),
        baseline_head
    );
}

#[test]
fn a_malformed_live_store_never_falls_back_to_the_baseline() {
    let fixture = BaselineProject::create();
    std::fs::create_dir_all(fixture.live().join("generations")).expect("live generations");
    let dangling = Sha256Digest::parse(&"a".repeat(64)).expect("digest");
    std::fs::write(
        fixture.live().join("assets.registry"),
        crate::project_import_store::schema::HeadFile::new(dangling)
            .canonical_bytes()
            .expect("HEAD bytes"),
    )
    .expect("write live HEAD");

    assert!(ProjectImportStore::open(fixture.path()).is_err());
}

#[test]
fn an_outdated_live_store_without_a_baseline_is_absent() {
    let fixture = BaselineProject::publish_first_import();
    std::fs::remove_dir_all(fixture.baseline()).expect("remove baseline");
    write_stale_head(&fixture.live());
    let before = tree_snapshot(&fixture.live());

    let store = ProjectImportStore::open(fixture.path()).expect("open without a usable HEAD");

    assert!(!store.is_baseline());
    assert!(store.generation_sha256().is_none());
    assert!(store.registry().all_entries().is_empty());
    assert!(!store.has_manifests());
    assert!(ProjectImportStore::open_generation(fixture.path(), &fixture.generation).is_err());
    assert_eq!(tree_snapshot(&fixture.live()), before);
}

#[test]
fn an_outdated_live_store_falls_back_to_the_current_baseline_without_its_objects() {
    let fixture = BaselineProject::publish_first_import();
    write_stale_head(&fixture.live());
    // A foreign object layout must not be validated against the current schema.
    std::fs::create_dir(fixture.live().join("objects/old-algorithm")).expect("old object directory");
    let before = tree_snapshot(&fixture.live());

    let store = ProjectImportStore::open(fixture.path()).expect("open baseline");
    let record = store
        .manifest(&fixture.target)
        .expect("baseline manifest")
        .record_for_output(fixture.asset_id)
        .expect("baseline record");

    assert!(store.is_baseline());
    assert_eq!(store.generation_sha256(), Some(&fixture.generation));
    assert!(!store.record_outputs_are_valid(record).expect("check baseline objects"));
    assert!(store.output_path(&fixture.target, fixture.asset_id).is_err());
    assert!(store.read_output(&fixture.target, fixture.asset_id).is_err());
    assert!(
        ProjectImportStore::open_generation(fixture.path(), &fixture.generation)
            .expect("open exact baseline generation")
            .is_baseline()
    );
    assert_eq!(tree_snapshot(&fixture.live()), before);
}

#[test]
fn an_outdated_baseline_is_absent_until_explicitly_published_again() {
    let fixture = BaselineProject::create();
    write_stale_head(&fixture.baseline());
    let before = tree_snapshot(&fixture.baseline());

    let store = ProjectImportStore::open(fixture.path()).expect("open without a usable baseline");
    assert!(!store.is_baseline());
    assert!(store.generation_sha256().is_none());
    assert!(store.registry().all_entries().is_empty());
    assert!(!store.has_manifests());

    let current = ProjectImportStore::begin_write(fixture.path())
        .expect("begin import")
        .commit()
        .expect("commit a current generation");
    assert_eq!(tree_snapshot(&fixture.baseline()), before);
    let published = ProjectImportStore::publish_baseline(fixture.path()).expect("replace the stale baseline");
    assert_eq!(current.generation_sha256(), Some(published.generation_sha256()));

    std::fs::remove_dir_all(fixture.live()).expect("remove live store");
    let store = ProjectImportStore::open(fixture.path()).expect("open republished baseline");
    assert!(store.is_baseline());
    assert_eq!(store.generation_sha256(), Some(published.generation_sha256()));
    assert_eq!(
        entries(&fixture.baseline().join("generations")),
        [published.generation_sha256().as_str()]
    );
}

#[test]
fn an_import_replaces_the_entire_outdated_live_payload() {
    let fixture = BaselineProject::publish_first_import();
    let old_store = ProjectImportStore::open(fixture.path()).expect("open first generation");
    let old_object = old_store
        .output_path(&fixture.target, fixture.asset_id)
        .expect("resolve old object")
        .expect("old object");
    let stale_entry = fixture.live().join("old-layout");
    std::fs::write(&stale_entry, b"obsolete").expect("old root entry");
    write_stale_head(&fixture.live());
    let baseline = tree_snapshot(&fixture.baseline());

    let mut write = ProjectImportStore::begin_write(fixture.path()).expect("begin rebuild");
    assert_eq!(write.base_generation_sha256(), Some(&fixture.generation));
    assert!(!old_object.exists());
    assert!(!stale_entry.exists());
    assert!(!fixture.live().join("assets.registry").exists());
    assert!(!fixture.live().join("generations").exists());
    add_output(
        &mut write,
        &fixture.target,
        "assets/data/item.bin",
        fixture.asset_id,
        b"reimported",
    );
    let committed = write.commit().expect("commit rebuild");

    let store = ProjectImportStore::open(fixture.path()).expect("reopen rebuilt store");
    assert!(!store.is_baseline());
    assert_eq!(store.generation_sha256(), committed.generation_sha256());
    assert_ne!(store.generation_sha256(), Some(&fixture.generation));
    assert_eq!(
        store
            .read_output(&fixture.target, fixture.asset_id)
            .expect("read rebuilt object"),
        Some(b"reimported".to_vec())
    );
    assert_eq!(tree_snapshot(&fixture.baseline()), baseline);
}

#[test]
fn a_current_head_with_invalid_fields_is_neither_ignored_nor_removed() {
    let fixture = BaselineProject::publish_first_import();
    std::fs::write(
        fixture.live().join("assets.registry"),
        "schema = 0\nold_pointer = 'invalid'\n",
    )
    .expect("malformed current HEAD");
    let before = tree_snapshot(&fixture.live());

    assert!(matches!(
        ProjectImportStore::open(fixture.path()),
        Err(AssetRegistryError::Toml(_))
    ));
    assert!(matches!(
        ProjectImportStore::begin_write(fixture.path()),
        Err(AssetRegistryError::Toml(_))
    ));
    assert_eq!(tree_snapshot(&fixture.live()), before);
}

fn write_stale_head(root: &Path) {
    std::fs::write(root.join("assets.registry"), "schema = 1\nold_pointer = 42\n")
        .expect("outdated HEAD with different fields");
}

#[test]
fn garbage_collection_never_reaches_the_baseline() {
    let fixture = BaselineProject::create();
    let orphan = crate::hash_bytes(b"baseline orphan");
    let planted = fixture
        .baseline()
        .join("objects/sha256")
        .join(&orphan.as_str()[..2])
        .join(orphan.as_str());
    std::fs::create_dir_all(planted.parent().expect("prefix")).expect("baseline object prefix");
    std::fs::write(&planted, b"baseline orphan").expect("baseline orphan object");
    fixture.import_second_asset();
    let before = tree_snapshot(&fixture.baseline());

    let mut collector = ProjectImportStore::begin_write(fixture.path()).expect("collector");
    collector
        .collect_unreferenced_objects()
        .expect("collect unreferenced objects");

    assert_eq!(tree_snapshot(&fixture.baseline()), before);
    assert_eq!(
        std::fs::read(&planted).expect("baseline orphan remains"),
        b"baseline orphan"
    );
}

#[test]
fn recovering_a_baseline_generation_drops_the_live_head() {
    let fixture = BaselineProject::create();
    fixture.import_second_asset();
    let before = tree_snapshot(&fixture.baseline());

    let recovered = ProjectImportStore::restore_head_for_recovery(fixture.path(), Some(&fixture.generation))
        .expect("restore the baseline generation");

    assert_eq!(recovered.generation_sha256(), Some(&fixture.generation));
    assert!(!fixture.live().join("assets.registry").exists());
    assert_eq!(tree_snapshot(&fixture.baseline()), before);
    assert_eq!(
        ProjectImportStore::open(fixture.path())
            .expect("reopen")
            .generation_sha256(),
        Some(&fixture.generation)
    );
}

#[test]
fn publishing_copies_the_generation_and_head_and_nothing_else() {
    let fixture = BaselineProject::create();
    let (_, live_generation) = fixture.import_second_asset();

    let published = ProjectImportStore::publish_baseline(fixture.path()).expect("publish the baseline");

    assert_eq!(published.generation_sha256(), &live_generation);
    assert_eq!(published.baseline_root(), canonical(&fixture.baseline()));
    assert_eq!(entries(&fixture.baseline()), ["assets.registry", "generations"]);
    assert_eq!(
        std::fs::read(fixture.baseline().join("assets.registry")).expect("baseline HEAD"),
        std::fs::read(fixture.live().join("assets.registry")).expect("live HEAD")
    );
    assert_eq!(
        tree_snapshot(&generation_dir(&fixture.baseline(), &live_generation)),
        tree_snapshot(&generation_dir(&fixture.live(), &live_generation))
    );
}

#[test]
fn a_second_publish_replaces_the_baseline_generation_instead_of_accumulating() {
    let fixture = BaselineProject::create();
    let (_, first) = fixture.import_second_asset();
    ProjectImportStore::publish_baseline(fixture.path()).expect("publish the first generation");
    assert_eq!(entries(&fixture.baseline().join("generations")), [first.as_str()]);

    let second = fixture.import_further_asset("assets/data/third.bin", b"third");
    let published = ProjectImportStore::publish_baseline(fixture.path()).expect("publish the second generation");

    assert_ne!(second, first);
    assert_eq!(published.generation_sha256(), &second);
    assert_eq!(entries(&fixture.baseline().join("generations")), [second.as_str()]);
}

#[test]
fn a_published_baseline_is_all_a_checkout_needs() {
    let fixture = BaselineProject::create();
    let (second_id, live_generation) = fixture.import_second_asset();

    ProjectImportStore::publish_baseline(fixture.path()).expect("publish the baseline");
    std::fs::remove_dir_all(fixture.path().join("caches")).expect("remove the machine-local tree");

    let store = ProjectImportStore::open(fixture.path()).expect("open the published baseline");
    assert_eq!(store.generation_sha256(), Some(&live_generation));
    assert_eq!(store.root(), canonical(&fixture.baseline()));
    assert_eq!(
        store
            .registry()
            .lookup_by_path("assets/data/next.bin")
            .expect("published registry entry")
            .id(),
        second_id
    );
    assert!(
        store
            .manifest(&fixture.target)
            .expect("published manifest")
            .output(second_id)
            .is_some()
    );
}

#[test]
fn publishing_without_a_live_generation_is_refused() {
    let fixture = BaselineProject::create();
    let before = tree_snapshot(&fixture.baseline());

    assert!(ProjectImportStore::publish_baseline(fixture.path()).is_err());

    assert_eq!(tree_snapshot(&fixture.baseline()), before);
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).expect("canonical path")
}

fn generation_dir(root: &Path, generation: &Sha256Digest) -> PathBuf {
    root.join("generations").join(generation.as_str())
}

/// The sorted names directly under `directory`, which is how a test says what a
/// publish left there without naming every file below it.
fn entries(directory: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn copy_tree(source: &Path, destination: &Path) {
    std::fs::create_dir_all(destination).expect("destination directory");
    for entry in std::fs::read_dir(source).expect("read source directory") {
        let entry = entry.expect("source entry");
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("source entry type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy source file");
        }
    }
}

/// Every regular file under `root`, keyed by its path relative to `root`, so a
/// comparison catches a rewritten byte as well as an added or removed file.
fn tree_snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect_tree(root, root, &mut files);
    files
}

fn collect_tree(root: &Path, directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in std::fs::read_dir(directory).expect("read directory") {
        let entry = entry.expect("directory entry");
        let path = entry.path();
        if entry.file_type().expect("entry type").is_dir() {
            collect_tree(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).expect("relative path").to_path_buf();
            files.insert(relative, std::fs::read(&path).expect("read file"));
        }
    }
}
