use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use super::tests::{add_output, target};
use super::*;
use crate::Sha256Digest;

const LIVE_ROOT: &str = ".acacia/imports";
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
        let project = tempfile::tempdir().expect("project");
        let target = target("linux");
        let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
        let asset_id = write
            .registry_mut()
            .register_authored_source("assets/data/item.bin", "TestAsset")
            .expect("register source");
        add_output(
            &mut write,
            &target,
            "assets/data/item.bin",
            asset_id,
            b"payload",
        );
        let generation = write
            .commit()
            .expect("commit generation")
            .generation_sha256()
            .expect("generation")
            .to_owned();

        let live = project.path().join(LIVE_ROOT);
        let baseline = project.path().join(BASELINE_ROOT);
        std::fs::create_dir(&baseline).expect("baseline root");
        std::fs::copy(
            live.join("assets.registry"),
            baseline.join("assets.registry"),
        )
        .expect("baseline HEAD");
        copy_tree(&live.join("generations"), &baseline.join("generations"));
        std::fs::remove_dir_all(&live).expect("remove live store");
        std::fs::remove_dir(project.path().join(".acacia")).expect("remove machine-local root");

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
        add_output(
            &mut write,
            &self.target,
            "assets/data/next.bin",
            second_id,
            b"next",
        );
        let generation = write
            .commit()
            .expect("commit live generation")
            .generation_sha256()
            .expect("live generation")
            .to_owned();
        (second_id, generation)
    }
}

#[test]
fn a_baseline_only_tree_opens_and_resolves_its_entries() {
    let fixture = BaselineProject::create();
    assert!(!fixture.path().join(".acacia").exists());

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
    assert!(store
        .manifest(&fixture.target)
        .expect("baseline manifest")
        .output(fixture.asset_id)
        .is_some());
}

#[test]
fn an_import_against_a_baseline_only_tree_writes_nothing_into_the_baseline() {
    let fixture = BaselineProject::create();
    let before = tree_snapshot(&fixture.baseline());

    let (second_id, live_generation) = fixture.import_second_asset();

    assert_ne!(live_generation, fixture.generation);
    assert_eq!(tree_snapshot(&fixture.baseline()), before);
    assert!(fixture.live().join("assets.registry").is_file());
    assert!(fixture
        .live()
        .join("generations")
        .join(live_generation.as_str())
        .is_dir());
    assert!(fixture.live().join("objects/sha256").is_dir());

    let reopened = ProjectImportStore::open(fixture.path()).expect("reopen");
    assert_eq!(
        reopened
            .read_output(&fixture.target, second_id)
            .expect("read"),
        Some(b"next".to_vec())
    );
}

#[test]
fn a_live_head_takes_precedence_over_the_baseline() {
    let fixture = BaselineProject::create();
    let baseline_head = std::fs::read(fixture.baseline().join("assets.registry"))
        .expect("baseline HEAD before the import");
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

    let recovered =
        ProjectImportStore::restore_head_for_recovery(fixture.path(), Some(&fixture.generation))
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

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).expect("canonical path")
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
            let relative = path
                .strip_prefix(root)
                .expect("relative path")
                .to_path_buf();
            files.insert(relative, std::fs::read(&path).expect("read file"));
        }
    }
}
