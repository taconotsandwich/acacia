use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Component, Path, PathBuf},
};

const SOURCE_LIST: &str = "src/verify/identity/verifier_sources.txt";
const GENERATED_SOURCE: &str = "verifier_sources.rs";

fn main() {
    let manifest_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("Cargo must provide CARGO_MANIFEST_DIR"),
    );
    let list_path = manifest_dir.join(SOURCE_LIST);
    println!("cargo:rerun-if-changed={}", list_path.display());

    let source_list = fs::read_to_string(&list_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", list_path.display()));
    let workspace_root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("canonicalize workspace root");
    let mut verifier_paths = source_paths(&source_list)
        .into_iter()
        .map(str::to_owned)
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

fn write_generated(path: &Path, source: String) {
    fs::write(path, source).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}
