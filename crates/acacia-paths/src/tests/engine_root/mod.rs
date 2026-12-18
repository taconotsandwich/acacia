//! Which engine source a tool builds against, where those builds write, and
//! where the tool takes its managed engine build and tools from.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{
    ManagedToolSource, engine_output_root, engine_output_root_with, engine_source_root, engine_source_root_in,
};
use crate::AcaciaPathError;
use crate::install::{Bundle, INSTALL_IDENTITY_FILE, InstallLayout};

fn compiled_checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn snapshot(root: &Path, stamp: &[u8]) {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join(INSTALL_IDENTITY_FILE), stamp).unwrap();
}

fn cached_output(source_root: &Path, cache: &Path) -> PathBuf {
    engine_output_root_with(source_root, || Ok(cache.to_path_buf())).unwrap()
}

#[test]
fn cargo_output_builds_against_the_checkout_it_was_compiled_from() {
    let root = engine_source_root();

    assert_eq!(root.canonicalize().unwrap(), compiled_checkout());
    assert!(root.join("crates/acacia-paths/Cargo.toml").is_file());
    assert_eq!(
        engine_source_root_in(Some(&InstallLayout::Flat(PathBuf::from("/A/target/debug")))),
        root
    );
    assert_eq!(engine_source_root_in(None), root);
}

#[test]
fn an_install_builds_against_the_snapshot_it_ships() {
    for bundle in [
        Bundle::prefix(PathBuf::from("/A/tree")),
        Bundle::macos(PathBuf::from("/A/acacia.app/Contents")),
    ] {
        assert_eq!(
            engine_source_root_in(Some(&InstallLayout::Bundle(bundle.clone()))),
            bundle.engine_source_dir()
        );
    }
    assert_eq!(
        Bundle::prefix(PathBuf::from("/A/tree")).engine_source_dir(),
        Path::new("/A/tree/resources/engine")
    );
}

/// A linked worktree's `.git` is a file; the main checkout's is a directory.
#[test]
fn a_checkout_writes_under_its_own_target() {
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("main");
    let linked = temp.path().join("linked");
    std::fs::create_dir_all(main.join(".git")).unwrap();
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join(".git"), "gitdir: ../main/.git/worktrees/linked\n").unwrap();
    snapshot(&linked, b"a checkout's stamp is ignored");

    assert_eq!(engine_output_root(&main).unwrap(), main.join("target"));
    assert_eq!(engine_output_root(&linked).unwrap(), linked.join("target"));
    assert_eq!(
        engine_output_root(&compiled_checkout()).unwrap(),
        compiled_checkout().join("target")
    );
}

#[test]
fn a_snapshot_writes_in_the_cache_under_a_key_of_its_canonical_path_and_stamp() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    let root = temp.path().join("engine");
    snapshot(&root, b"{\"commit\":\"a\"}");

    let mut identity = root.canonicalize().unwrap().into_os_string().into_encoded_bytes();
    identity.push(0);
    identity.extend_from_slice(b"{\"commit\":\"a\"}");
    let mut key = String::new();
    for byte in &Sha256::digest(&identity)[..8] {
        write!(key, "{byte:02x}").unwrap();
    }
    if cfg!(unix) {
        assert_eq!(cached_output(&root, &cache), cache.join("engine").join(&key));
    }
    let output = cached_output(&root, &cache);
    assert_eq!(output.parent().unwrap(), cache.join("engine"));
    assert_eq!(output.file_name().unwrap().len(), 16);
    assert_eq!(cached_output(&root.join("."), &cache), output);

    let moved = temp.path().join("moved");
    snapshot(&moved, b"{\"commit\":\"a\"}");
    assert_ne!(cached_output(&moved, &cache), output);

    snapshot(&root, b"{\"commit\":\"a\",\"dirty\":true}");
    assert_ne!(cached_output(&root, &cache), output);
}

#[test]
fn a_snapshot_without_a_readable_stamp_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("engine");
    std::fs::create_dir_all(&root).unwrap();

    let error = engine_output_root_with(&root, || panic!("the cache is never consulted")).unwrap_err();

    let stamp = root.join(INSTALL_IDENTITY_FILE);
    assert!(
        matches!(&error, AcaciaPathError::UnreadableEngineStamp { path, .. } if *path == stamp),
        "{error}"
    );
}

#[test]
fn a_snapshot_writes_in_the_cache_the_user_directories_name() {
    const CHILD: &str = "ACACIA_PATHS_ENGINE_OUTPUT_FIXTURE";
    if let Some(root) = std::env::var_os(CHILD) {
        let home = PathBuf::from(std::env::var_os("ACACIA_HOME").unwrap());
        let output = engine_output_root(Path::new(&root)).unwrap();
        assert_eq!(output, cached_output(Path::new(&root), &home.join("cache")));
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("engine");
    snapshot(&root, b"{}");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "engine_root::tests::a_snapshot_writes_in_the_cache_the_user_directories_name",
        ])
        .env(CHILD, &root)
        .env("ACACIA_HOME", temp.path().join("home"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

fn write_file(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"assembly").unwrap();
    path.to_path_buf()
}

#[test]
fn managed_tools_come_from_the_engine_dir_else_the_install_else_the_checkout() {
    let bundle = Bundle::prefix(PathBuf::from("/A/tree"));
    let installed = InstallLayout::Bundle(bundle.clone());
    let flat = InstallLayout::Flat(PathBuf::from("/A/target/debug"));

    assert_eq!(
        ManagedToolSource::select(Some("/A/engine".into()), Some(&installed)),
        ManagedToolSource::EngineDir(PathBuf::from("/A/engine"))
    );
    assert_eq!(
        ManagedToolSource::select(Some("".into()), Some(&installed)),
        ManagedToolSource::Install(bundle.dotnet_dir()),
        "an empty ACACIA_ENGINE_DIR is unset"
    );
    assert_eq!(
        ManagedToolSource::select(None, Some(&installed)),
        ManagedToolSource::Install(PathBuf::from("/A/tree/lib/dotnet"))
    );
    assert_eq!(
        ManagedToolSource::select(None, Some(&flat)),
        ManagedToolSource::Checkout
    );
    assert_eq!(ManagedToolSource::select(None, None), ManagedToolSource::Checkout);
}

#[test]
fn a_prebuilt_source_never_reads_the_checkouts_build() {
    let temp = tempfile::tempdir().unwrap();
    let whole = temp.path().join("target/dotnet");
    write_file(&whole.join("bin/Acacia.Weaver/Release/net10.0/Acacia.Weaver.dll"));
    write_file(&whole.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll"));
    let installed = temp.path().join("tree/lib/dotnet");
    let installed_weaver = write_file(&installed.join("Acacia.Weaver.dll"));
    let engine_dir = temp.path().join("engine");
    std::fs::create_dir_all(&engine_dir).unwrap();

    let install = ManagedToolSource::Install(installed.clone());
    assert_eq!(install.dirs(None), std::slice::from_ref(&installed));
    assert_eq!(install.dirs(Some(&whole)), [installed]);
    assert_eq!(install.find(Some(&whole), "Acacia.Weaver.dll"), Some(installed_weaver));
    assert_eq!(install.find(Some(&whole), "Acacia.Engine.dll"), None);

    let explicit = ManagedToolSource::EngineDir(engine_dir.clone());
    assert_eq!(explicit.dirs(Some(&whole)), [engine_dir]);
    assert_eq!(explicit.find(Some(&whole), "Acacia.Weaver.dll"), None);
    assert_eq!(explicit.find(Some(&whole), "Acacia.Engine.dll"), None);
}

#[test]
fn a_checkout_reads_each_tools_release_build_before_its_debug_build() {
    let temp = tempfile::tempdir().unwrap();
    let whole = temp.path().join("target/dotnet");
    let checkout = ManagedToolSource::Checkout;
    let engine = write_file(&whole.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll"));
    let debug_weaver = write_file(&whole.join("bin/Acacia.Weaver/Debug/net10.0/Acacia.Weaver.dll"));
    let debug_generator =
        write_file(&whole.join("bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll"));

    assert_eq!(checkout.find(Some(&whole), "Acacia.Engine.dll"), Some(engine));
    assert_eq!(checkout.find(Some(&whole), "Acacia.Weaver.dll"), Some(debug_weaver));
    assert_eq!(
        checkout.find(Some(&whole), "Acacia.SourceGenerator.dll"),
        Some(debug_generator)
    );

    let release_weaver = write_file(&whole.join("bin/Acacia.Weaver/Release/net10.0/Acacia.Weaver.dll"));
    let release_generator =
        write_file(&whole.join("bin/Acacia.SourceGenerator/Release/netstandard2.0/Acacia.SourceGenerator.dll"));
    assert_eq!(checkout.find(Some(&whole), "Acacia.Weaver.dll"), Some(release_weaver));
    assert_eq!(
        checkout.find(Some(&whole), "Acacia.SourceGenerator.dll"),
        Some(release_generator)
    );
    assert!(checkout.dirs(Some(&whole)).iter().all(|dir| dir.starts_with(&whole)));
    assert_eq!(checkout.dirs(None), Vec::<std::path::PathBuf>::new());
    assert_eq!(checkout.find(None, "Acacia.Engine.dll"), None);
}
