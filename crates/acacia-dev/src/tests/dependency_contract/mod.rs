//! The editor plays through the play child, so no editor product may reach the
//! script runtime through its own dependency closure. The child is the image
//! that links a project's scripts and loads its plugins; the editor only reads
//! the document that image publishes. This test is what keeps that division
//! from eroding one convenient import at a time.

use std::{env, path::Path, process::Command};

use cargo_metadata::MetadataCommand;

/// The crate no editor product may link.
const SCRIPT_RUNTIME: &str = "acacia-script-rs";

/// The editor products whose closures the contract covers: the shell is the
/// editor the user runs, the CLI the headless one.
const EDITOR_PRODUCTS: [&str; 2] = ["acacia-editor-shell", "acacia-editor-cli"];

/// The image that is meant to link the script runtime, used as this test's
/// positive control.
const PLAY_CHILD: &str = "acacia-play-child";

#[test]
fn editor_products_do_not_link_the_script_runtime() {
    let metadata = MetadataCommand::new()
        .exec()
        .expect("cargo metadata should describe the workspace");
    let root = metadata.workspace_root.as_std_path();

    // The control runs first. A tree this test cannot parse would report every
    // closure as clean, so the assertions below mean nothing until a tree that
    // does name the script runtime is shown to name it.
    let control = dependency_tree(root, PLAY_CHILD);
    let named = lines_naming(&control, SCRIPT_RUNTIME);
    assert!(
        !named.is_empty(),
        "{PLAY_CHILD} links {SCRIPT_RUNTIME} directly, so its tree must name it; \
         reading it as clean means this test cannot see the crate in any tree:\n{control}"
    );

    for product in EDITOR_PRODUCTS {
        let tree = dependency_tree(root, product);
        let offenders = lines_naming(&tree, SCRIPT_RUNTIME);
        assert!(
            offenders.is_empty(),
            "{product} must not reach {SCRIPT_RUNTIME}: the editor drives play over IPC and \
             reads the script manifest document, while {PLAY_CHILD} is the image that links the \
             script runtime. Found {offenders:?}"
        );
    }
}

/// The normal-dependency tree of one package, one dependency per line.
///
/// `cargo metadata` cannot answer this question. It resolves features across
/// the whole workspace at once, so `acacia-play-child`'s `native-play` turns on
/// the editor runtime's optional `acacia-script-rs` edge and a walk of that
/// graph reports the crate for every editor product as well. `cargo tree -p`
/// resolves for the selected package alone, which is the graph the product is
/// actually built with.
fn dependency_tree(root: &Path, package: &str) -> String {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["tree", "-p", package, "-e", "normal", "--prefix", "none"])
        .output()
        .unwrap_or_else(|err| panic!("{cargo} tree -p {package} should run: {err}"));
    assert!(
        output.status.success(),
        "cargo tree -p {package} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree should print utf-8")
}

/// The lines of a tree whose package name is exactly `package`.
///
/// Each line reads `<name> v<version> (<source>)`, so the name is the first
/// word: comparing the whole word keeps `acacia-script-rs-derive` and other
/// crates whose names begin the same from counting as a hit.
fn lines_naming<'a>(tree: &'a str, package: &str) -> Vec<&'a str> {
    tree.lines()
        .filter(|line| line.split_whitespace().next() == Some(package))
        .collect()
}
