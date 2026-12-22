use alloc::string::ToString;

use super::*;

#[test]
fn a_world_packs_beside_the_data_under_its_folders_below_assets() {
    for (path, source, packed) in [
        (
            "assets/worlds/arena.acacia",
            "assets/worlds/arena.acacia",
            "worlds/arena.bin",
        ),
        (
            "assets/worlds/levels/ice/cave.acacia",
            "assets/worlds/levels/ice/cave.acacia",
            "worlds/levels/ice/cave.bin",
        ),
        ("assets/main.acacia", "assets/main.acacia", "main.bin"),
        (
            "assets/scenes/main.runtime.acacia",
            "assets/scenes/main.runtime.acacia",
            "scenes/main.runtime.bin",
        ),
        (
            "assets/worlds/a.acacia/b.acacia",
            "assets/worlds/a.acacia/b.acacia",
            "worlds/a.acacia/b.bin",
        ),
        (
            "assets/worlds/..odd.acacia",
            "assets/worlds/..odd.acacia",
            "worlds/..odd.bin",
        ),
        ("assets/worlds/1:2.acacia", "assets/worlds/1:2.acacia", "worlds/1:2.bin"),
        ("assets/1:2.acacia", "assets/1:2.acacia", "1:2.bin"),
    ] {
        let world = StartupWorldPaths::new(path).unwrap();
        assert_eq!((world.source(), world.packed()), (source, packed), "{path}");
    }
}

#[test]
fn spellings_of_one_path_name_one_world() {
    let world = StartupWorldPaths::new("assets/worlds/arena.acacia").unwrap();
    for path in [
        "./assets/worlds/arena.acacia",
        "assets//worlds/./arena.acacia",
        "assets/worlds/arena.acacia/",
        r"assets\worlds\arena.acacia",
        r".\assets\worlds/arena.acacia",
    ] {
        assert_eq!(StartupWorldPaths::new(path).as_ref(), Ok(&world), "{path}");
    }
}

/// Every refusal but the empty path's says the path as it was given.
fn assert_refused(paths: &[&str], refusal: fn(String) -> StartupWorldError, reason: &str) {
    for path in paths {
        let error = StartupWorldPaths::new(path).unwrap_err();
        assert_eq!(error, refusal((*path).to_owned()), "{path}");
        assert_eq!(error.to_string(), format!("'{path}' {reason}"));
    }
}

#[test]
fn an_empty_path_is_refused() {
    let error = StartupWorldPaths::new("").unwrap_err();
    assert_eq!(error, StartupWorldError::EmptyPath);
    assert_eq!(
        error.to_string(),
        "the path is empty; name a .acacia file under assets/"
    );
}

#[test]
fn an_absolute_path_is_refused_on_every_platform() {
    assert_refused(
        &[
            "/assets/worlds/arena.acacia",
            r"\assets\worlds\arena.acacia",
            r"\\host\assets\arena.acacia",
            "C:/game/assets/worlds/arena.acacia",
            r"c:\game\arena.acacia",
            "C:arena.acacia",
        ],
        |path| StartupWorldError::AbsolutePath { path },
        "must be relative to the project",
    );
}

#[test]
fn a_file_that_is_no_world_source_is_refused() {
    assert_refused(
        &[
            " ",
            ".",
            "assets",
            "assets/worlds",
            "assets/worlds/arena",
            "assets/worlds/arena.bin",
            "assets/worlds/arena.ACACIA",
            "assets/worlds/arena.acacia.bak",
            "assets/worlds/arenaacacia",
            "assets/worlds/arena.acacia/..",
            "assets/worlds/.acacia",
            ".acacia",
        ],
        |path| StartupWorldError::NotAcaciaFile { path },
        "must name a .acacia file",
    );
}

#[test]
fn a_path_out_of_the_project_is_refused_with_either_separator() {
    assert_refused(
        &[
            "../arena.acacia",
            "assets/../arena.acacia",
            "assets/worlds/../../../arena.acacia",
            r"assets\..\arena.acacia",
            r"assets/..\..\arena.acacia",
            "assets/C:/arena.acacia",
            r"assets\c:arena.acacia",
        ],
        |path| StartupWorldError::OutsideProject { path },
        "must stay inside the project",
    );
}

#[test]
fn a_path_outside_assets_is_refused() {
    assert_refused(
        &[
            "arena.acacia",
            "worlds/arena.acacia",
            "assets.acacia",
            "assetsworlds/arena.acacia",
            "Assets/worlds/arena.acacia",
            "data/assets/arena.acacia",
        ],
        |path| StartupWorldError::OutsideAssets { path },
        "must be under assets/",
    );
}
