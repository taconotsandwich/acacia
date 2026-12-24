use super::*;
use crate::test_dir::TestDir;
use acacia_asset::hash_bytes;

fn write(path: &Path, contents: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("file has a parent")).expect("create parent");
    std::fs::write(path, contents).expect("write file");
}

fn text(path: &Path) -> &str {
    path.to_str().expect("test path is UTF-8")
}

#[test]
fn each_assembly_is_pinned_to_its_digest_in_path_order() {
    let dir = TestDir::new("managed-importer-pin-");
    let game = dir.join("scripts/Game.dll");
    let engine = dir.join("engine/Acacia.Engine.dll");
    write(&game, b"game");
    write(&engine, b"engine");
    std::fs::create_dir_all(dir.join("editor")).expect("create editor folder");
    let hostfxr = dir.join("host/fxr/libhostfxr.so");

    let runtime = pin_managed_importers(&hostfxr, &dir.join("editor"), &[game.clone(), engine.clone()]).unwrap();

    let pinned = runtime
        .assemblies()
        .iter()
        .map(|assembly| (assembly.assembly_path(), assembly.sha256().clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        pinned,
        vec![
            (text(&engine), hash_bytes(b"engine")),
            (text(&game), hash_bytes(b"game"))
        ]
    );
    assert_eq!(runtime.hostfxr_path(), text(&hostfxr));
}

#[test]
fn the_editor_assembly_folder_is_sent_canonical() {
    let dir = TestDir::new("managed-importer-pin-");
    let game = dir.join("Game.dll");
    write(&game, b"game");
    std::fs::create_dir_all(dir.join("editor")).expect("create editor folder");

    let runtime = pin_managed_importers(&dir.join("libhostfxr.so"), &dir.join("editor/../editor"), &[game]).unwrap();

    assert_eq!(runtime.editor_assembly_dir(), text(&dir.join("editor")));
}

#[test]
fn a_missing_assembly_cannot_be_pinned() {
    let dir = TestDir::new("managed-importer-pin-");
    let missing = dir.join("Missing.dll");

    let error = pin_managed_importers(&dir.join("libhostfxr.so"), &dir, std::slice::from_ref(&missing)).unwrap_err();

    let ManagedImporterPinError::HashAssembly { assembly, .. } = &error else {
        panic!("a missing assembly was not refused as unhashable: {error}");
    };
    assert_eq!(assembly, &missing);
}

#[test]
fn a_missing_editor_assembly_folder_is_refused() {
    let dir = TestDir::new("managed-importer-pin-");
    let game = dir.join("Game.dll");
    write(&game, b"game");
    let editor = dir.join("editor");

    let error = pin_managed_importers(&dir.join("libhostfxr.so"), &editor, &[game]).unwrap_err();

    let ManagedImporterPinError::CanonicalizeEditorAssemblyDir { path, .. } = &error else {
        panic!("a missing editor folder was not refused as unresolvable: {error}");
    };
    assert_eq!(path, &editor);
}

#[test]
fn a_runtime_without_assemblies_is_refused() {
    let dir = TestDir::new("managed-importer-pin-");

    let error = pin_managed_importers(&dir.join("libhostfxr.so"), &dir, &[]).unwrap_err();

    assert!(
        matches!(
            error,
            ManagedImporterPinError::InvalidRuntime(ManagedImporterRuntimeError::NoAssemblies)
        ),
        "{error}"
    );
}
