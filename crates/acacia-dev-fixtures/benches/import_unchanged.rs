//! Counts what an editor pays for a project whose sources have not changed:
//! the import that skips every source, and the search for stale ones. The
//! project is `samples/sample-core` with a few hundred small worlds added, or
//! with a few large files.

use std::fs;
use std::path::Path;
use std::time::Duration;

use acacia_asset::{ImportTarget, RuntimeRole};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_dev_fixtures::bench_project::{SAMPLE_CORE_REL, copy_clean_project_tree, workspace_root};
use acacia_import::{ImportOutcome, ProjectImportService};
use criterion::{Bencher, Criterion, criterion_main, measurement::Measurement};
use tempfile::TempDir;

/// The worlds added to the sample project.
const SOURCES: usize = 200;

/// The large files added to the sample project, and the bytes of each.
const LARGE_SOURCES: usize = 4;
const LARGE_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// How long a file must rest before its times tell the next write from the
/// last: longer than the coarsest clock of a file system, two seconds.
const REST: Duration = Duration::from_millis(2500);

/// A world of one node, with ids no other world has.
fn world(index: usize) -> String {
    format!(
        "[node_file]\nid = \"{file:08x}-baf0-48e5-95ad-65d7f8816ed7\"\nname = \"world_{index}\"\n\
         format_version = 0\n\n[[node]]\nid = \"{file:08x}-786f-49e8-b572-728ac98b2c3f\"\nname = \"Root\"\n\
         dimension = \"general\"\n",
        file = index + 1
    )
}

fn add_worlds(project: &Path) {
    for index in 0..SOURCES {
        let path = project.join(format!("assets/worlds/world_{index:04}.acacia"));
        fs::write(path, world(index)).expect("a world of the project");
    }
}

fn add_large_sources(project: &Path) {
    for index in 0..LARGE_SOURCES {
        let path = project.join(format!("assets/large_{index}.txt"));
        fs::write(path, vec![b'a' + index as u8; LARGE_SOURCE_BYTES]).expect("a large file of the project");
    }
}

/// The sample project with the sources of `add`, all imported once they rested
/// and checked once their outputs did, as in a project that is worked on.
fn imported_project(add: impl Fn(&Path)) -> (TempDir, ProjectImportService) {
    let scratch = tempfile::tempdir().expect("a folder for the project");
    let project = scratch.path().join("sample-core");
    let sample = workspace_root().expect("the workspace root").join(SAMPLE_CORE_REL);
    copy_clean_project_tree(&sample, &project).expect("a copy of the sample project");
    add(&project);
    std::thread::sleep(REST);
    let service = ProjectImportService::open(&project, RuntimeRole::Client, &ImportTarget::editor())
        .expect("the import service opens with the worker beside this program");
    assert!(!service.import_all().expect("the first import").is_empty());
    std::thread::sleep(REST);
    assert!(service.stale_assets().expect("the first check").is_empty());
    (scratch, service)
}

/// Count `work` alone on a project that is imported and unchanged.
fn count<R>(
    b: &mut Bencher<'_, Instructions>,
    add: impl Fn(&Path),
    work: impl Fn(&ProjectImportService) -> R,
    check: impl Fn(R),
) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let (_scratch, service) = imported_project(&add);
            Instructions.start();
            let result = work(&service);
            let _ = Instructions.end(());
            check(result);
            service.shutdown().expect("the import service shuts down");
        }
        Instructions.zero()
    });
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let mut group = c.benchmark_group("import_unchanged");
    criterion_case!(group, "import.unchanged.import-all.200-sources", |b| {
        count(
            b,
            add_worlds,
            |service| service.import_all().expect("the unchanged import"),
            |outcomes| assert!(outcomes.len() > SOURCES && outcomes.iter().all(ImportOutcome::is_skipped)),
        );
    });
    criterion_case!(group, "import.unchanged.stale-assets.200-sources", |b| {
        count(
            b,
            add_worlds,
            |service| service.stale_assets().expect("the search for stale assets"),
            |stale| assert!(stale.is_empty()),
        );
    });
    criterion_case!(group, "import.unchanged.stale-assets.large-sources", |b| {
        count(
            b,
            add_large_sources,
            |service| service.stale_assets().expect("the search for stale assets"),
            |stale| assert!(stale.is_empty()),
        );
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
