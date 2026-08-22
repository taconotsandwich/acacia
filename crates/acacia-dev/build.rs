use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Component, Path, PathBuf},
};

const SOURCE_LIST: &str = "src/verify/identity/verifier_sources.txt";
const GENERATED_SOURCE: &str = "verifier_sources.rs";
const INVENTORIES_DIRECTORY: &str = "src/verify_steps/inventories";
const INVENTORIES_REPO_DIRECTORY: &str = "crates/acacia-dev/src/verify_steps/inventories";
const GENERATED_INVENTORIES: &str = "passed_inventories.rs";

fn main() {
    let manifest_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("Cargo must provide CARGO_MANIFEST_DIR"),
    );
    let list_path = manifest_dir.join(SOURCE_LIST);
    let inventories_path = manifest_dir.join(INVENTORIES_DIRECTORY);
    println!("cargo:rerun-if-changed={}", list_path.display());
    println!("cargo:rerun-if-changed={}", inventories_path.display());

    let source_list = fs::read_to_string(&list_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", list_path.display()));
    let source_paths = source_paths(&source_list);
    assert!(
        source_paths
            .iter()
            .all(|path| !Path::new(path).starts_with(INVENTORIES_REPO_DIRECTORY)),
        "{SOURCE_LIST} must not list files under {INVENTORIES_REPO_DIRECTORY}"
    );
    let inventories = inventories(&inventories_path);
    let workspace_root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("canonicalize workspace root");
    let mut verifier_paths = source_paths
        .into_iter()
        .map(str::to_owned)
        .chain(
            inventories
                .iter()
                .map(|(stem, _)| format!("{INVENTORIES_REPO_DIRECTORY}/{stem}.txt")),
        )
        .collect::<Vec<_>>();
    verifier_paths.sort();
    assert!(
        verifier_paths.windows(2).all(|pair| pair[0] != pair[1]),
        "verifier source union must contain unique paths"
    );

    let output_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must provide OUT_DIR"));
    write_generated(
        &output_dir.join(GENERATED_SOURCE),
        generate_table(&workspace_root, &verifier_paths),
    );
    write_generated(
        &output_dir.join(GENERATED_INVENTORIES),
        generate_inventories(&inventories),
    );
}

fn inventories(directory: &Path) -> Vec<(String, PathBuf)> {
    let mut entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .map(|entry| {
            entry.unwrap_or_else(|error| panic!("read entry in {}: {error}", directory.display()))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    assert!(
        !entries.is_empty(),
        "passed inventories directory is empty: {}",
        directory.display()
    );

    entries
        .into_iter()
        .map(|entry| {
            let path = entry.path();
            let file_type = entry
                .file_type()
                .unwrap_or_else(|error| panic!("inspect {}: {error}", path.display()));
            assert!(
                file_type.is_file(),
                "passed inventory entry is not a regular file: {}",
                path.display()
            );
            let file_name = entry.file_name();
            let file_name = file_name.to_str().unwrap_or_else(|| {
                panic!(
                    "passed inventory entry name is not UTF-8: {}",
                    path.display()
                )
            });
            let stem = file_name.strip_suffix(".txt").unwrap_or_else(|| {
                panic!(
                    "passed inventory entry must be named <stem>.txt: {}",
                    path.display()
                )
            });
            assert!(
                valid_step_id(stem),
                "passed inventory entry has an invalid stem: {}",
                path.display()
            );
            (stem.to_owned(), path)
        })
        .collect()
}

fn valid_step_id(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        })
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
}

fn source_paths(source_list: &str) -> Vec<&str> {
    assert!(
        source_list.ends_with('\n'),
        "{SOURCE_LIST} must be newline-terminated"
    );
    let paths = source_list.lines().collect::<Vec<_>>();
    assert!(!paths.is_empty(), "{SOURCE_LIST} must not be empty");
    for path in &paths {
        assert!(
            !path.is_empty(),
            "{SOURCE_LIST} must not contain blank lines"
        );
        assert!(
            Path::new(path)
                .components()
                .all(|component| matches!(component, Component::Normal(_))),
            "{SOURCE_LIST} contains a non-repo-relative path: {path}"
        );
    }
    assert!(
        paths.windows(2).all(|pair| pair[0] < pair[1]),
        "{SOURCE_LIST} must contain unique paths in sorted order"
    );
    paths
}

fn generate_table(workspace_root: &Path, source_paths: &[String]) -> String {
    let mut generated = String::from("const VERIFIER_SOURCES: &[(&str, &str)] = &[\n");
    for relative in source_paths {
        let absolute = workspace_root.join(relative);
        assert!(
            absolute.is_file(),
            "verifier source does not exist: {}",
            absolute.display()
        );
        let absolute = absolute
            .to_str()
            .unwrap_or_else(|| panic!("verifier source path is not UTF-8: {}", absolute.display()));
        writeln!(
            &mut generated,
            "    ({relative:?}, include_str!({absolute:?})),"
        )
        .expect("writing generated source to a String cannot fail");
    }
    generated.push_str("];\n");
    generated
}

fn generate_inventories(inventories: &[(String, PathBuf)]) -> String {
    let mut generated = String::from("const SHARDS: &[(&str, &[u8])] = &[\n");
    for (stem, path) in inventories {
        let absolute = path
            .to_str()
            .unwrap_or_else(|| panic!("passed inventory path is not UTF-8: {}", path.display()));
        writeln!(
            &mut generated,
            "    ({stem:?}, include_bytes!({absolute:?})),"
        )
        .expect("writing generated inventories to a String cannot fail");
    }
    generated.push_str("];\n");
    generated
}

fn write_generated(path: &Path, source: String) {
    fs::write(path, source).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}
