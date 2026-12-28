use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use acacia_pkg::{
    lockfile::{LOCKFILE_VERSION, Lockfile, LockfileEntry},
    registry::REGISTRY_API_VERSION,
};

struct ReleaseSpec<'a> {
    name: &'a str,
    version: &'a str,
    dependencies: &'a [(&'a str, &'a str)],
}

struct MaterializedRelease {
    version: String,
    commit: String,
    repo_path: PathBuf,
    dependencies: Vec<String>,
}

struct IsolatedPackageEnv {
    _root: tempfile::TempDir,
    project_dir: PathBuf,
    acacia_home: PathBuf,
    registry_root: PathBuf,
    git_cache_root: PathBuf,
    git_config: PathBuf,
    releases: BTreeMap<(String, String), MaterializedRelease>,
}

impl IsolatedPackageEnv {
    fn new(project_deps: &[(&str, &str)], specs: &[ReleaseSpec<'_>]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let project_dir = root.path().join("project");
        let repos_dir = root.path().join("repos");
        let acacia_home = root.path().join("acacia-home");
        let registry_root = acacia_home.join("cache").join("packages").join("registry");
        let git_cache_root = acacia_home.join("cache").join("packages").join("git");
        let git_config = root.path().join("gitconfig");
        fs::create_dir_all(&project_dir).unwrap();
        fs::create_dir_all(&repos_dir).unwrap();
        fs::create_dir_all(&acacia_home).unwrap();
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&git_config)
            .unwrap();

        let mut manifest = String::from(
            "[project]\nversion = \"0.1.0\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = []\n\n\
             [packages]\n",
        );
        for (name, req) in project_deps {
            manifest.push_str(&format!("{name} = {{ registry = true, version = \"{req}\" }}\n"));
        }
        fs::write(project_dir.join("test-project.acaprj"), manifest).unwrap();

        let mut grouped: BTreeMap<&str, Vec<&ReleaseSpec<'_>>> = BTreeMap::new();
        for spec in specs {
            grouped.entry(spec.name).or_default().push(spec);
        }

        let mut releases = BTreeMap::new();
        for (name, versions) in grouped {
            let repo_dir = repos_dir.join(name);
            fs::create_dir(&repo_dir).unwrap();
            run_git(
                &repo_dir,
                &git_config,
                &["init", "--quiet", "--object-format=sha1"],
                &[],
            );
            for (index, spec) in versions.into_iter().enumerate() {
                let pkg_toml = format_package_manifest(spec);
                fs::write(repo_dir.join("package.toml"), pkg_toml).unwrap();
                fs::write(
                    repo_dir.join("package-release.txt"),
                    format!("{} {}\n", spec.name, spec.version),
                )
                .unwrap();
                run_git(
                    &repo_dir,
                    &git_config,
                    &["add", "package.toml", "package-release.txt"],
                    &[],
                );
                let timestamp = format!("2026-01-01T00:{:02}:00Z", index.min(59));
                let message = format!("Release v{}", spec.version);
                run_git(
                    &repo_dir,
                    &git_config,
                    &["commit", "--quiet", "-m", &message],
                    &[
                        ("GIT_AUTHOR_NAME", "Acacia Test"),
                        ("GIT_AUTHOR_EMAIL", "test@acacia.invalid"),
                        ("GIT_COMMITTER_NAME", "Acacia Test"),
                        ("GIT_COMMITTER_EMAIL", "test@acacia.invalid"),
                        ("GIT_AUTHOR_DATE", &timestamp),
                        ("GIT_COMMITTER_DATE", &timestamp),
                    ],
                );
                let tag = format!("v{}", spec.version);
                run_git(&repo_dir, &git_config, &["tag", &tag], &[]);
                let commit = run_git(&repo_dir, &git_config, &["rev-parse", "HEAD^{commit}"], &[]);
                let deps = spec
                    .dependencies
                    .iter()
                    .map(|(dep, _)| (*dep).to_owned())
                    .collect::<Vec<_>>();
                releases.insert(
                    (name.to_owned(), spec.version.to_owned()),
                    MaterializedRelease {
                        version: spec.version.to_owned(),
                        commit,
                        repo_path: repo_dir.clone(),
                        dependencies: deps,
                    },
                );
            }
        }

        let env = Self {
            _root: root,
            project_dir,
            acacia_home,
            registry_root,
            git_cache_root,
            git_config,
            releases,
        };
        env.seed_registry();
        env
    }

    fn seed_registry(&self) {
        fs::create_dir_all(&self.registry_root).unwrap();
        fs::write(
            self.registry_root.join("config.toml"),
            format!("[registry]\nname = \"Test Local Registry\"\napi_version = {REGISTRY_API_VERSION}\n"),
        )
        .unwrap();

        let mut by_name: BTreeMap<&str, Vec<&MaterializedRelease>> = BTreeMap::new();
        for ((name, _), release) in &self.releases {
            by_name.entry(name.as_str()).or_default().push(release);
        }
        for (name, list) in by_name {
            let prefix = &name[..2.min(name.len())];
            let shard_dir = self.registry_root.join("index").join(prefix);
            fs::create_dir_all(&shard_dir).unwrap();
            let mut lines = Vec::new();
            for release in list {
                let entry = serde_json::json!({
                    "name": name,
                    "vers": release.version,
                    "git": release.repo_path.to_string_lossy(),
                    "tag": format!("v{}", release.version),
                    "engine": "^0.1.0",
                    "deps": release.dependencies,
                    "yanked": false,
                });
                lines.push(serde_json::to_string(&entry).unwrap());
            }
            fs::write(shard_dir.join(name), format!("{}\n", lines.join("\n"))).unwrap();
        }
    }

    fn run_pkg_install(&self) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
        clean_git_env(&mut command);
        command
            .current_dir(&self.project_dir)
            .env("ACACIA_HOME", &self.acacia_home)
            .env("GIT_CONFIG_GLOBAL", &self.git_config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["pkg", "install", "--project"])
            .arg(&self.project_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap()
    }

    fn release(&self, name: &str, version: &str) -> &MaterializedRelease {
        &self.releases[&(name.to_owned(), version.to_owned())]
    }

    fn verify_upstream_repos_clean(&self) {
        let mut checked = BTreeMap::new();
        for ((name, _), release) in &self.releases {
            let tag = format!("v{}", release.version);
            let commit = run_git(
                &release.repo_path,
                &self.git_config,
                &["rev-parse", &format!("{tag}^{{commit}}")],
                &[],
            );
            assert_eq!(commit, release.commit, "{name} tag {tag} moved");
            checked.insert(name.as_str(), &release.repo_path);
        }
        for (name, repo) in checked {
            let status = run_git(repo, &self.git_config, &["status", "--porcelain"], &[]);
            assert!(status.is_empty(), "upstream repo {name} changed: {status}");
        }
    }
}

fn format_package_manifest(spec: &ReleaseSpec<'_>) -> String {
    let mut manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"{}\"\n\n\
         [engine]\nacacia = \"^0.1.0\"\n\n",
        spec.name, spec.version
    );
    if !spec.dependencies.is_empty() {
        manifest.push_str("[dependencies]\n");
        for (dep, req) in spec.dependencies {
            manifest.push_str(&format!("{dep} = {{ registry = true, version = \"{req}\" }}\n"));
        }
        manifest.push('\n');
    }
    manifest.push_str("[exports]\nassets = [\"package-release.txt\"]\n");
    manifest
}

fn clean_git_env(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("GIT_") {
            command.env_remove(key);
        }
    }
}

fn run_git(repo: &Path, git_config: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> String {
    let mut command = Command::new("git");
    clean_git_env(&mut command);
    command
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", git_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args);
    for (key, value) in extra_env {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed in {}: {}",
        repo.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path.strip_prefix(base).unwrap().to_path_buf();
            if entry.file_type().unwrap().is_dir() {
                walk(base, &path, out);
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    if root.exists() {
        walk(root, root, &mut out);
    }
    out
}

#[test]
fn pkg_install_resolves_diamond_to_highest_shared_release_and_checks_out() {
    let env = IsolatedPackageEnv::new(
        &[("c11-alpha", "=1.0.0"), ("c11-beta", "=1.0.0")],
        &[
            ReleaseSpec {
                name: "c11-alpha",
                version: "1.0.0",
                dependencies: &[("c11-shared", ">=1.0.0, <3.0.0")],
            },
            ReleaseSpec {
                name: "c11-beta",
                version: "1.0.0",
                dependencies: &[("c11-shared", "^2.0.0")],
            },
            ReleaseSpec {
                name: "c11-shared",
                version: "1.8.0",
                dependencies: &[],
            },
            ReleaseSpec {
                name: "c11-shared",
                version: "2.1.0",
                dependencies: &[],
            },
            ReleaseSpec {
                name: "c11-shared",
                version: "2.4.0",
                dependencies: &[],
            },
        ],
    );
    let registry_before = snapshot_tree(&env.registry_root);

    let output = env.run_pkg_install();
    assert!(
        output.status.success(),
        "pkg install failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let lockfile_path = env.project_dir.join("packages.lock");
    let raw_lockfile = fs::read_to_string(&lockfile_path).unwrap();
    let lockfile = Lockfile::from_toml(&raw_lockfile).unwrap();
    assert_eq!(lockfile.version, LOCKFILE_VERSION);
    assert_eq!(raw_lockfile, lockfile.to_toml().unwrap());

    let alpha = env.release("c11-alpha", "1.0.0");
    let beta = env.release("c11-beta", "1.0.0");
    let shared = env.release("c11-shared", "2.4.0");
    let expected_entries = vec![
        LockfileEntry {
            name: "c11-alpha".to_owned(),
            version: "1.0.0".to_owned(),
            source: format!("git+{}?tag=v1.0.0", alpha.repo_path.display()),
            commit: alpha.commit.clone(),
            dependencies: vec!["c11-shared".to_owned()],
        },
        LockfileEntry {
            name: "c11-beta".to_owned(),
            version: "1.0.0".to_owned(),
            source: format!("git+{}?tag=v1.0.0", beta.repo_path.display()),
            commit: beta.commit.clone(),
            dependencies: vec!["c11-shared".to_owned()],
        },
        LockfileEntry {
            name: "c11-shared".to_owned(),
            version: "2.4.0".to_owned(),
            source: format!("git+{}?tag=v2.4.0", shared.repo_path.display()),
            commit: shared.commit.clone(),
            dependencies: Vec::new(),
        },
    ];
    assert_eq!(lockfile.packages, expected_entries);

    let checkouts_root = env.project_dir.join("caches").join("packages");
    for (name, release) in [("c11-alpha", alpha), ("c11-beta", beta), ("c11-shared", shared)] {
        let checkout = checkouts_root.join(name);
        assert!(checkout.is_dir(), "missing checkout for {name}");
        assert_eq!(
            fs::read_to_string(checkout.join(".acacia-commit")).unwrap(),
            release.commit
        );
        let tag = format!("v{}", release.version);
        let expected_manifest = run_git(
            &release.repo_path,
            &env.git_config,
            &["show", &format!("{tag}:package.toml")],
            &[],
        );
        assert_eq!(
            fs::read_to_string(checkout.join("package.toml")).unwrap().trim(),
            expected_manifest
        );
        assert_eq!(
            fs::read_to_string(checkout.join("package-release.txt")).unwrap(),
            format!("{name} {}\n", release.version)
        );
        #[cfg(unix)]
        for file in ["package.toml", "package-release.txt", ".acacia-commit"] {
            assert!(
                fs::metadata(checkout.join(file)).unwrap().permissions().readonly(),
                "{name}/{file} should be read-only"
            );
        }
    }

    assert!(env.git_cache_root.is_dir(), "git cache root must be created");
    for cache_entry in fs::read_dir(&env.git_cache_root).unwrap() {
        let cache_entry = cache_entry.unwrap().path();
        if cache_entry.is_dir() {
            run_git(&cache_entry, &env.git_config, &["fsck", "--full", "--strict"], &[]);
        }
    }
    env.verify_upstream_repos_clean();
    assert_eq!(snapshot_tree(&env.registry_root), registry_before);
}

#[test]
fn pkg_install_rejects_dependency_cycle_without_publication() {
    let env = IsolatedPackageEnv::new(
        &[("c11-cycle-a", "=1.0.0")],
        &[
            ReleaseSpec {
                name: "c11-cycle-a",
                version: "1.0.0",
                dependencies: &[("c11-cycle-b", "=1.0.0")],
            },
            ReleaseSpec {
                name: "c11-cycle-b",
                version: "1.0.0",
                dependencies: &[("c11-cycle-a", "=1.0.0")],
            },
        ],
    );
    let manifest_before = fs::read(env.project_dir.join("test-project.acaprj")).unwrap();
    let registry_before = snapshot_tree(&env.registry_root);

    let output = env.run_pkg_install();
    assert!(
        !output.status.success(),
        "cyclic package dependency must fail, stdout={}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("circular dependency detected: c11-cycle-a -> c11-cycle-b -> c11-cycle-a"),
        "unexpected cycle stderr: {stderr}"
    );
    assert!(!env.project_dir.join("packages.lock").exists());
    assert!(!env.project_dir.join("caches").exists());
    assert!(!env.project_dir.join("builds").exists());
    assert!(!env.git_cache_root.exists());
    assert_eq!(
        fs::read(env.project_dir.join("test-project.acaprj")).unwrap(),
        manifest_before
    );
    assert_eq!(snapshot_tree(&env.registry_root), registry_before);
    env.verify_upstream_repos_clean();
}
