use std::{collections::BTreeSet, fs, path::Path};

use acacia_pkg::{
    checkout::Checkout,
    dependency::PackageDependency,
    error::PkgError,
    git_cache::GitCache,
    lockfile::{Lockfile, LockfileEntry},
    manifest::PackageManifest,
    resolver::Resolver,
};
use semver::Version;
use serde::{Deserialize, Serialize};

use super::{
    inventory::{capture_tree, paths, read_bounded_artifact_file},
    local_registry::{LocalRegistry, PackageRealization},
    package_cache_oracle::{
        inspect_cache_repositories, require_cache_repositories, reviewed_cache_repositories,
        CacheRepositoryProjection,
    },
    package_checkout_oracle::inspect_exact_checkout_files,
    package_component_worker::run_component_diamond_worker,
    package_oracle::{render_reviewed_lock, ReviewedLockEntry},
    package_workspace::{capture_publication_state, with_registry_workspace, PublicationState},
};
pub(super) use crate::scenario::reviewed_cli::ResolvedProjection;

const CACHE_DIRECTORY: &str = ".c11-package-cache";
const PACKAGE_COMPOSITION_SEAM: &str =
    "acacia-pkg Resolver -> Lockfile -> GitCache::with_dir -> Checkout";

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct CheckoutProjection {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) commit: String,
    pub(super) release_marker: String,
    pub(super) dependencies: Vec<(String, String)>,
    pub(super) files_read_only: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct DiamondPublication {
    pub(super) seam: String,
    pub(super) graph: Vec<ResolvedProjection>,
    pub(super) reviewed_graph: Vec<ResolvedProjection>,
    pub(super) lock_bytes: String,
    pub(super) reviewed_lock_bytes: String,
    pub(super) checkout_projection: Vec<CheckoutProjection>,
    pub(super) checkout_files: BTreeSet<String>,
    pub(super) cache_repositories: Vec<CacheRepositoryProjection>,
    pub(super) reviewed_cache_repositories: Vec<CacheRepositoryProjection>,
}

#[derive(Debug)]
struct CycleObservation {
    error_class: &'static str,
    path: Vec<String>,
    message: String,
    before_publication: PublicationState,
    after_publication: PublicationState,
    before_tree: Vec<super::artifact::PlatformFileArtifact>,
    after_tree: Vec<super::artifact::PlatformFileArtifact>,
}

#[test]
fn immutable_local_diamond_publishes_canonical_lock_and_real_owned_checkouts() {
    let observation =
        run_component_diamond_worker().expect("contained local diamond publication must succeed");

    assert_eq!(observation.seam, PACKAGE_COMPOSITION_SEAM);
    assert_eq!(observation.graph, observation.reviewed_graph);
    assert_eq!(observation.lock_bytes, observation.reviewed_lock_bytes);
    assert_eq!(
        observation.checkout_projection,
        reviewed_checkout_projection(&observation.reviewed_graph)
    );
    assert_eq!(
        observation.checkout_files,
        reviewed_checkout_files(&observation.reviewed_graph)
    );
    assert_eq!(
        observation.cache_repositories, observation.reviewed_cache_repositories,
        "the owned cache must bind exact directories, origins, tags, commits, and HEADs"
    );
}

pub(super) fn observe_component_diamond(
    root: &Path,
    registry: &LocalRegistry,
) -> Result<DiamondPublication, String> {
    let request = registry.project("diamond")?;
    let overrides = acacia_pkg::local_overrides::LocalOverrides::default();
    let graph = Resolver::new(registry, request.engine_version, &overrides)
        .resolve(&request.dependencies)
        .map_err(|error| format!("resolve immutable diamond registry: {error}"))?;
    let graph_projection = project_graph(&graph, root)?;
    let reviewed_graph = reviewed_diamond_graph(registry)?;

    let lockfile = graph_to_lockfile(&graph);
    let lock_bytes = lockfile
        .to_toml()
        .map_err(|error| format!("encode resolved lockfile: {error}"))?;
    let reviewed_lock_bytes = render_reviewed_lock(&reviewed_lock_entries(root, &reviewed_graph)?)?;
    let lock_path = root.join("packages.lock");
    fs::write(&lock_path, &lock_bytes)
        .map_err(|error| format!("write canonical package lockfile: {error}"))?;
    let written_lock = String::from_utf8(
        read_bounded_artifact_file(&lock_path, None)
            .map_err(|error| format!("read written package lockfile: {error}"))?,
    )
    .map_err(|_| "written package lockfile is not exact UTF-8".to_owned())?;
    if written_lock != lock_bytes {
        return Err("written packages.lock differs from canonical bytes".to_owned());
    }
    let parsed_lock = Lockfile::from_toml(&written_lock)
        .map_err(|error| format!("parse written package lockfile: {error}"))?;
    if parsed_lock != sorted_lockfile_semantics(lockfile.clone()) {
        return Err("written packages.lock does not parse to the resolved graph".to_owned());
    }

    let cache_root = root.join(CACHE_DIRECTORY);
    let cache = GitCache::with_dir(cache_root.clone())
        .map_err(|error| format!("create scenario-owned git cache: {error}"))?;
    let checkout = Checkout::new(root);
    let mut entries = graph.entries.iter().collect::<Vec<_>>();
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    let mut checkout_projection = Vec::new();
    for entry in entries {
        let source_url = strict_git_source(&entry.source, &entry.version)?;
        let checkout_dir = checkout
            .checkout(&cache, &entry.name, &source_url, &entry.commit)
            .map_err(|error| format!("checkout resolved package `{}`: {error}", entry.name))?;
        if checkout_dir != checkout.checkout_dir(&entry.name)
            || !checkout_dir.starts_with(root)
            || !checkout.verify(&entry.name, &entry.commit)
        {
            return Err(format!(
                "package `{}` checkout escaped ownership or lost commit identity",
                entry.name
            ));
        }
        let realization = registry.realization(&entry.name, &entry.version)?;
        if realization.commit != entry.commit {
            return Err(format!(
                "resolved package `{}` commit {} differs from materialized {}",
                entry.name, entry.commit, realization.commit
            ));
        }
        checkout_projection.push(inspect_checkout(&checkout_dir, realization)?);
    }
    checkout_projection.sort_by(|left, right| left.name.cmp(&right.name));

    let checkout_inventory = capture_tree(root, checkout.packages_dir())?;
    let checkout_files = paths(&checkout_inventory)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let cache_repositories = inspect_cache_repositories(root, &cache_root, &reviewed_graph)?;
    let reviewed_cache_repositories = reviewed_cache_repositories(root, &reviewed_graph)?;
    require_cache_repositories(&cache_repositories, &reviewed_cache_repositories)?;

    Ok(DiamondPublication {
        seam: PACKAGE_COMPOSITION_SEAM.to_owned(),
        graph: graph_projection,
        reviewed_graph,
        lock_bytes,
        reviewed_lock_bytes,
        checkout_projection,
        checkout_files,
        cache_repositories,
        reviewed_cache_repositories,
    })
}

#[test]
fn local_package_cycle_preserves_no_publication_and_reports_the_reviewed_closed_path() {
    let observation = with_registry_workspace(|root, registry| {
        let before_publication = capture_publication_state(root)?;
        let before_tree = capture_tree(root, root)?;
        let request = registry.project("cycle")?;
        let overrides = acacia_pkg::local_overrides::LocalOverrides::default();
        let error = match Resolver::new(registry, request.engine_version, &overrides)
            .resolve(&request.dependencies)
        {
            Err(error) => error,
            Ok(graph) => return Err(format!("A to B to A unexpectedly resolved as {graph:#?}")),
        };
        let (error_class, path, message) = match error {
            PkgError::CircularDependency { path } => (
                "circular-dependency",
                path.clone(),
                PkgError::CircularDependency { path }.to_string(),
            ),
            other => (
                "unexpected",
                Vec::new(),
                format!("unexpected package-cycle error: {other}"),
            ),
        };
        let after_publication = capture_publication_state(root)?;
        let after_tree = capture_tree(root, root)?;
        Ok(CycleObservation {
            error_class,
            path,
            message,
            before_publication,
            after_publication,
            before_tree,
            after_tree,
        })
    })
    .expect("cycle observation must complete and clean up");

    assert_eq!(
        observation.error_class, "circular-dependency",
        "{}",
        observation.message
    );
    assert_eq!(
        observation.before_publication,
        PublicationState::default(),
        "cycle input must begin without publication outputs"
    );
    assert_eq!(
        observation.after_publication,
        PublicationState::default(),
        "cycle rejection must create no lock, cache, checkout, or build output"
    );
    assert_eq!(
        observation.before_tree, observation.after_tree,
        "pure resolution must not mutate any project or materialized registry byte"
    );
    assert_eq!(
        observation.path,
        ["c11-cycle-a", "c11-cycle-b", "c11-cycle-a"],
        "typed cycle path must preserve the reviewed directed closed cycle"
    );
}

fn reviewed_diamond_graph(registry: &LocalRegistry) -> Result<Vec<ResolvedProjection>, String> {
    [
        (
            "c11-alpha",
            Version::new(1, 0, 0),
            "10a8f448d4f52569c4296f8fdef9363d6d8617af",
            "git+c11-local-registry/c11-alpha?tag=v1.0.0",
            &["c11-shared"][..],
        ),
        (
            "c11-beta",
            Version::new(1, 0, 0),
            "1b02a47f8466f41337c168598a5a422f2d47ca1d",
            "git+c11-local-registry/c11-beta?tag=v1.0.0",
            &["c11-shared"][..],
        ),
        (
            "c11-shared",
            Version::new(2, 4, 0),
            "02a61af50db5829c9e2ef605e0ccf8f48bcef29d",
            "git+c11-local-registry/c11-shared?tag=v2.4.0",
            &[][..],
        ),
    ]
    .into_iter()
    .map(|(name, version, commit, source, dependencies)| {
        let realization = registry.realization(name, &version)?;
        validate_realization(realization)?;
        if realization.commit != commit {
            return Err(format!(
                "reviewed package `{name}` v{version} materialized commit {} instead of {commit}",
                realization.commit
            ));
        }
        Ok(ResolvedProjection {
            name: name.to_owned(),
            version: version.to_string(),
            commit: commit.to_owned(),
            source: source.to_owned(),
            dependencies: dependencies.iter().map(|name| (*name).to_owned()).collect(),
        })
    })
    .collect()
}

fn validate_realization(realization: &PackageRealization) -> Result<(), String> {
    let source_url = strict_git_source(&realization.source, &realization.version)?;
    if Path::new(&source_url) != realization.repository.as_path() {
        return Err(format!(
            "reviewed source `{}` does not identify repository {}",
            realization.source,
            realization.repository.display()
        ));
    }
    if realization.commit.len() != 40
        || !realization
            .commit
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(format!(
            "reviewed package `{}` has invalid commit `{}`",
            realization.name, realization.commit
        ));
    }
    Ok(())
}

fn project_graph(
    graph: &acacia_pkg::resolved::ResolvedGraph,
    workspace_root: &Path,
) -> Result<Vec<ResolvedProjection>, String> {
    let mut projection = graph
        .entries
        .iter()
        .map(|entry| {
            let mut dependencies = entry.dependencies.clone();
            dependencies.sort();
            Ok(ResolvedProjection {
                name: entry.name.clone(),
                version: entry.version.to_string(),
                commit: entry.commit.clone(),
                source: normalize_source(
                    workspace_root,
                    &entry.name,
                    &entry.version,
                    &entry.source,
                )?,
                dependencies,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    projection.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(projection)
}

fn graph_to_lockfile(graph: &acacia_pkg::resolved::ResolvedGraph) -> Lockfile {
    let mut lockfile = Lockfile::new();
    lockfile
        .packages
        .extend(graph.entries.iter().map(|entry| LockfileEntry {
            name: entry.name.clone(),
            version: entry.version.to_string(),
            source: entry.source.clone(),
            commit: entry.commit.clone(),
            dependencies: entry.dependencies.clone(),
        }));
    lockfile
}

fn sorted_lockfile_semantics(mut lockfile: Lockfile) -> Lockfile {
    lockfile
        .packages
        .sort_by(|left, right| left.name.cmp(&right.name));
    for entry in &mut lockfile.packages {
        entry.dependencies.sort();
    }
    lockfile
}

fn reviewed_lock_entries(
    workspace_root: &Path,
    projection: &[ResolvedProjection],
) -> Result<Vec<ReviewedLockEntry>, String> {
    projection
        .iter()
        .map(|entry| {
            let repository = workspace_root.join(".c11-local-registry").join(&entry.name);
            let repository = repository.to_str().ok_or_else(|| {
                format!(
                    "reviewed local registry path is not UTF-8: {}",
                    repository.display()
                )
            })?;
            Ok(ReviewedLockEntry {
                name: entry.name.clone(),
                version: entry.version.clone(),
                source: format!("git+{repository}?tag=v{}", entry.version),
                commit: entry.commit.clone(),
                dependencies: entry.dependencies.clone(),
            })
        })
        .collect()
}

fn inspect_checkout(
    checkout_dir: &Path,
    realization: &PackageRealization,
) -> Result<CheckoutProjection, String> {
    let exact =
        inspect_exact_checkout_files(checkout_dir, &realization.repository, &realization.commit)?;
    let manifest = PackageManifest::load(checkout_dir)
        .map_err(|error| format!("load checked-out package manifest: {error}"))?;
    let mut dependencies = manifest
        .dependencies
        .into_iter()
        .map(|(name, dependency)| match dependency {
            PackageDependency::Registry { version } => Ok((name, version)),
            other => Err(format!(
                "checked-out package `{}` dependency `{name}` is {other:?}, not registry",
                realization.name
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    dependencies.sort();
    let files_read_only = ["package.toml", "package-release.txt", ".acacia-commit"]
        .into_iter()
        .map(|name| fs::metadata(checkout_dir.join(name)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("inspect checked-out package permissions: {error}"))?
        .iter()
        .all(|metadata| metadata.permissions().readonly());
    if manifest.package.name != realization.name
        || manifest.package.version != realization.version.to_string()
    {
        return Err(format!(
            "checked-out package `{}` does not match resolved identity",
            realization.name
        ));
    }
    Ok(CheckoutProjection {
        name: manifest.package.name,
        version: manifest.package.version,
        commit: exact.commit_marker,
        release_marker: exact.release_marker,
        dependencies,
        files_read_only,
    })
}

fn reviewed_checkout_projection(graph: &[ResolvedProjection]) -> Vec<CheckoutProjection> {
    graph
        .iter()
        .map(|entry| CheckoutProjection {
            name: entry.name.clone(),
            version: entry.version.clone(),
            commit: entry.commit.clone(),
            release_marker: format!("{} {}\n", entry.name, entry.version),
            dependencies: match entry.name.as_str() {
                "c11-alpha" => vec![("c11-shared".to_owned(), ">=1.0.0, <3.0.0".to_owned())],
                "c11-beta" => vec![("c11-shared".to_owned(), "^2.0.0".to_owned())],
                "c11-shared" => Vec::new(),
                other => panic!("unexpected reviewed diamond package `{other}`"),
            },
            files_read_only: true,
        })
        .collect()
}

fn reviewed_checkout_files(graph: &[ResolvedProjection]) -> BTreeSet<String> {
    let packages_root = format!(
        "{}/{}",
        acacia_paths::PROJECT_MACHINE_LOCAL_DIR,
        acacia_paths::PROJECT_PACKAGES_DIR
    );
    graph
        .iter()
        .flat_map(|entry| {
            let packages_root = packages_root.clone();
            // acacia-pkg keeps the lock file that serialized the checkout.
            let lock = format!("{packages_root}/.locks/{}.lock", entry.name);
            [".acacia-commit", "package-release.txt", "package.toml"]
                .into_iter()
                .map(move |file| format!("{packages_root}/{}/{file}", entry.name))
                .chain([lock])
        })
        .collect()
}

fn strict_git_source(source: &str, version: &Version) -> Result<String, String> {
    let rest = source
        .strip_prefix("git+")
        .ok_or_else(|| format!("resolved source `{source}` is not a git source"))?;
    let (url, tag) = rest
        .split_once("?tag=")
        .ok_or_else(|| format!("resolved source `{source}` has no exact tag"))?;
    if url.is_empty() || tag != format!("v{version}") || tag.contains('&') {
        return Err(format!(
            "resolved source `{source}` does not identify exact tag v{version}"
        ));
    }
    Ok(url.to_owned())
}

fn normalize_source(
    workspace_root: &Path,
    name: &str,
    version: &Version,
    source: &str,
) -> Result<String, String> {
    let url = strict_git_source(source, version)?;
    let expected = workspace_root.join(".c11-local-registry").join(name);
    if Path::new(&url) != expected {
        return Err(format!(
            "resolved source `{source}` identifies `{url}` instead of reviewed repository {}",
            expected.display()
        ));
    }
    Ok(format!("git+c11-local-registry/{name}?tag=v{version}"))
}
