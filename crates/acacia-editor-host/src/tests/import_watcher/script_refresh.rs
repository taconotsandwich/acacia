use super::*;

#[test]
fn a_plugin_in_the_editor_is_watched_without_rust_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"watch\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nopted = { path = \"plugins/opted\", importers = false, editor = true }\nother = { path = \"plugins/other\", importers = false }\n",
    )
    .unwrap();
    for file in [
        "plugins/opted/Cargo.toml",
        "plugins/opted/src/lib.rs",
        "plugins/opted/native/glue.c",
        "plugins/opted/native/glue.h",
        "plugins/opted/native/glue.m",
        "plugins/opted/native/glue.mm",
        "plugins/opted/native/bridge.swift",
        "plugins/opted/notes.txt",
        "plugins/other/src/lib.rs",
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    let sources = script_sources(root).unwrap();

    let mut watched: Vec<_> = sources
        .iter()
        .filter(|(_, stamp)| stamp.native)
        .map(|(path, _)| path.strip_prefix(root).unwrap().to_path_buf())
        .collect();
    watched.sort();
    assert_eq!(
        watched,
        [
            "plugins/opted/Cargo.toml",
            "plugins/opted/native/bridge.swift",
            "plugins/opted/native/glue.c",
            "plugins/opted/native/glue.h",
            "plugins/opted/native/glue.m",
            "plugins/opted/native/glue.mm",
            "plugins/opted/src/lib.rs",
        ]
        .map(PathBuf::from)
    );
}
