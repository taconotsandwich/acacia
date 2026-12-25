use std::collections::BTreeSet;

use super::*;

const IDENTITY_CRATE: &str = "crates/acacia-engine-identity";

fn real_checkout() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| path.join(IDENTITY_CRATE).join("Cargo.toml").is_file())
        .unwrap()
}

fn git(root: &Path, args: &[&str]) -> Output {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    output
}

/// The folders, relative to `checkout`, of the engine identity crate and of
/// every crate its manifest reaches by path, dev-dependencies among them.
fn identity_crates(checkout: &Path) -> BTreeSet<String> {
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(checkout)
        .no_deps()
        .exec()
        .unwrap();
    let mut crates = BTreeSet::new();
    let mut pending = vec![metadata.workspace_root.join(IDENTITY_CRATE)];
    while let Some(folder) = pending.pop() {
        if !crates.insert(folder.strip_prefix(&metadata.workspace_root).unwrap().to_string()) {
            continue;
        }
        let package = metadata
            .packages
            .iter()
            .find(|package| package.manifest_path.parent() == Some(&folder))
            .unwrap();
        pending.extend(
            package
                .dependencies
                .iter()
                .filter_map(|dependency| dependency.path.clone()),
        );
    }
    crates
}

/// A throwaway checkout holding the real engine identity crate with the crates
/// it reaches by path, the real workspace dependency pins and toolchain, and
/// a `capture-identity` command in place of `acacia-dev-packages`. Its lane
/// lock, Cargo target folder and source copy belong to this test alone, so no
/// feature check or other test can build in them between two snapshots.
fn identity_checkout() -> Fixture {
    let real = real_checkout();
    let directory = tempfile::tempdir().unwrap();
    let checkout = directory.path().join("checkout");
    let copies = directory.path().join("copies");
    fs::create_dir(&checkout).unwrap();
    fs::create_dir(&copies).unwrap();
    let root = Fixture {
        _directory: directory,
        checkout,
        copies,
    };

    let crates = identity_crates(real);
    let mut list = vec!["ls-files", "-z", "--"];
    list.extend(crates.iter().map(String::as_str));
    let tracked = git(real, &list).stdout;
    for relative in tracked.split(|byte| *byte == 0).filter(|path| !path.is_empty()) {
        let relative = std::str::from_utf8(relative).unwrap();
        let destination = root.path().join(relative);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(real.join(relative), destination).unwrap();
    }
    for file in ["rust-toolchain.toml", "Cargo.lock"] {
        fs::copy(real.join(file), root.path().join(file)).unwrap();
    }

    let mut manifest: toml_edit::DocumentMut = fs::read_to_string(real.join("Cargo.toml")).unwrap().parse().unwrap();
    let mut members: toml_edit::Array = crates.iter().collect();
    members.push("crates/acacia-dev-packages");
    manifest["workspace"]["members"] = toml_edit::value(members);
    for table in ["profile", "patch"] {
        manifest.remove(table);
    }
    write(root.path(), "Cargo.toml", &manifest.to_string());
    write(root.path(), ".gitignore", "target/\n");
    write(
        root.path(),
        "crates/acacia-dev-packages/Cargo.toml",
        "[package]\nname = 'acacia-dev-packages'\nversion = '0.1.0'\nedition = '2024'\npublish = false\n\
         [dependencies]\nacacia-engine-identity = { path = '../acacia-engine-identity', features = ['capture'] }\n\
         serde_json.workspace = true\n",
    );
    write(
        root.path(),
        "crates/acacia-dev-packages/src/main.rs",
        "use std::{env, path::Path};\n\
         use acacia_engine_identity::capture;\n\
         fn main() {\n\
         let args = env::args().skip(1).collect::<Vec<_>>();\n\
         let [command, root, destination] = args.as_slice() else { panic!(\"usage\") };\n\
         assert_eq!(command, \"capture-identity\");\n\
         let identity = capture::from_source(Path::new(root)).unwrap();\n\
         capture::write(Path::new(destination), &identity).unwrap();\n\
         println!(\"{}\", serde_json::to_string(&identity).unwrap());\n\
         }\n",
    );

    git(root.path(), &["init", "--quiet"]);
    let lock = Command::new("cargo")
        .args(["metadata", "--offline", "--format-version", "1"])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    git_add(root.path(), ".");
    git(
        root.path(),
        &[
            "-c",
            "user.name=identity",
            "-c",
            "user.email=identity@example.invalid",
            "commit",
            "--quiet",
            "--message",
            "identity fixture",
        ],
    );
    root
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn actual_engine_identity_build_uses_the_calling_checkout_stamp_without_git() {
    let checkout = identity_checkout();
    let root = checkout.path();
    let expected = capture::from_source_with(root, Command::output).unwrap();
    let original_lock = fs::read(root.join("Cargo.lock")).unwrap();
    let original_stamp = fs::read(root.join(ENGINE_IDENTITY_FILE)).ok();
    // Reuse the lane's source copy and Cargo target across feature rows.
    for round in 0..2 {
        let snapshot = SourceSnapshot::prepare(root, checkout.copies(), 1, Command::output).unwrap();
        assert!(!snapshot.source.join(".git").exists());
        assert_eq!(capture::from_source(&snapshot.source).unwrap(), expected);

        let target = "aarch64-unknown-none";
        let mut command = Command::new("cargo");
        command
            .args([
                "hack",
                "check",
                "-p",
                "acacia-engine-identity",
                "--lib",
                "--no-dev-deps",
                "--no-default-features",
                "--offline",
                "--target",
                target,
            ])
            .env(ENGINE_IDENTITY_ENV, "invalid inherited identity");
        snapshot.configure_check(&mut command);
        let output = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        if round == 1 {
            // The second snapshot writes its stamp anew. The identity reaches
            // the build script through the environment, which is unchanged,
            // so neither the script nor the crate runs again.
            let rebuilt = stderr.lines().map(str::trim_start).any(|line| {
                line.starts_with("Compiling acacia-engine-identity ")
                    || line.starts_with("Checking acacia-engine-identity ")
            });
            assert!(!rebuilt, "the second snapshot rebuilt the identity crate: {stderr}");
        }

        let outputs = fs::read_dir(snapshot.target.join("build").join(target).join("debug/build"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("acacia-engine-identity-")
            })
            .filter_map(|entry| fs::read_to_string(entry.path().join("output")).ok())
            .collect::<Vec<_>>();
        assert!(
            outputs.iter().any(|output| {
                output.contains(&format!(
                    "cargo:rustc-env=ACACIA_ENGINE_VERSION={}\n",
                    expected.version()
                )) && output.contains(&format!("cargo:rustc-env=ACACIA_ENGINE_COMMIT={}\n", expected.commit()))
                    && output.contains(&format!(
                        "cargo:rustc-env=ACACIA_ENGINE_DIRTY={}\n",
                        expected.is_dirty()
                    ))
            }),
            "no build-script output carries the caller identity {expected}: {outputs:?}"
        );
        let source = snapshot.source.clone();
        snapshot.finish(true).unwrap();
        assert!(source.is_dir());
        assert_eq!(fs::read(root.join("Cargo.lock")).unwrap(), original_lock);
        assert_eq!(fs::read(root.join(ENGINE_IDENTITY_FILE)).ok(), original_stamp);
    }

    for kind in [io::ErrorKind::TimedOut, io::ErrorKind::Interrupted] {
        let error = SourceSnapshot::prepare(root, checkout.copies(), 1, |command| {
            if command.get_args().any(|arg| arg == "capture-identity") {
                assert_eq!(command.get_program(), "cargo");
                return Err(io::Error::new(kind, "identity capture stopped by supervisor"));
            }
            command.output()
        })
        .err()
        .unwrap();
        assert!(error.contains("identity capture stopped by supervisor"), "{error}");
    }
}

#[test]
fn native_compiler_inputs_keep_their_bytes_in_the_snapshot() {
    let root = real_checkout();
    assert!(
        root.join("vendor/xatlas/.acacia-source").is_file(),
        "the vendored xatlas inputs are missing; `just check` and `just prove` run `just vendor-ready` first"
    );
    let copies = tempfile::tempdir().unwrap();
    let snapshot = SourceSnapshot::prepare(root, copies.path(), 1, Command::output).unwrap();
    // The receipt is regenerated text; native compiler inputs must retain
    // their bytes regardless of the host's line endings.
    let receipt = |base: &Path| {
        fs::read_to_string(base.join("vendor/xatlas/.acacia-source"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(receipt(root), receipt(&snapshot.source));
    for relative in ["LICENSE", "source/xatlas/xatlas.h", "source/xatlas/xatlas.cpp"] {
        assert_eq!(
            fs::read(root.join("vendor/xatlas").join(relative)).unwrap(),
            fs::read(snapshot.source.join("vendor/xatlas").join(relative)).unwrap(),
            "prepared native input must be copied exactly: {relative}"
        );
    }
    assert!(!snapshot.source.join("vendor/.repos").exists());
}
