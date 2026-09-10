use std::{
    io::Write,
    path::{Path, PathBuf},
};

use acacia_pkg::checkout::Checkout;
use acacia_pkg::control::PackageControl;
use acacia_pkg::error::PkgError;
use acacia_pkg::git_cache::GitCache;
use acacia_pkg::git_version_provider::GitVersionProvider;
use acacia_pkg::local_overrides::LocalOverrides;
use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use acacia_pkg::resolver::Resolver;
use acacia_project::manifest::ProjectManifest;

use super::package_dependencies::{convert_raw_deps, parse_engine_version};
use super::{BuildContext, CliError};

pub(super) fn step_resolve_packages(ctx: &mut BuildContext) -> Result<(), CliError> {
    let control = PackageControl {
        deadline: ctx.process_deadline,
        cancellation: ctx.process_cancellation.clone(),
    };
    control.check().map_err(pkg_err)?;
    if ctx.manifest.packages.is_empty() {
        eprintln!("  no packages declared, skipping");
        return Ok(());
    }

    install_project_packages(&ctx.project_dir, &control)?;

    let lockfile_path = ctx.project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = Lockfile::from_toml(&content).map_err(pkg_err)?;
        let checkout = Checkout::new(&ctx.project_dir);
        for entry in &lockfile.packages {
            let checkout_dir = checkout.checkout_dir(&entry.name);
            if checkout_dir.exists() {
                ctx.package_dirs.push((entry.name.clone(), checkout_dir));
            }
        }
    }

    let overrides = LocalOverrides::load(&ctx.project_dir).map_err(pkg_err)?;
    for (name, raw_dep) in &ctx.manifest.packages {
        control.check().map_err(pkg_err)?;
        if let Some(path) = overrides.get(name) {
            let abs_path = if path.is_absolute() {
                path.to_path_buf()
            } else {
                ctx.project_dir.join(path)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        } else if let Some(path_str) = &raw_dep.path {
            let abs_path = if Path::new(path_str).is_absolute() {
                PathBuf::from(path_str)
            } else {
                ctx.project_dir.join(path_str)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        }
    }

    eprintln!("  resolved {} packages", ctx.package_dirs.len());
    Ok(())
}

fn install_project_packages(project_dir: &Path, control: &PackageControl) -> Result<(), CliError> {
    control.check().map_err(pkg_err)?;
    let manifest = ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir).map_err(pkg_err)?;
    let cache = GitCache::new()
        .map_err(pkg_err)?
        .with_control(control.clone());

    let lockfile_path = project_dir.join("packages.lock");
    let lockfile = if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        Lockfile::from_toml(&content).map_err(pkg_err)?
    } else if manifest.packages.is_empty() {
        eprintln!("no packages declared, nothing to install");
        return Ok(());
    } else {
        let deps = convert_raw_deps(&manifest.packages)?;
        let engine_version = parse_engine_version(&manifest.engine.version)?;
        let provider = GitVersionProvider::new(&cache);
        let resolver = Resolver::new(&provider, engine_version, &overrides);
        let graph = resolver.resolve(&deps).map_err(pkg_err)?;
        let lockfile = graph_to_lockfile(&graph);
        let toml_str = lockfile.to_toml().map_err(pkg_err)?;
        let mut staged = tempfile::NamedTempFile::new_in(project_dir)?;
        staged.write_all(toml_str.as_bytes())?;
        control.check().map_err(pkg_err)?;
        staged
            .persist(&lockfile_path)
            .map_err(|error| error.error)?;
        eprintln!("created packages.lock");
        lockfile
    };

    let checkout = Checkout::new(project_dir);

    for entry in &lockfile.packages {
        control.check().map_err(pkg_err)?;
        if overrides.get(&entry.name).is_some() {
            eprintln!("  {} (local override, skipping)", entry.name);
            continue;
        }
        if let Some(warning) = acacia_pkg::registry::check_trust_warning(&entry.name, &entry.source)
        {
            eprintln!("  {warning}");
        }

        let url = parse_source_url(&entry.source);
        checkout
            .checkout(&cache, &entry.name, &url, &entry.commit)
            .map_err(pkg_err)?;
        eprintln!(
            "  {} {} ({})",
            entry.name,
            entry.version,
            &entry.commit[..7.min(entry.commit.len())]
        );
    }

    control.check().map_err(pkg_err)?;
    eprintln!("installed {} packages", lockfile.packages.len());
    Ok(())
}

fn parse_source_url(source: &str) -> String {
    if let Some(rest) = source.strip_prefix("git+") {
        if let Some(idx) = rest.find('?') {
            rest[..idx].to_string()
        } else {
            rest.to_string()
        }
    } else {
        source.to_string()
    }
}

fn graph_to_lockfile(graph: &acacia_pkg::resolved::ResolvedGraph) -> Lockfile {
    let mut lockfile = Lockfile::new();
    for entry in &graph.entries {
        if entry.is_local {
            continue;
        }
        lockfile.packages.push(LockfileEntry {
            name: entry.name.clone(),
            version: entry.version.to_string(),
            source: entry.source.clone(),
            commit: entry.commit.clone(),
            dependencies: entry.dependencies.clone(),
        });
    }
    lockfile
}

fn pkg_err(error: PkgError) -> CliError {
    match error {
        PkgError::Process(error) => CliError::Process(error),
        error => CliError::Other(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};
    use std::{
        sync::{atomic::AtomicBool, Arc},
        time::Instant,
    };

    #[test]
    fn package_installation_uses_the_original_budget_before_project_access() {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("not-created");
        for canceled in [false, true] {
            let control = PackageControl {
                deadline: Some(Instant::now()),
                cancellation: Some(Arc::new(AtomicBool::new(canceled))),
            };
            let result = install_project_packages(&project, &control).unwrap_err();
            let CliError::Process(process) = result else {
                panic!("lost package budget failure")
            };
            assert_eq!(
                process.kind,
                if canceled {
                    ProcessRunErrorKind::Canceled
                } else {
                    ProcessRunErrorKind::Deadline
                }
            );
            assert!(process.cleanup_complete);
            assert!(!project.exists());
        }
    }

    #[test]
    fn package_errors_keep_process_kind_output_and_failed_cleanup() {
        let mut process =
            ProcessRunError::cleanup_failure("fetch package", "SSH child retained its pipe");
        process.stdout = b"git progress".to_vec();
        let expected = process.clone();
        let CliError::Process(actual) = pkg_err(PkgError::Process(process)) else {
            panic!("flattened package process error")
        };
        assert_eq!(actual, expected);
    }
}
